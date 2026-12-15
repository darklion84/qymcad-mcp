//! Body addresses on the wire and their resolution against native records.

use crate::error::Result;
use crate::{Error, Id, Session};
use qymcad_doc::BodySlot;
use qymcad_rebuild::BodyKey;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum BodyId {
    Node(Id),
    Piece {
        /// Producing feature node.
        node: Id,
        /// Output slot of the producing node.
        slot: u32,
    },
}

#[cfg(test)]
thread_local! {
    /// The searches of the timeline for a body's node made on this thread, one per `body_key` and one per `body_keys`.
    pub(crate) static TIMELINE_SEARCHES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The timeline's nodes by id, taken once: what [`Session::body_key`] finds with a search of the timeline per call.
pub(crate) struct BodyKeys<'a> {
    session: &'a Session,
    nodes: HashMap<Id, qymcad_doc::Id<qymcad_doc::Node>>,
}

impl BodyKeys<'_> {
    /// What [`Session::body_key`] answers for `id`.
    pub(crate) fn key(&self, id: BodyId) -> Result<BodyKey> {
        let (node, slot) = match id {
            BodyId::Node(node) => (node, 0),
            BodyId::Piece { node, slot } => (node, slot),
        };
        let read = self.session.native.read();
        let key = self
            .nodes
            .get(&node)
            .map(|node| BodyKey { node: *node, slot: BodySlot { index: slot } })
            .filter(|key| read.derived().body(*key).is_some());
        key.ok_or_else(|| Error::NotFound(format!("body {node} (slot {slot})")))
    }

    /// What [`Session::require_current_body`] answers for `id`.
    pub(crate) fn current(&self, id: BodyId) -> Result<BodyKey> {
        self.session.require_unconsumed(self.key(id)?)
    }
}

impl From<Id> for BodyId {
    fn from(node: Id) -> Self {
        Self::Node(node)
    }
}

/// The wire form: the node id for slot 0, `{"node":n,"slot":k}` otherwise.
impl std::fmt::Display for BodyId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Node(node) => write!(f, "{node}"),
            Self::Piece { node, slot } => write!(f, "{{\"node\":{node},\"slot\":{slot}}}"),
        }
    }
}

impl From<BodyKey> for BodyId {
    fn from(key: BodyKey) -> Self {
        if key.slot.index == 0 {
            Self::Node(key.node.raw())
        } else {
            Self::Piece { node: key.node.raw(), slot: key.slot.index }
        }
    }
}

impl Session {
    pub fn resolve_body(&self, name: &str) -> Result<BodyId> {
        if let Ok(id) = name.trim().parse::<Id>() {
            return Ok(id.into());
        }
        let read = self.native.read();
        let keys: Vec<_> = read
            .derived()
            .bodies()
            .iter()
            .filter(|(key, body)| body.consumed_by.is_none() && self.body_name(**key) == name.trim())
            .map(|(key, _)| BodyId::from(*key))
            .collect();
        match keys.as_slice() {
            [key] => Ok(*key),
            [] => self.resolve(name).map(BodyId::from),
            _ => Err(Error::Invalid(format!("several bodies are named `{name}` ({keys:?}); use the id"))),
        }
    }

    pub(crate) fn body_key(&self, id: BodyId) -> Result<BodyKey> {
        #[cfg(test)]
        TIMELINE_SEARCHES.with(|n| n.set(n.get() + 1));
        let (node, slot) = match id {
            BodyId::Node(node) => (node, 0),
            BodyId::Piece { node, slot } => (node, slot),
        };
        let read = self.native.read();
        let doc = read.doc();
        let key = doc
            .timeline()
            .nodes()
            .ids()
            .find(|id| id.raw() == node)
            .map(|node| BodyKey { node, slot: BodySlot { index: slot } })
            .filter(|key| read.derived().body(*key).is_some());
        key.ok_or_else(|| Error::NotFound(format!("body {node} (slot {slot})")))
    }

    /// [`Self::body_key`] for many ids: the timeline is read once, not once per id.
    pub(crate) fn body_keys(&self) -> BodyKeys<'_> {
        #[cfg(test)]
        TIMELINE_SEARCHES.with(|n| n.set(n.get() + 1));
        let read = self.native.read();
        let mut nodes = HashMap::new();
        for node in read.doc().timeline().nodes().ids() {
            nodes.entry(node.raw()).or_insert(node);
        }
        BodyKeys { session: self, nodes }
    }

    /// The last current solid body of `part` (any part when `None`): a sheet is never the body a feature lands on by
    /// default, as the app's `active_body_before` skips it, and neither is a mesh, which no B-rep tool takes (R4-14).
    pub(crate) fn current_body_for(&self, part: Option<qymcad_doc::Id<qymcad_doc::ComponentRec>>) -> Option<BodyKey> {
        self.last_body_of(part, qymcad_rebuild::Sheetness::Solid)
    }

    fn last_body_of(&self, part: Option<qymcad_doc::Id<qymcad_doc::ComponentRec>>, want: qymcad_rebuild::Sheetness) -> Option<BodyKey> {
        let read = self.native.read();
        let doc = read.doc();
        doc.timeline()
            .in_order()
            .filter_map(|node| {
                read.derived()
                    .bodies()
                    .iter()
                    .find(|(key, body)| {
                        key.node == node.id
                            && body.consumed_by.is_none()
                            && body.sheet == want
                            && part.is_none_or(|part| body.owner == part)
                    })
                    .map(|(key, _)| *key)
            })
            .last()
    }

    /// The body a B-rep tool takes: the one given, else the last current solid of the active Part.
    pub(crate) fn body_or_current(&self, body: Option<BodyId>) -> Result<BodyKey> {
        self.default_body(body, qymcad_rebuild::Sheetness::Solid)
    }

    /// The body a tool takes: the one given, else the last current body of kind `want` of the Part worked in, else the
    /// document's only current body when it stands in that Part. Never a body of another Part (R5-2): at the root of an
    /// assembly of several Parts there is no default.
    pub(crate) fn default_body(&self, body: Option<BodyId>, want: qymcad_rebuild::Sheetness) -> Result<BodyKey> {
        if let Some(id) = body {
            return self.body_key(id);
        }
        let part = match self.native.read().context().active() {
            Some(part) => part,
            None => self.only_part()?,
        };
        match self.last_body_of(Some(part), want) {
            Some(key) => Ok(key),
            None => self.only_current_body(part),
        }
    }
}

impl Session {
    /// At the root: its only Part, or a refusal when there are several.
    fn only_part(&self) -> Result<qymcad_doc::Id<qymcad_doc::ComponentRec>> {
        let read = self.native.read();
        let doc = read.doc();
        let parts: Vec<_> = doc.components().store().iter().filter(|c| c.kind == qymcad_doc::ComponentKind::Part).map(|c| c.id).collect();
        match parts.as_slice() {
            [only] => Ok(*only),
            _ => Err(Error::Invalid(
                "the root assembly is worked in and it holds several Parts, so a tool takes no default body; pass body, or part_select a Part".into(),
            )),
        }
    }

    /// With no body of the kind wanted in the active `part`: the document's only current body when `part` holds it, or
    /// when an import made it (an import lands in a Part of its own and does not enter it, as in 0.1.1), else a refusal
    /// naming them all. A body built in another Part is never taken (R5-2).
    fn only_current_body(&self, part: qymcad_doc::Id<qymcad_doc::ComponentRec>) -> Result<BodyKey> {
        let read = self.native.read();
        let current: Vec<(BodyKey, bool, bool)> = read
            .derived()
            .bodies()
            .iter()
            .filter(|(_, body)| body.consumed_by.is_none())
            .map(|(key, body)| (*key, body.sheet == qymcad_rebuild::Sheetness::Sheet, body.owner == part))
            .collect();
        match current.as_slice() {
            [] => Err(Error::Invalid("the part has no built body".into())),
            [(only, _, true)] => Ok(*only),
            [(only, _, false)] if self.landed_by_import(*only) => Ok(*only),
            many if !many.iter().any(|(_, _, here)| *here) => {
                let name = crate::session::words().name(&qymcad_doc::display_name(&read.doc(), qymcad_doc::AnyId::Component(part)));
                let names: Vec<String> =
                    many.iter().map(|(key, _, _)| format!("{} ({})", self.listed_name(*key), BodyId::from(*key))).collect();
                Err(Error::Invalid(format!(
                    "the active Part {name} ({}) has no body, and a tool without body works in the active Part only; pass body: one of {}, or part_select its Part",
                    part.raw(),
                    names.join(", ")
                )))
            }
            many => {
                let names: Vec<String> = many
                    .iter()
                    .map(|(key, sheet, _)| {
                        format!("{} ({}{})", self.listed_name(*key), BodyId::from(*key), if *sheet { ", sheet" } else { "" })
                    })
                    .collect();
                Err(Error::Invalid(format!(
                    "the active part has no solid body to default to and the document holds several bodies; pass body: one of {}",
                    names.join(", ")
                )))
            }
        }
    }

    /// Whether every node of the Part holding `key` came with an import (a STEP solid, a mesh piece, its recognition).
    fn landed_by_import(&self, key: BodyKey) -> bool {
        use qymcad_doc::FeatureKind;
        let read = self.native.read();
        let doc = read.doc();
        let Some(owner) = read.derived().body(key).map(|body| body.owner) else { return false };
        let mut nodes = doc.timeline().in_order().filter(|node| node.part == owner).peekable();
        nodes.peek().is_some()
            && nodes.all(|node| {
                matches!(
                    node.kind,
                    FeatureKind::Import(_) | FeatureKind::MeshPiece(_) | FeatureKind::MeshSolid(_) | FeatureKind::MeshRecognised(_)
                )
            })
    }

    /// The name `doc_info` reports for a body (`result_bodies`): its feature's for the only output of a node, else the
    /// body's own label.
    fn listed_name(&self, key: BodyKey) -> String {
        let read = self.native.read();
        let outputs = read.derived().bodies().iter().filter(|(other, body)| other.node == key.node && body.consumed_by.is_none()).count();
        if key.slot.index > 0 || outputs > 1 {
            self.body_name(key)
        } else {
            self.native_node_name(key.node)
        }
    }

    pub(crate) fn modifier_source(&self, body: Option<BodyId>) -> Result<BodyKey> {
        let source = self.body_or_current(body)?;
        self.require_current_body(source.into())
    }

    pub(crate) fn body_owner(&self, key: BodyKey) -> qymcad_doc::Id<qymcad_doc::ComponentRec> {
        self.native.read().derived().body(key).expect("resolved body").owner
    }

    /// The Part of a body a node holds: of the built body, else of its maker's record. A body past the rollback marker
    /// is not built, but its maker stands in the recipe (R7-6); `None` for a body whose maker is gone.
    pub(crate) fn stored_owner(&self, key: BodyKey) -> Option<qymcad_doc::Id<qymcad_doc::ComponentRec>> {
        let read = self.native.read();
        read.derived().body(key).map(|body| body.owner).or_else(|| read.doc().timeline().node(key.node).map(|node| node.part))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qymcad_doc::NodePlace;
    use qymcad_ops::{OpRequest, Reorder, TimelineOp};
    use qymcad_rebuild::Sheetness;

    /// R4-14: a mesh standing after a solid in one Part (a file edited in the app; the server's reorder does not move a
    /// mesh) does not take the solid's place for a B-rep tool without body; recognise without body takes the mesh.
    #[test]
    fn a_later_mesh_does_not_displace_the_solid_a_brep_tool_defaults_to() {
        let stl = crate::test_scratch::path("r4-14-tet.stl");
        let facet = |a: &str, b: &str, c: &str| {
            format!(" facet normal 0 0 0\n outer loop\n vertex {a}\n vertex {b}\n vertex {c}\n endloop\n endfacet\n")
        };
        let text = ["0 0 0", "0 1 0", "1 0 0", "0 0 1"];
        let body = facet(text[0], text[1], text[2])
            + &facet(text[0], text[2], text[3])
            + &facet(text[0], text[3], text[1])
            + &facet(text[2], text[1], text[3]);
        std::fs::write(&stl, format!("solid t\n{body}endsolid t\n")).unwrap();
        let mut s = Session::new_part().unwrap();
        let mesh = s.import_mesh(&stl, None, None, 1.0, Some("tet")).unwrap().pieces[0].body;
        let mesh_key = s.body_key(mesh.into()).unwrap();
        let part = s.body_owner(mesh_key);
        s.work_in(&qymcad_ops::ContextPath::to_component(s.native.read().doc(), part));
        let sk = s.sketch_create(&crate::PlaneRef::Base(crate::BaseName::XY), None).unwrap();
        s.sketch_rectangle(sk, &serde_json::from_value(serde_json::json!({"cx":20,"cy":0,"w":4,"h":5})).unwrap()).unwrap();
        let solid = s.extrude(&serde_json::from_value(serde_json::json!({"sketch":sk,"height":6,"op":"new_body"})).unwrap()).unwrap().0;
        let solid_key = s.body_key(solid.into()).unwrap();
        let after = |s: &Session, raw: Id| s.native.read().doc().timeline().nodes().ids().find(|id| id.raw() == raw).unwrap();
        let (mesh_node, solid_node) = (after(&s, mesh), after(&s, solid));
        let request = OpRequest::Timeline(TimelineOp::Reorder(Reorder { node: mesh_node, to: NodePlace::After(solid_node) }));
        s.edit(&request, "test", serde_json::Value::Null).unwrap();
        let order: Vec<_> = s.native.read().doc().timeline().order().to_vec();
        assert!(order.iter().position(|n| *n == solid_node) < order.iter().position(|n| *n == mesh_node), "the mesh is last");
        assert_eq!(s.body_or_current(None).unwrap(), solid_key, "a B-rep tool takes the solid");
        assert_eq!(s.default_body(None, Sheetness::Mesh).unwrap(), mesh_key, "recognise takes the mesh");
    }
}
