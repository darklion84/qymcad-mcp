//! Native rigid body Move: formula translations and literal rotations in the source part frame. QymCAD 0.2 keeps one
//! `MoveFeature` per body (turns about the Part's X, Y, Z through its origin, then a shift) and accumulates every gizmo
//! step into it (`FeatureOp::MoveBody`).

use crate::error::Error;
use crate::error::Result;
use crate::session::Rebuild;
use crate::session::Session;
use crate::topology::Axis;
use crate::value::Num;
use crate::{BodyId, Id};
use qymcad_doc::{Axis3, BodySlot, FeatureField, FeatureKind, FeatureValue, MoveBy, Name, Value, ValueInput, ValueKey, XyzValues};
use qymcad_math::{Angle, AxisLine, Box3, Placement, Point3, Unit3, Vec3, XyzTurns};
use qymcad_ops::{FeatureOp, MoveBody, OpRequest, RenameRec, SetValue, TimelineOp, ValueOp};
use serde::Serialize;
use serde_json::json;

/// One literal, right-handed rotation, like a single app gizmo step.
#[derive(Clone, Debug, PartialEq)]
pub struct Rotation {
    /// Degrees; formulas are not supported by the native recipe.
    pub angle: f64,
    /// Axis in the source part's local frame.
    pub axis: Axis,
    /// Fixed local pivot; defaults to the current display mesh's bounding-box centre.
    pub pivot: Option<[f64; 3]>,
}

/// Move the current body, reusing its native Move node when possible.
#[derive(Clone, Debug, PartialEq)]
pub struct Move {
    /// Source body, defaulting to the active part's current body.
    pub body: Option<BodyId>,
    /// Incremental X/Y/Z translations, exclusive with rotation.
    pub translation: Option<[Num; 3]>,
    /// Literal rotation, exclusive with translation.
    pub rotation: Option<Rotation>,
    /// Native feature name, also applied when the node is reused.
    pub name: Option<String>,
}

/// Identity and evaluated total affine transform of the resulting native Move.
#[derive(Clone, Debug, Serialize)]
pub struct MoveResult {
    /// Output body and native feature id.
    pub body: Id,
    /// Original native source body (also retained on node reuse).
    pub source_body: BodyId,
    /// Whether native accumulation reused the existing node.
    pub reused: bool,
    /// Total row-major 3x4 affine transform; dx/dy/dz are slots 3/7/11.
    pub transform: [f64; 12],
}

const AXES: [Axis3; 3] = [Axis3::X, Axis3::Y, Axis3::Z];

/// Numeric strings are literals too; a formula keeps its text.
fn text(input: &ValueInput) -> String {
    match input {
        ValueInput::Literal(n) => n.to_string(),
        ValueInput::Formula(f) => f.as_literal().map_or_else(|| f.text().to_string(), |n| n.to_string()),
    }
}

fn literal(input: &ValueInput) -> Option<f64> {
    match input {
        ValueInput::Literal(n) => Some(*n),
        ValueInput::Formula(f) => f.as_literal(),
    }
}

impl Session {
    /// Apply the app's native add/accumulate path. No kernel gate may be held by the caller.
    pub fn move_body(&mut self, options: &Move) -> Result<(MoveResult, Rebuild)> {
        if options.translation.is_some() == options.rotation.is_some() {
            return Err(Error::Invalid("move needs translation OR rotation, mutually exclusive".into()));
        }
        if let Some(name) = options.name.as_deref().map(str::trim).filter(|name| name.parse::<Id>().is_ok()) {
            return Err(Error::Invalid(format!("object name `{name}` is interpreted as an id; choose a nonnumeric name")));
        }
        let source = self.modifier_source(options.body)?;
        // A mesh piece has no exact body, and QymCAD 0.2's Move needs one: its node fails "the body it works on is not
        // built" (`qymcad-rebuild/src/rebuilder.rs:285`, `Wanted::NoShape`).
        if self.native.read().derived().body(source).is_some_and(|body| body.sheet == qymcad_rebuild::Sheetness::Mesh) {
            return Err(Error::Invalid(format!(
                "moving mesh body {} is not available in QymCAD 0.2: Move needs an exact body; recognise it first",
                source.node.raw()
            )));
        }
        let part = self.body_owner(source);
        // The app's `move_node_of`: the body's own Move node when the body is one (a Move that moves its source consumes
        // it, so the other branch never names a current body).
        let reused = {
            let read = self.native.read();
            let node = read.doc().node(source.node).cloned();
            node.filter(|node| source.slot == BodySlot::OWN && matches!(node.kind, FeatureKind::Move(_))).map(|node| node.id)
        };
        let step = match (&options.translation, &options.rotation) {
            (Some(translation), _) => {
                let mut any = false;
                for delta in translation {
                    let input = delta.input()?;
                    any |= literal(&input).is_none_or(|n| n != 0.0);
                    self.eval_num(delta)?;
                }
                if !any {
                    return Err(Error::Invalid("move translation must not be all zero".into()));
                }
                None
            }
            (None, Some(rotation)) => Some(self.rotation_step(source, reused, rotation)?),
            (None, None) => unreachable!("checked above"),
        };
        let args = json!({"name": options.name});
        self.edit_group("move", args, |s| {
            let node = match (reused, &options.translation, step) {
                (Some(node), Some(translation), _) => {
                    s.accumulate_translation(node, translation)?;
                    node
                }
                (_, _, step) => {
                    let step = match step {
                        Some(step) => step,
                        None => {
                            let [x, y, z] = options.translation.as_ref().expect("translation").clone().map(|n| n.input());
                            MoveBy { shift: XyzValues { x: Value::typed(x?), y: Value::typed(y?), z: Value::typed(z?) }, turn: zero() }
                        }
                    };
                    let request = OpRequest::Feature(FeatureOp::MoveBody(Box::new(MoveBody { body: source.into(), part, step })));
                    let made = s.edit(&request, "move", json!(null))?;
                    match reused {
                        Some(node) => node,
                        None => qymcad_doc::first_node(&made).ok_or_else(|| Error::Internal("QymCAD did not create a Move".into()))?,
                    }
                }
            };
            if let Some(name) = options.name.as_deref().map(str::trim).filter(|name| !name.is_empty()) {
                if s.node_name(node.raw()) != name {
                    let op = TimelineOp::Rename(RenameRec { id: node, name: Name::Given(name.into()), beside: Vec::new() });
                    s.edit(&OpRequest::Timeline(op), "move", json!(null))?;
                }
            }
            s.refresh_volumes();
            let source_body = match s.native.read().doc().node(node).map(|n| &n.kind) {
                Some(FeatureKind::Move(m)) => BodyId::from(qymcad_rebuild::BodyKey::from(m.source)),
                _ => return Err(Error::Internal("the Move node is gone".into())),
            };
            let result = MoveResult { body: node.raw(), source_body, reused: reused.is_some(), transform: s.move_transform(node)? };
            Ok((result, s.current_rebuild()))
        })
    }

    /// A turn about `axis` through the pivot: the app's six numbers of that rigid placement.
    fn rotation_step(
        &self,
        source: qymcad_rebuild::BodyKey,
        reused: Option<qymcad_doc::Id<qymcad_doc::Node>>,
        r: &Rotation,
    ) -> Result<MoveBy> {
        if !r.angle.is_finite() || r.angle == 0.0 {
            return Err(Error::Invalid("move rotation angle must be finite and nonzero".into()));
        }
        if let Some(node) = reused {
            let doc = self.native.read().doc();
            if let Some(FeatureKind::Move(m)) = doc.node(node).map(|n| &n.kind) {
                if [&m.by.shift.x, &m.by.shift.y, &m.by.shift.z].iter().any(|v| literal(v.input()).is_none()) {
                    return Err(Error::Invalid("rotation accumulation on a formula-driven Move is unsupported: native accumulate_move adds numeric deltas to stored translation formulas instead of rotating their variable coefficients".into()));
                }
            }
        }
        let pivot = match r.pivot {
            Some(p) => p,
            None => {
                let read = self.native.read();
                match read.derived().body(source).map(|body| body.built.mesh().bounds()) {
                    Some(Box3::Spanned(span)) => {
                        [(span.min.x + span.max.x) / 2.0, (span.min.y + span.max.y) / 2.0, (span.min.z + span.max.z) / 2.0]
                    }
                    _ => return Err(Error::Invalid("Move source has no display mesh bounds for the rotation pivot".into())),
                }
            }
        };
        if pivot.iter().any(|n| !n.is_finite()) {
            return Err(Error::Invalid("move rotation pivot must be finite".into()));
        }
        let direction = match r.axis {
            Axis::X => Unit3::X,
            Axis::Y => Unit3::Y,
            Axis::Z => Unit3::Z,
        };
        let line = AxisLine { origin: Point3 { x: pivot[0], y: pivot[1], z: pivot[2] }, direction };
        let placement = Placement::about_line(line, Angle::degrees(r.angle));
        let turns = placement.rotation.turns();
        let turn = [turns.x, turns.y, turns.z].map(|a| Value::literal(a.to_degrees()));
        let shift = [placement.shift.x, placement.shift.y, placement.shift.z].map(Value::literal);
        let [tx, ty, tz] = turn;
        let [sx, sy, sz] = shift;
        Ok(MoveBy { shift: XyzValues { x: sx, y: sy, z: sz }, turn: XyzValues { x: tx, y: ty, z: tz } })
    }

    /// Add a translation to a Move's shift numbers through the value door: a number plus a number is stored as their
    /// sum, as the app stores it; otherwise the full text of every formula is kept, `(previous) + (delta)`. The app's
    /// own accumulation adds the evaluated delta, so a formula step would become a
    /// number (`qymcad-ops/src/feature/body.rs:173-273`, `with_change`).
    fn accumulate_translation(&mut self, node: qymcad_doc::Id<qymcad_doc::Node>, translation: &[Num; 3]) -> Result<()> {
        for (axis, delta) in AXES.into_iter().zip(translation) {
            let input = delta.input()?;
            if literal(&input) == Some(0.0) {
                continue;
            }
            let key = ValueKey::Feature(FeatureValue { node, field: FeatureField::Move(axis) });
            let previous = qymcad_doc::stored_value(&self.native.read().doc(), &key)
                .map(|value| value.input().clone())
                .ok_or_else(|| Error::Internal("the Move holds no shift".into()))?;
            let composed = match (literal(&previous), literal(&input)) {
                (Some(a), Some(b)) => Num::Value(a + b),
                _ => Num::Expr(format!("({}) + ({})", text(&previous), text(&input))),
            };
            self.eval_num(&composed)?;
            let request = OpRequest::Value(ValueOp::SetValue(SetValue { key, input: composed.input()? }));
            self.edit(&request, "move", json!(null))?;
        }
        Ok(())
    }

    fn move_transform(&self, node: qymcad_doc::Id<qymcad_doc::Node>) -> Result<[f64; 12]> {
        let read = self.native.read();
        let number = |field| {
            read.head()
                .evaluation
                .number(&ValueKey::Feature(FeatureValue { node, field }))
                .map_err(|_| Error::Internal("a Move number does not evaluate".into()))
        };
        let [sx, sy, sz] = AXES.map(|a| number(FeatureField::Move(a)));
        let [tx, ty, tz] = AXES.map(|a| number(FeatureField::Turn(a)));
        let turns = XyzTurns { x: Angle::degrees(tx?), y: Angle::degrees(ty?), z: Angle::degrees(tz?) };
        let transform = Placement::of_turns_and_shift(turns, Vec3 { x: sx?, y: sy?, z: sz? }).rows().values;
        if transform.iter().any(|n| !n.is_finite()) {
            return Err(Error::Invalid("move accumulated transform must be finite".into()));
        }
        Ok(transform)
    }
}

fn zero() -> XyzValues {
    XyzValues { x: Value::literal(0.0), y: Value::literal(0.0), z: Value::literal(0.0) }
}
