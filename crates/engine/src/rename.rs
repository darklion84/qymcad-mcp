//! Feature, sketch, body and Part label edits through the app's rename door (`qymcad_ops::rename_item_request`, the tree's
//! F2): a sketch's timeline node and its record take the name in one step; a body's label is per node and slot.

use crate::error::Error;
use crate::error::Result;
use crate::session::{words, Session};
use crate::{BodyId, Id};
use qymcad_doc::{AnyId, ComponentKind, ItemRef, Name};
use serde::Serialize;
use serde_json::json;

#[derive(Clone, Copy, Debug)]
pub enum RenameTarget {
    Feature(Id),
    Sketch(Id),
    Body(BodyId),
    Part(Id),
    Joint(Id),
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct RenamedTarget {
    pub kind: &'static str,
    pub id: BodyId,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct RenameResult {
    pub target: RenamedTarget,
    pub previous_name: String,
    pub name: String,
    pub display_name: String,
    pub changed: bool,
    /// Other objects reading as the same label, each by its full address (a piece as `{node, slot}`).
    pub duplicates: Vec<BodyId>,
}

impl Session {
    /// Rename one label without rebuilding geometry. A same-name request changes nothing and takes no undo step.
    pub fn rename(&mut self, target: RenameTarget, raw_name: &str) -> Result<RenameResult> {
        if raw_name.chars().any(char::is_control) {
            return Err(Error::Invalid("object name must not contain Unicode control characters".into()));
        }
        let name = raw_name.trim();
        if name.is_empty() {
            return Err(Error::Invalid("object name must not be empty after trimming".into()));
        }
        if name.parse::<Id>().is_ok() {
            return Err(Error::Invalid(format!("object name `{name}` is interpreted as an id; choose a nonnumeric name")));
        }
        let (kind, id, item) = self.rename_item(target)?;
        let previous_name = self.item_name(item);
        let changed = previous_name != name;
        if changed {
            let request = {
                let read = self.native.read();
                qymcad_ops::rename_item_request(read.doc(), item, Name::Given(name.into()), &|shown| words().name(shown))
                    .ok_or_else(|| Error::Internal("QymCAD offers no rename of this object".into()))?
            };
            self.edit(&request, "rename", json!({"target": {kind: id}, "name": raw_name}))?;
            self.refresh_volumes();
        }
        let display_name = self.item_name(item);
        let mut duplicates = self.same_name(kind, &display_name);
        duplicates.retain(|other| *other != id && Some(*other) != self.sketch_record_raw(item).map(BodyId::from));
        duplicates.sort_unstable_by_key(address);
        duplicates.dedup();
        Ok(RenameResult { target: RenamedTarget { kind, id }, previous_name, name: name.into(), display_name, changed, duplicates })
    }

    /// A timeline node by id, or by a name only timeline nodes are looked up by: a body's label naming another feature's
    /// body does not stand for a feature.
    pub fn resolve_feature(&self, reference: &str) -> Result<Id> {
        let reference = reference.trim();
        if let Ok(id) = reference.parse::<Id>() {
            return Ok(id);
        }
        let nodes = self.native.read().doc().timeline().nodes().ids().collect::<Vec<_>>();
        let found: Vec<Id> = nodes.into_iter().filter(|node| self.native_node_name(*node) == reference).map(|node| node.raw()).collect();
        match found.as_slice() {
            [id] => Ok(*id),
            [] => Err(Error::NotFound(format!("no feature named `{reference}`"))),
            _ => Err(Error::Invalid(format!("several objects are named `{reference}` ({found:?}); use the id"))),
        }
    }

    fn rename_item(&self, target: RenameTarget) -> Result<(&'static str, BodyId, ItemRef)> {
        let read = self.native.read();
        let doc = read.doc();
        Ok(match target {
            RenameTarget::Feature(id) => {
                let node = doc
                    .timeline()
                    .nodes()
                    .ids()
                    .find(|n| n.raw() == id)
                    .ok_or_else(|| Error::NotFound(format!("no feature with id {id}")))?;
                ("feature", id.into(), ItemRef::Record(AnyId::Node(node)))
            }
            RenameTarget::Sketch(id) => {
                let sketch = self.sketch_id(id).map_err(|_| Error::Invalid(format!("object {id} is not a sketch")))?;
                let node = self.sketch_node(sketch)?;
                ("sketch", node.raw().into(), ItemRef::Record(AnyId::Node(node)))
            }
            RenameTarget::Body(body) => {
                let key = self.require_current_body(body).map_err(|e| match e {
                    Error::NotFound(_) => Error::Invalid(format!("object {body} is not a body")),
                    other => other,
                })?;
                ("body", key.into(), ItemRef::Body(key.into()))
            }
            RenameTarget::Part(id) => {
                let part = doc
                    .components()
                    .store()
                    .iter()
                    .find(|c| c.id.raw() == id && c.kind == ComponentKind::Part)
                    .ok_or_else(|| Error::NotFound(format!("no part with id {id}")))?;
                ("part", id.into(), ItemRef::Record(AnyId::Component(part.id)))
            }
            RenameTarget::Joint(_) => {
                return Err(Error::Invalid(
                    "renaming a joint is not available in QymCAD 0.2: the app keeps a joint's name from its creation".into(),
                ))
            }
        })
    }

    fn item_name(&self, item: ItemRef) -> String {
        match item {
            ItemRef::Record(id) => words().name(&qymcad_doc::display_name(&self.native.read().doc(), id)),
            ItemRef::Body(body) => self.body_name(body.into()),
        }
    }

    /// The record id of a sketch node's sketch, which carries the same name and is the same object.
    fn sketch_record_raw(&self, item: ItemRef) -> Option<Id> {
        let ItemRef::Record(AnyId::Node(node)) = item else { return None };
        match self.native.read().doc().node(node).map(|n| &n.kind) {
            Some(qymcad_doc::FeatureKind::Sketch(sketch)) => Some(sketch.raw()),
            _ => None,
        }
    }

    /// Other objects of the kind's namespace that read as `name`: Parts for a Part; nodes, sketches and bodies otherwise.
    fn same_name(&self, kind: &str, name: &str) -> Vec<BodyId> {
        let read = self.native.read();
        let doc = read.doc();
        if kind == "part" {
            return doc
                .components()
                .store()
                .iter()
                .filter(|c| c.kind == ComponentKind::Part && words().name(&qymcad_doc::display_name(&doc, AnyId::Component(c.id))) == name)
                .map(|c| BodyId::from(c.id.raw()))
                .collect();
        }
        let mut ids: Vec<BodyId> =
            doc.timeline().nodes().ids().filter(|n| self.native_node_name(*n) == name).map(|n| BodyId::from(n.raw())).collect();
        ids.extend(
            read.derived()
                .bodies()
                .iter()
                .filter(|(key, body)| body.consumed_by.is_none() && self.body_name(**key) == name)
                .map(|(key, _)| BodyId::from(*key)),
        );
        ids.sort_unstable_by_key(address);
        ids.dedup();
        ids
    }
}

/// The order of body addresses: by node, then slot.
fn address(id: &BodyId) -> (Id, u32) {
    match *id {
        BodyId::Node(node) => (node, 0),
        BodyId::Piece { node, slot } => (node, slot),
    }
}
