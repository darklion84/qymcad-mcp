//! A mesh body made a solid by the app's own operations: `MeshRecognised` (planes, cylinders, cones, spheres and tori
//! found on the mesh) or `MeshSolid` (a polyhedron, every triangle a flat face); the mesh body is consumed. The old
//! server's caps and ranges stay, with their texts; a result that is not one closed solid is refused.

use crate::error::Error;
use crate::error::Result;
use crate::session::{Rebuild, Session};
use crate::value::Num;
use crate::{BodyId, Id};
use qymcad_doc::{BodyRef, FeatureKind, MeshRecognisedFeature, MeshSolidFeature, Value};
use qymcad_rebuild::{BodyKey, Sheetness};
use serde::Serialize;
use serde_json::json;

const MAX_EXACT_TRIANGLES: usize = 50_000;
const MIN_TOLERANCE: f64 = 0.1;
const MAX_TOLERANCE: f64 = 1000.0;
const MIN_SHARP: f64 = 5.0;
const MAX_SHARP: f64 = 90.0;
const MAX_SIMPLIFY: f64 = 10.0;

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum MeshRecogniseMode {
    Exact,
    Polyhedron,
}

#[derive(Clone, Debug, Serialize)]
pub struct MeshRecogniseResult {
    pub feature: Id,
    pub body: Id,
    pub name: String,
    pub mode: MeshRecogniseMode,
    pub source_mesh_body: Id,
    pub tolerance: f64,
    pub sharp: Option<f64>,
    pub simplify: f64,
    pub tolerance_formula: String,
    pub sharp_formula: Option<String>,
    pub simplify_formula: String,
    pub faces: u32,
    pub solids: u32,
    pub shells: u32,
    pub volume: f64,
    #[serde(serialize_with = "crate::session::serialize_coordinates")]
    pub bbox: [f64; 6],
    pub warnings: Vec<crate::session::NodeIssue>,
    pub rebuild: Rebuild,
}

fn range(key: &str, value: f64, min: f64, max: f64) -> Result<()> {
    if !value.is_finite() || !(min..=max).contains(&value) {
        return Err(Error::Invalid(format!("{key} must be finite and in {min}..={max}, got {value}")));
    }
    Ok(())
}

/// The old server's range of a recognition value, by its dimension key (`tol`, `sharp`, `simplify`): what a direct
/// edit and an edit of a parameter it reads are checked by too.
pub(crate) fn check_value(key: &str, value: f64) -> Result<()> {
    match key {
        "tol" => range("tolerance", value, MIN_TOLERANCE, MAX_TOLERANCE),
        "sharp" => range("sharp", value, MIN_SHARP, MAX_SHARP),
        _ => range("simplify", value, 0.0, MAX_SIMPLIFY),
    }
}

/// The value as the document stores it: the formula typed, else the number.
fn stored(num: &Num, value: f64) -> String {
    num.expr().filter(|expr| expr.parse::<f64>().is_err()).unwrap_or_else(|| value.to_string())
}

impl Session {
    pub fn recognise_mesh(
        &mut self,
        body: Option<Id>,
        mode: MeshRecogniseMode,
        tolerance: &Num,
        sharp: &Num,
        simplify: &Num,
        name: Option<&str>,
    ) -> Result<(MeshRecogniseResult, Rebuild)> {
        let source = self.default_body(body.map(BodyId::from), Sheetness::Mesh)?;
        let source = self.require_current_body(source.into())?;
        let triangles = {
            let read = self.native.read();
            let built = read.derived().body(source).expect("resolved body");
            if built.sheet != Sheetness::Mesh {
                return Err(Error::Invalid(format!("body {} is already a B-rep", source.node.raw())));
            }
            built.built.mesh().triangles().len()
        };
        let cap = match mode {
            MeshRecogniseMode::Exact => MAX_EXACT_TRIANGLES,
            MeshRecogniseMode::Polyhedron => crate::mesh_import::MAX_TRIANGLES,
        };
        if triangles > cap {
            let mode_name = if mode == MeshRecogniseMode::Exact { "exact" } else { "polyhedron" };
            return Err(Error::Invalid(format!("{mode_name} recognition triangle limit is {cap}, measured {triangles}")));
        }
        let (t, s, z) = (self.eval_num(tolerance)?, self.eval_num(sharp)?, self.eval_num(simplify)?);
        check_value("tol", t)?;
        check_value("sharp", s)?;
        check_value("simplify", z)?;
        if mode == MeshRecogniseMode::Polyhedron && (tolerance.expr().is_some() || sharp.expr().is_some() || t != 1.0 || s != 30.0) {
            return Err(Error::Invalid("tolerance/sharp are refused for polyhedron mode".into()));
        }
        let name = Self::given_name(name)?;
        let source_ref = BodyRef::from(source);
        let spec = match mode {
            MeshRecogniseMode::Exact => FeatureKind::MeshRecognised(MeshRecognisedFeature {
                source: source_ref,
                tolerance: Value::typed(tolerance.input()?),
                sharp: Value::typed(sharp.input()?),
                simplify: Value::typed(simplify.input()?),
            }),
            MeshRecogniseMode::Polyhedron => {
                FeatureKind::MeshSolid(MeshSolidFeature { source: source_ref, simplify: Value::typed(simplify.input()?) })
            }
        };
        let part = self.body_owner(source);
        let args =
            json!({"body": source.node.raw(), "mode": mode, "tolerance": tolerance, "sharp": sharp, "simplify": simplify, "name": name});
        self.edit_group("recognise", args, |session| {
            let (feature, _) = session.create_feature(part, spec, name, "recognise", serde_json::Value::Null)?;
            session.refresh_volumes();
            let rebuild = session.current_rebuild();
            // The recognised body's extents as doc_info reports them, not the source mesh's.
            let bbox = rebuild
                .bodies
                .iter()
                .find(|body| body.id == feature && body.slot == 0)
                .map(|body| body.bbox)
                .ok_or_else(|| Error::Invalid("recognition produced no reported body".into()))?;
            let key = BodyKey { node: session.node_id(feature)?, slot: qymcad_doc::BodySlot { index: 0 } };
            let (shells, solids) = session.shells.get(&key).copied().unwrap_or((0, 0));
            let solid = session.native.read().derived().body(key).is_some_and(|body| body.sheet == Sheetness::Solid);
            // Only this node's own errors count: another node's old error is no fault of the recognition (D2-9). An edit
            // that rebuilds the node later is judged by the call boundary (`result_checks.rs`).
            if !solid || solids == 0 || rebuild.errors.iter().any(|issue| issue.node == feature) {
                return Err(Error::Rebuild(vec![format!(
                    "recognition result has {shells} shells and {solids} solids; use polyhedron mode or a repaired mesh"
                )]));
            }
            let faces = session.read_topology(key, false)?.faces.len() as u32;
            let volume = session.volumes.get(&key).copied().ok_or_else(|| Error::Internal("recognised body has no exact volume".into()))?;
            let result = MeshRecogniseResult {
                feature,
                body: feature,
                name: session.node_name(feature),
                mode,
                source_mesh_body: source.node.raw(),
                tolerance: t,
                sharp: (mode == MeshRecogniseMode::Exact).then_some(s),
                simplify: z,
                tolerance_formula: stored(tolerance, t),
                sharp_formula: (mode == MeshRecogniseMode::Exact).then(|| stored(sharp, s)),
                simplify_formula: stored(simplify, z),
                faces,
                solids,
                shells,
                volume,
                bbox,
                warnings: rebuild.warnings.clone(),
                rebuild: rebuild.clone(),
            };
            Ok((result, rebuild))
        })
    }

    fn node_id(&self, raw: Id) -> Result<qymcad_doc::Id<qymcad_doc::Node>> {
        let read = self.native.read();
        let found = read.doc().timeline().nodes().ids().find(|id| id.raw() == raw);
        found.ok_or_else(|| Error::NotFound(format!("no feature with id {raw}")))
    }
}
