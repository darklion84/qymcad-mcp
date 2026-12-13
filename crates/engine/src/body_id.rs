//! Body addresses on the wire and their resolution against native records.

use crate::error::Result;
use crate::{Error, Id, Session};
use qymcad_doc::BodySlot;
use qymcad_rebuild::BodyKey;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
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

    /// The last current solid body of `part` (any part when `None`): a sheet is never the body a feature lands on by
    /// default, as the app's `active_body_before` skips it.
    pub(crate) fn current_body_for(&self, part: Option<qymcad_doc::Id<qymcad_doc::ComponentRec>>) -> Option<BodyKey> {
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
                            && body.sheet != qymcad_rebuild::Sheetness::Sheet
                            && part.is_none_or(|part| body.owner == part)
                    })
                    .map(|(key, _)| *key)
            })
            .last()
    }

    pub(crate) fn body_or_current(&self, body: Option<BodyId>) -> Result<BodyKey> {
        match body {
            Some(id) => self.body_key(id),
            None => match self.current_body_for(self.native.read().context().active()) {
                Some(key) => Ok(key),
                None => self.only_current_body(),
            },
        }
    }
}

impl Session {
    /// With no solid in the active part: the document's only current body (a sheet), else a refusal naming them all.
    fn only_current_body(&self) -> Result<BodyKey> {
        let read = self.native.read();
        let current: Vec<(BodyKey, bool)> = read
            .derived()
            .bodies()
            .iter()
            .filter(|(_, body)| body.consumed_by.is_none())
            .map(|(key, body)| (*key, body.sheet == qymcad_rebuild::Sheetness::Sheet))
            .collect();
        match current.as_slice() {
            [] => Err(Error::Invalid("the part has no built body".into())),
            [(only, _)] => Ok(*only),
            many => {
                let names: Vec<String> = many
                    .iter()
                    .map(|(key, sheet)| {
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
}
