use crate::error::Error;
use crate::error::Result;
use crate::session::BodyInfo;
use crate::session::Rebuild;
use crate::session::Session;
use crate::{BodyId, Id};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BooleanOp {
    Cut,
    Union,
    Intersect,
}

impl BooleanOp {
    pub fn native(self) -> u8 {
        match self {
            Self::Cut => 0,
            Self::Union => 1,
            Self::Intersect => 2,
        }
    }
}

impl Serialize for BooleanOp {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(match self {
            Self::Cut => "cut",
            Self::Union => "union",
            Self::Intersect => "intersect",
        })
    }
}

#[derive(Clone, Debug)]
pub struct BodyBooleanOptions {
    pub a: BodyId,
    pub b: BodyId,
    pub op: BooleanOp,
    pub name: Option<String>,
    pub piece_names: Option<Vec<String>>,
}

#[derive(Debug, Serialize)]
pub struct BodyBooleanResult {
    pub feature: Id,
    pub body: Id,
    pub name: String,
    pub op: BooleanOp,
    pub consumed: [BodyId; 2],
    pub pieces: Vec<BodyInfo>,
    pub rebuild: Rebuild,
}

use qymcad_doc::{BodyBooleanFeature, BodyOp, FeatureKind, Name};
use qymcad_ops::{OpRequest, RenameBody, TimelineOp};
use serde_json::json;
use std::collections::BTreeSet;

impl Session {
    pub fn body_boolean(&mut self, options: &BodyBooleanOptions) -> Result<BodyBooleanResult> {
        let a = self.require_current_body(options.a)?;
        let b = self.require_current_body(options.b)?;
        if a == b {
            return Err(Error::Invalid("body_boolean requires two distinct bodies".into()));
        }
        let owner = self.body_owner(a);
        if self.body_owner(b) != owner {
            return Err(Error::Invalid("body_boolean operands must belong to the same part".into()));
        }
        if self.is_native_sheet(a) {
            return Err(Error::Invalid(format!(
                "body {} is a sheet (a surface without volume): QymCAD builds no result with a sheet as the boolean's body A (FINDINGS F-200: union fails, intersect is refused, cut gives an empty body or drops B); A must be a solid, thicken it first (a sheet as B is the app's own native failure and stays as it is)",
                options.a
            )));
        }
        let op = match options.op {
            BooleanOp::Cut => BodyOp::Cut,
            BooleanOp::Union => BodyOp::Union,
            BooleanOp::Intersect => BodyOp::Intersect,
        };
        let spec = FeatureKind::BodyBoolean(BodyBooleanFeature { base: a.into(), tool: b.into(), op, met: Default::default() });
        self.edit_group("body_boolean", json!({"name":options.name,"op":options.op}), |s| {
            let (feature, report) = s.create_feature(owner, spec, options.name.as_deref(), "body_boolean", json!(null))?;
            let pieces: Vec<_> = report.bodies.iter().filter(|body| body.id == feature).collect();
            let names = s.boolean_piece_names(feature, pieces.len(), options.piece_names.as_deref())?;
            for (piece, name) in pieces.into_iter().zip(names) {
                let body = s.body_key(piece.body_id())?.into();
                let op = OpRequest::Timeline(TimelineOp::RenameBody(RenameBody { body, name: Name::Given(name) }));
                s.edit(&op, "body_boolean", json!(null))?;
            }
            s.refresh_volumes();
            let rebuild = s.current_rebuild();
            let pieces = rebuild.bodies.iter().filter(|body| body.id == feature).cloned().collect();
            Ok(BodyBooleanResult {
                feature,
                body: feature,
                name: s.node_name(feature),
                op: options.op,
                consumed: [a.into(), b.into()],
                pieces,
                rebuild,
            })
        })
    }

    /// The pieces of every built body boolean. QymCAD 0.2 builds an edit that splits or joins the result into another
    /// number of pieces (slots appear or go, and what stood on a slot moves or is lost); the old server refused such an
    /// edit, and so does [`Self::check_health`] with the old text.
    pub(crate) fn boolean_pieces(&self) -> std::collections::BTreeMap<qymcad_doc::Id<qymcad_doc::Node>, usize> {
        let read = self.native.read();
        let derived = read.derived();
        read.doc()
            .timeline()
            .nodes()
            .iter()
            .filter(|node| matches!(node.kind, FeatureKind::BodyBoolean(_)))
            .filter_map(|node| {
                let built = derived.nodes().get(&node.id).filter(|n| n.outcome == qymcad_rebuild::NodeOutcome::Built)?;
                Some((node.id, built.outputs.len()))
            })
            .collect()
    }

    pub(crate) fn boolean_piece_names(&self, feature: Id, count: usize, requested: Option<&[String]>) -> Result<Vec<String>> {
        if requested.is_some_and(|names| names.len() != count) {
            return Err(Error::Invalid(format!("piece_names needs exactly {count} names for the result")));
        }
        let mut reserved = BTreeSet::new();
        for name in requested.into_iter().flatten().map(|name| name.trim()).filter(|name| !name.is_empty()) {
            if name.parse::<Id>().is_ok() {
                return Err(Error::Invalid(format!("object name `{name}` is interpreted as an id; choose a nonnumeric name")));
            }
            if !reserved.insert(name.to_string()) {
                return Err(Error::Invalid("piece_names must be distinct names without surrounding whitespace".into()));
            }
            if !matches!(self.resolve_body(name), Err(Error::NotFound(_))) {
                return Err(Error::Invalid(format!("piece name `{name}` already names an object; choose distinct piece_names")));
            }
        }
        let prefix = self.node_name(feature);
        let mut next = 1;
        Ok((0..count)
            .map(|index| {
                if let Some(name) = requested.map(|names| names[index].trim()).filter(|name| !name.is_empty()) {
                    return name.into();
                }
                loop {
                    let name = format!("{prefix} {next}");
                    next += 1;
                    if !reserved.contains(&name) && matches!(self.resolve_body(&name), Err(Error::NotFound(_))) {
                        reserved.insert(name.clone());
                        break name;
                    }
                }
            })
            .collect())
    }
}
