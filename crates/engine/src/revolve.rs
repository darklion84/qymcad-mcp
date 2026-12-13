//! Revolve: sketch profiles turned about an axis in the sketch plane, as a new body or added to / cut from /
//! intersected with the part's body. Atomic like every feature.

use crate::error::Error;
use crate::error::Result;
use crate::features::Direction;
use crate::features::Op;
use crate::patterns::AxisRef;
use crate::session::Rebuild;
use crate::session::Session;
use crate::value::Num;
use crate::Id;

/// Arguments of `Session::revolve`.
#[derive(Clone, Debug, PartialEq)]
pub struct Revolve {
    /// The sketch whose contours are revolved.
    pub sketch: Id,
    /// Contour ids; default: every top-level contour (each minus the contours inside it).
    pub profiles: Option<Vec<Id>>,
    /// The axis; it must lie in the sketch plane and must not cross the profile.
    pub axis: AxisRef,
    /// Degrees, (0, 360].
    pub angle: Num,
    /// `Normal` turns by the right-hand rule about the axis direction (sketch x → +X, sketch y → +Y of the
    /// sketch); `Reverse` the other way; `Symmetric` half each way (F-026).
    pub direction: Direction,
    /// Add (creates the first body), cut, intersect, or a new body.
    pub op: Op,
    /// Body to modify (default: the current body).
    pub target: Option<crate::BodyId>,
    /// Name for the new feature, usable instead of its id later.
    pub name: Option<String>,
}

use crate::datum_axis::manual_axis;
use crate::Axis;
use qymcad_doc::{Axis2, AxisOnBody, BodyAxis, EntityKind, FeatureKind, RevolveAxis, RevolveFeature, Turn, Value, Way};
use qymcad_math::{AxisLine, Point3, Vec3};
use qymcad_ops::DatumShape;
use qymcad_rebuild::DatumPlace;
use serde_json::json;

impl Session {
    pub fn revolve(&mut self, a: &Revolve) -> Result<(Id, Rebuild)> {
        self.revolve_with_selection(a).map(|(id, report, _)| (id, report))
    }

    pub fn revolve_with_selection(&mut self, a: &Revolve) -> Result<(Id, Rebuild, Option<&'static str>)> {
        let sketch = self.sketch_id(a.sketch)?;
        let part = self.native_sketch_owner(sketch)?;
        let plane = self
            .native
            .read()
            .derived()
            .sketch(sketch)
            .ok_or_else(|| Error::NotFound(format!("sketch {} is not built", a.sketch)))?
            .frame
            .plane();
        let check_axis = |axis: AxisLine| {
            if plane.normal.get().dot(axis.direction.get()).abs() > 1e-7 || plane.depth(axis.origin).abs() > 1e-7 {
                Err(Error::Invalid("revolve axis must lie in the sketch plane".into()))
            } else {
                Ok(())
            }
        };
        let profiles = self.closed_profiles(sketch, a.sketch, a.profiles.as_deref())?;
        let angle = self.eval_num(&a.angle)?;
        if !(angle > 0.0 && angle <= 360.0) {
            return Err(Error::Invalid(format!("angle must be in (0, 360], got {angle}")));
        }
        if let Some(target) = a.target.filter(|_| a.op != Op::NewBody) {
            let source = self.require_current_body(target)?;
            if self.body_owner(source) != part {
                return Err(Error::Invalid(format!("target body {target} must belong to the sketch's part")));
            }
        }
        let combine = self.profile_combine(part, a.op, a.target, false)?;
        let degrees = if a.direction == Direction::Reverse { a.angle.negated() } else { a.angle.clone() };
        let turn = Turn {
            angle: Value::typed(degrees.input()?),
            way: if a.direction == Direction::Symmetric { Way::BothWays } else { Way::OneWay },
        };
        self.edit_group("revolve", json!({"name":a.name}), |s| {
            let mut storage = None;
            let axis = match a.axis {
                AxisRef::SketchX => RevolveAxis::Sketch(Axis2::X),
                AxisRef::SketchY => RevolveAxis::Sketch(Axis2::Y),
                AxisRef::Line(raw) => {
                    let read = s.native.read();
                    let line = read
                        .doc()
                        .sketch(sketch)
                        .expect("resolved sketch")
                        .entities
                        .iter()
                        .find(|e| e.id.raw() == raw && matches!(e.kind, EntityKind::Line(_)))
                        .ok_or_else(|| Error::NotFound(format!("line {raw} in sketch {}", a.sketch)))?;
                    RevolveAxis::Line(line.id)
                }
                AxisRef::Datum(id) => {
                    let axis = s.axis_record(id, part)?;
                    if let Some(DatumPlace::Axis(line)) = s.native.read().derived().datums().get(&qymcad_doc::AnyId::Axis(axis)) {
                        check_axis(*line)?;
                    }
                    RevolveAxis::Datum(axis)
                }
                AxisRef::World(axis) => {
                    let dir = match axis {
                        Axis::X => [1., 0., 0.],
                        Axis::Y => [0., 1., 0.],
                        Axis::Z => [0., 0., 1.],
                    };
                    s.revolve_fixed_axis(part, [0.; 3], dir, check_axis)?
                }
                AxisRef::Through { origin, dir } => s.revolve_fixed_axis(part, origin, dir, check_axis)?,
                AxisRef::FaceAxis { body, face } => {
                    let body = s.part_pick_body(body, part, "faces", false)?;
                    let reference = s.round_face_pick(body, face)?;
                    if let Some(line) =
                        s.native.read().derived().body(body).and_then(|b| b.axes.get(&qymcad_doc::NameId::from_bits(face.0)))
                    {
                        check_axis(*line)?;
                    }
                    storage = Some("picks");
                    RevolveAxis::Body(AxisOnBody { body: body.into(), axis: BodyAxis::Face(reference) })
                }
            };
            let (id, report) = s.create_feature(
                part,
                FeatureKind::Revolve(RevolveFeature { profiles, faces: Vec::new(), axis, turn, combine }),
                a.name.as_deref(),
                "revolve",
                json!(null),
            )?;
            Ok((id, report, storage))
        })
    }

    fn revolve_fixed_axis(
        &mut self,
        part: qymcad_doc::Id<qymcad_doc::ComponentRec>,
        origin: [f64; 3],
        dir: [f64; 3],
        check: impl FnOnce(AxisLine) -> Result<()>,
    ) -> Result<RevolveAxis> {
        let def = manual_axis(origin, dir)?;
        let [x, y, z] = origin;
        let direction =
            Vec3 { x: dir[0], y: dir[1], z: dir[2] }.unit().ok_or_else(|| Error::Invalid("axis direction has no length".into()))?;
        check(AxisLine { origin: Point3 { x, y, z }, direction })?;
        let (id, _) = self.make_datum(part, DatumShape::Axis(def), None, "revolve")?;
        Ok(RevolveAxis::Datum(self.axis_record(id, part)?))
    }
}

impl Session {
    /// Revolves whose axis no longer lies in the plane of their sketch: the check of `revolve` made again at every call
    /// boundary, so that an edit of the plane or of the axis (a datum plane's offset, a datum axis) cannot leave QymCAD
    /// turning the profile about an axis off its plane, which the server refuses to create (round D3, D3-10). An axis
    /// of the sketch (its X or Y, one of its lines) always lies in it.
    pub(crate) fn revolve_axis_faults(&self) -> std::collections::BTreeSet<(qymcad_doc::Id<qymcad_doc::Node>, String)> {
        let read = self.native.read();
        let doc = read.doc();
        let derived = read.derived();
        let mut out = std::collections::BTreeSet::new();
        for node in doc.timeline().in_order() {
            let FeatureKind::Revolve(spec) = &node.kind else { continue };
            let Some(sketch) = spec.profiles.iter().find_map(|c| doc.sketch_of(qymcad_doc::AnyId::Contour(*c))) else { continue };
            let Some(plane) = derived.sketch(sketch).map(|s| s.frame.plane()) else { continue };
            let line = match &spec.axis {
                RevolveAxis::Datum(axis) => match derived.datums().get(&qymcad_doc::AnyId::Axis(*axis)) {
                    Some(DatumPlace::Axis(line)) => *line,
                    _ => continue,
                },
                RevolveAxis::Body(AxisOnBody { body, axis: BodyAxis::Face(reference) }) => {
                    let key = qymcad_rebuild::BodyKey::from(*body);
                    let Some(name) = derived.resolve(reference, key).ok().and_then(|names| names.first().copied()) else { continue };
                    match derived.body(key).and_then(|b| b.axes.get(&name)) {
                        Some(line) => *line,
                        None => continue,
                    }
                }
                _ => continue,
            };
            // The creation check's 1e-7, loosened to 1e-6 for the noise of a rebuilt datum.
            if plane.normal.get().dot(line.direction.get()).abs() > 1e-6 || plane.depth(line.origin).abs() > 1e-6 {
                out.insert((
                    node.id,
                    "the revolve axis would no longer lie in the sketch plane (QymCAD would turn the profile about an axis off its plane, which revolve does not create); edit refused atomically, the document is unchanged; keep the plane and the axis together, or revolve again about an axis in the new plane"
                        .to_string(),
                ));
            }
        }
        out
    }
}
