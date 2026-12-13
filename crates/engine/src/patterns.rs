//! Copies of a whole body: linear and circular arrays, mirror. QymCAD patterns the source BODY (not a single
//! feature): the result is one body holding every copy (QymCAD 0.2 `ArrayKeeps::United`, `MirrorKeeps::Both`/`Image`).
//! Atomic like every feature.

use crate::error::Error;
use crate::error::Result;
use crate::session::Rebuild;
use crate::session::Session;
use crate::sketch::PlaneRef;
use crate::topology::Axis;
use crate::value::Num;
use crate::{BodyId, Id};

/// Most copies one array may make across all directions (the old server's cap).
pub(crate) const MAX_ARRAY_COPIES: u64 = 1000;

/// One direction of a linear array: the step between copies and how many copies (the original included).
#[derive(Clone, Debug, PartialEq)]
pub struct ArrayDir {
    /// Step along X between copies, mm (number or expression).
    pub dx: Num,
    /// Step along Y between copies, mm (number or expression).
    pub dy: Num,
    /// Step along Z between copies, mm (number or expression).
    pub dz: Num,
    /// Copies along this direction, the original included (number or expression); at most 1000 per array.
    pub count: Num,
}

/// An axis to turn about.
#[derive(Clone, Debug, PartialEq)]
pub enum AxisRef {
    /// The sketch's x axis (revolve only).
    SketchX,
    /// The sketch's y axis (revolve only).
    SketchY,
    /// A line entity of the revolved sketch, usually a construction line (revolve only).
    Line(Id),
    /// A world axis through the origin.
    World(Axis),
    /// An existing datum axis.
    Datum(Id),
    /// A fixed axis through `origin` along `dir` (creates a datum axis).
    Through { origin: [f64; 3], dir: [f64; 3] },
    /// The axis of a cylindrical or conical face (creates a datum axis that follows the face). `body` defaults
    /// to the current body of the active part.
    FaceAxis { body: Option<crate::BodyId>, face: crate::TopoId },
}

use qymcad_doc::{
    ArrayAxis, ArrayKeeps, ArrayRow, Axis3, AxisOnBody, BodyAxis, CircularArrayFeature, FeatureKind, LinearArrayFeature, MirrorFeature,
    MirrorKeeps, RowStep, Value, XyzValues,
};
use qymcad_ops::DatumShape;
use serde_json::json;

pub(crate) fn axis3(axis: Axis) -> Axis3 {
    match axis {
        Axis::X => Axis3::X,
        Axis::Y => Axis3::Y,
        Axis::Z => Axis3::Z,
    }
}

impl Session {
    /// `count` copies of the whole body turned about `axis` (default the Part's Z). QymCAD 0.2 fills `angle`: the step is
    /// `360/count` for a whole turn, otherwise `angle/(count−1)`, so the last copy stands at `angle`.
    pub fn circular_array(
        &mut self,
        body: Option<BodyId>,
        count: &Num,
        angle: &Num,
        axis: Option<&AxisRef>,
        name: Option<&str>,
    ) -> Result<(Id, Rebuild)> {
        let source = self.modifier_source(body)?;
        let part = self.body_owner(source);
        let n = self.array_count(count)?;
        if n < 2 {
            return Err(Error::Invalid("an array needs at least 2 copies".into()));
        }
        check_total(u64::from(n))?;
        circular_angle(self.eval_num(angle)?)?;
        if let Some(AxisRef::SketchX | AxisRef::SketchY | AxisRef::Line(_)) = axis {
            return Err(Error::Invalid("a sketch axis or line only works for revolve; give a world axis, a face or a datum axis".into()));
        }
        let (count, angle) = (Value::typed(count.input()?), Value::typed(angle.input()?));
        self.edit_group("circular_array", json!({"name": name}), |s| {
            let axis = match axis {
                None => ArrayAxis::Part(Axis3::Z),
                Some(AxisRef::World(axis)) => ArrayAxis::Part(axis3(*axis)),
                Some(AxisRef::Datum(id)) => ArrayAxis::Datum(s.axis_record(*id, part)?),
                Some(AxisRef::Through { origin, dir }) => {
                    let def = crate::datum_axis::manual_axis(*origin, *dir)?;
                    let (id, _) = s.make_datum(part, DatumShape::Axis(def), None, "circular_array")?;
                    ArrayAxis::Datum(s.axis_record(id, part)?)
                }
                Some(AxisRef::FaceAxis { body, face }) => {
                    let on = s.part_pick_body(*body, part, "faces", false)?;
                    let reference = s.round_face_pick(on, *face)?;
                    ArrayAxis::Body(AxisOnBody { body: on.into(), axis: BodyAxis::Face(reference) })
                }
                Some(AxisRef::SketchX | AxisRef::SketchY | AxisRef::Line(_)) => unreachable!("refused above"),
            };
            let spec = FeatureKind::CircularArray(CircularArrayFeature {
                source: source.into(),
                keeps: ArrayKeeps::United,
                features: Vec::new(),
                count,
                angle,
                axis,
            });
            s.create_feature(part, spec, name, "circular_array", json!(null))
        })
    }

    /// `count` copies along `d1` (and `d2`, if given) of the whole body, as one body.
    pub fn linear_array(
        &mut self,
        body: Option<BodyId>,
        d1: &ArrayDir,
        d2: Option<&ArrayDir>,
        name: Option<&str>,
    ) -> Result<(Id, Rebuild)> {
        let source = self.modifier_source(body)?;
        let part = self.body_owner(source);
        let first = self.array_row(d1)?;
        let second = match d2 {
            Some(d) => Some(self.array_row(d)?),
            None => None,
        };
        let total = u64::from(first.1) * second.as_ref().map_or(1, |row| u64::from(row.1));
        if total < 2 {
            return Err(Error::Invalid("an array needs at least 2 copies".into()));
        }
        check_total(total)?;
        let unused = || ArrayRow { count: Value::literal(1.0), step: RowStep::Vector(zero_vector()) };
        let spec = FeatureKind::LinearArray(LinearArrayFeature {
            source: source.into(),
            keeps: ArrayKeeps::United,
            features: Vec::new(),
            first: first.0,
            second: second.map_or_else(unused, |row| row.0),
            third: unused(),
        });
        self.create_feature(part, spec, name, "linear_array", json!({"name": name}))
    }

    /// Mirror the whole body about a base plane, a datum plane or a planar face of the body. `keep` keeps the original
    /// too (one body holding both halves); otherwise only the image remains.
    pub fn mirror(&mut self, body: Option<BodyId>, plane: &PlaneRef, keep: bool, name: Option<&str>) -> Result<(Id, Rebuild)> {
        let source = self.modifier_source(body)?;
        if self.is_native_sheet(source) {
            return Err(Error::Invalid(format!(
                "body {} is a sheet (a surface without volume): QymCAD offers no mirror on a sheet (FINDINGS F-200); a sheet's face works only as the mirror plane (`plane` face); the mirror acts on a solid",
                BodyId::from(source)
            )));
        }
        let part = self.body_owner(source);
        self.edit_group("mirror", json!({"keep": keep, "name": name}), |s| {
            let plane = s.feature_plane(plane, source, "mirror")?;
            let keeps = if keep { MirrorKeeps::Both } else { MirrorKeeps::Image };
            let spec = FeatureKind::Mirror(MirrorFeature { source: source.into(), features: Vec::new(), plane, keeps });
            s.create_feature(part, spec, name, "mirror", json!(null))
        })
    }

    fn array_row(&self, d: &ArrayDir) -> Result<(ArrayRow, u32)> {
        let step = [self.eval_num(&d.dx)?, self.eval_num(&d.dy)?, self.eval_num(&d.dz)?];
        let count = self.array_count(&d.count)?;
        if count >= 2 && step.iter().all(|x| x.abs() < 1e-9) {
            return Err(Error::Invalid("array step (dx, dy, dz) is zero".into()));
        }
        let vector = XyzValues { x: Value::typed(d.dx.input()?), y: Value::typed(d.dy.input()?), z: Value::typed(d.dz.input()?) };
        Ok((ArrayRow { count: Value::typed(d.count.input()?), step: RowStep::Vector(vector) }, count))
    }

    fn array_count(&self, n: &Num) -> Result<u32> {
        let v = self.eval_num(n)?;
        if !(1.0..=MAX_ARRAY_COPIES as f64).contains(&v) || (v - v.round()).abs() > 1e-9 {
            return Err(Error::Invalid(format!("count must be a whole number from 1 to {MAX_ARRAY_COPIES}, got {v}")));
        }
        Ok(v.round() as u32)
    }
}

pub(crate) fn circular_angle(value: f64) -> Result<f64> {
    if !(1.0..=360.0).contains(&value) {
        return Err(Error::Invalid(format!("angle must be in [1, 360], got {value}")));
    }
    Ok(value)
}

fn zero_vector() -> XyzValues {
    XyzValues { x: Value::literal(0.0), y: Value::literal(0.0), z: Value::literal(0.0) }
}

pub(crate) fn check_total(total: u64) -> Result<()> {
    if total > MAX_ARRAY_COPIES {
        return Err(Error::Invalid(format!("{total} copies; an array makes at most {MAX_ARRAY_COPIES}")));
    }
    Ok(())
}

impl Session {
    /// Computed instance counts on the new authored head, before the queued array rebuild.
    pub(crate) fn array_copy_faults(&self) -> std::collections::BTreeMap<Id, u64> {
        let read = self.native.read();
        let evaluation = read.head().evaluation.as_ref();
        let count = |value: &Value| value.input().number(evaluation).ok().map(|n| n.round().max(1.0) as u64);
        read.doc()
            .timeline()
            .in_order()
            .filter_map(|node| {
                let total = match &node.kind {
                    FeatureKind::LinearArray(spec) => {
                        count(&spec.first.count)?.saturating_mul(count(&spec.second.count)?).saturating_mul(count(&spec.third.count)?)
                    }
                    FeatureKind::CircularArray(spec) => count(&spec.count)?,
                    _ => return None,
                };
                (total > MAX_ARRAY_COPIES).then_some((node.id.raw(), total))
            })
            .collect()
    }
}
