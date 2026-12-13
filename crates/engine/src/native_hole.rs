//! Face holes and isolated sketch sites, stored as native Hole recipes.

use crate::{BodyId, Error, Hole, HoleKind, HoleSketch, Id, Num, Rebuild, Result, Session};
use qymcad_doc::{FeatureKind, HoleFeature, HolePlace, HoleShape, HoleShift, Pull, TopoRole, Value};
use qymcad_kernel_port::NameSource;
use qymcad_math::{Angle, Box3, Frame3, Placement, Point3};
use qymcad_rebuild::BodyKey;
use serde_json::json;
use std::collections::BTreeSet;

const THROUGH_DEPTH: f64 = 10_000.0;

impl Session {
    pub fn hole(&mut self, a: &Hole) -> Result<(Id, Rebuild)> {
        self.hole_with_selection(a).map(|(id, report, _)| (id, report))
    }

    pub fn hole_with_selection(&mut self, a: &Hole) -> Result<(Id, Rebuild, &'static str)> {
        let source = self.hole_source(a.body)?;
        let (_, selected, _) = self.single_face(source, &a.face)?;
        let face = self.explicit_datum_pick(source, crate::Element::Faces, selected)?;
        let (plane, world) = {
            let read = self.native.read();
            let derived = read.derived();
            let body = derived.body(source).ok_or_else(|| crate::selection::unbuilt_body(source))?;
            let name = qymcad_doc::NameId::from_bits(selected.0);
            let plane = (body.surfaces.get(&name) == Some(&qymcad_kernel_port::SurfaceKind::Plane))
                .then(|| body.face_plane(name))
                .flatten()
                .ok_or_else(|| Error::Invalid(format!("face {selected} of body {} is not planar", BodyId::from(source))))?;
            let world = qymcad_doc::component_world(&read.doc(), body.owner, derived.assembly()).unwrap_or(Placement::IDENTITY);
            (plane, world)
        };
        let depth = match &a.depth {
            Some(depth) => self.positive(depth, "hole depth")?,
            None => {
                let span = self.hole_bounds(source)?;
                let size = span.max - span.min;
                let diagonal = size.x.hypot(size.y).hypot(size.z);
                if diagonal > THROUGH_DEPTH {
                    return Err(Error::Invalid(format!(
                        "through hole depth is limited to {THROUGH_DEPTH} mm; body {} bbox diagonal is {diagonal} mm; use an explicit depth",
                        BodyId::from(source)
                    )));
                }
                THROUGH_DEPTH
            }
        };
        let diameter = self.positive(&a.diameter, "hole diameter")?;
        if a.kind == HoleKind::Plain && (a.dia2.is_some() || a.depth2.is_some()) {
            return Err(Error::Invalid("plain hole excludes dia2 and depth2".into()));
        }
        let shape = self.hole_shape(a.kind, a.dia2.as_ref().zip(a.depth2.as_ref()), diameter, depth, false)?;
        let [u, v] = match (a.at, &a.offset) {
            (Some(_), Some(_)) => return Err(Error::Invalid("give `at` or `offset`, not both".into())),
            (Some([x, y, z]), None) => {
                let at = Frame3::from_normal(plane, Angle::ZERO).project(world.inverse().point(Point3 { x, y, z }));
                [Value::typed(Num::Value(at.x).input()?), Value::typed(Num::Value(at.y).input()?)]
            }
            (None, Some([u, v])) => [Value::typed(u.input()?), Value::typed(v.input()?)],
            (None, None) => [Value::literal(0.0), Value::literal(0.0)],
        };
        let feature = HoleFeature {
            source: source.into(),
            place: HolePlace::Face { face, shift: HoleShift { u, v } },
            diameter: Value::typed(a.diameter.input()?),
            depth: hole_depth(a.depth.as_ref())?,
            shape,
        };
        let (id, report) = self.make_hole(source, feature, a.name.as_deref())?;
        Ok((id, report, "picks"))
    }

    pub fn hole_by_sketch(&mut self, a: &HoleSketch) -> Result<(Id, Rebuild)> {
        let source = self.hole_source(a.body)?;
        let sketch = self.sketch_id(a.sketch)?;
        if self.native_sketch_owner(sketch)? != self.body_owner(source) {
            return Err(Error::Invalid("hole sketch and stock must belong to the same part".into()));
        }
        let (points, frame) = {
            let read = self.native.read();
            let rec = read.doc().sketch(sketch).expect("resolved sketch");
            let points = rec.lone_points().map(|p| p.id).collect::<Vec<_>>();
            if points.is_empty() {
                return Err(Error::Invalid(format!("sketch {} has no isolated hole points", a.sketch)));
            }
            let frame = read
                .derived()
                .sketch(sketch)
                .map(|s| s.frame)
                .ok_or_else(|| Error::Invalid(format!("hole sketch {} has no frame", a.sketch)))?;
            (points, frame)
        };
        if let Some(requested) = &a.points {
            let set: BTreeSet<_> = requested.iter().copied().collect();
            if set.len() != requested.len() || set != points.iter().map(|id| id.raw()).collect() {
                return Err(Error::Invalid(
                    "points must contain every isolated point exactly once: pinned native sketch holes cannot filter a subset".into(),
                ));
            }
        }
        let diameter = self.sketch_hole_positive(&a.diameter, "diameter")?;
        let depth = match &a.depth {
            Some(depth) => self.sketch_hole_positive(depth, "depth")?,
            None => {
                let direction = frame.normal().get() * if a.flip { 1.0 } else { -1.0 };
                let span =
                    self.hole_bounds(source)?.corners().into_iter().map(|p| (p - frame.origin).dot(direction)).fold(0.0_f64, f64::max);
                if span > THROUGH_DEPTH {
                    return Err(Error::Invalid(format!(
                        "through hole directed span {span} from sketch {} exceeds fixed 10000 mm; use explicit depth",
                        a.sketch
                    )));
                }
                THROUGH_DEPTH
            }
        };
        if a.kind == HoleKind::Plain && (a.dia2.is_some() || a.depth2.is_some()) {
            return Err(Error::Invalid("plain hole excludes dia2 and depth2".into()));
        }
        let shape = self.hole_shape(a.kind, a.dia2.as_ref().zip(a.depth2.as_ref()), diameter, depth, true)?;
        let feature = HoleFeature {
            source: source.into(),
            place: HolePlace::SketchPoints { sketch, pull: if a.flip { Pull::AlongNormal } else { Pull::AgainstNormal } },
            diameter: Value::typed(a.diameter.input()?),
            depth: hole_depth(a.depth.as_ref())?,
            shape,
        };
        self.edit_group("hole", json!({"name":a.name}), |s| {
            let (id, report) = s.make_hole(source, feature, a.name.as_deref())?;
            let read = s.native.read();
            let derived = read.derived();
            let node = s.timeline_node(id).expect("created hole node");
            let body = derived.body(s.body_key(id.into())?).expect("built hole");
            for point in points {
                let bore = body.built.faces().iter().any(|face| {
                    derived.names().face_name(face.name).is_some_and(|name| {
                        name.node == node.id.key()
                            && name.role == TopoRole::Hole
                            && name.source == (NameSource::Entity { entity: point.key() })
                            && face.face.area() > 0.0
                    })
                });
                if !bore {
                    return Err(Error::Invalid(format!("hole point {} produced no non-zero-area bore face", point.raw())));
                }
            }
            Ok((id, report))
        })
    }

    /// The sites of built sketch-point holes whose bore is gone: a point no output body of its hole has a non-zero-area
    /// bore face for. QymCAD 0.2 drills a point moved off the body silently (a bore in the air, no warning); the old
    /// server refused every edit that left such a site (0.1.1 `hole_site_refusals`), and so does [`Self::check_health`].
    pub(crate) fn boreless_hole_sites(&self) -> BTreeSet<(qymcad_doc::Id<qymcad_doc::Node>, u64)> {
        let read = self.native.read();
        let (doc, derived) = (read.doc(), read.derived());
        let mut sites = BTreeSet::new();
        for node in doc.timeline().nodes().iter() {
            let FeatureKind::Hole(HoleFeature { place: HolePlace::SketchPoints { sketch, .. }, .. }) = &node.kind else { continue };
            let Some(built) = derived.nodes().get(&node.id).filter(|n| n.outcome == qymcad_rebuild::NodeOutcome::Built) else {
                continue;
            };
            let Some(rec) = doc.sketch(*sketch) else { continue };
            for point in rec.lone_points() {
                let bore = built.outputs.iter().filter_map(|key| derived.body(*key)).any(|body| {
                    body.built.faces().iter().any(|face| {
                        derived.names().face_name(face.name).is_some_and(|name| {
                            name.node == node.id.key()
                                && name.role == TopoRole::Hole
                                && name.source == (NameSource::Entity { entity: point.id.key() })
                                && face.face.area() > 0.0
                        })
                    })
                });
                if !bore {
                    sites.insert((node.id, point.id.raw()));
                }
            }
        }
        sites
    }

    fn hole_source(&self, body: Option<BodyId>) -> Result<BodyKey> {
        let source = self.modifier_source(body)?;
        if self.is_native_sheet(source) {
            return Err(Error::Invalid(format!(
                "body {} is a sheet (a surface without volume): QymCAD offers no hole on a sheet (FINDINGS F-200); thicken it first",
                BodyId::from(source)
            )));
        }
        Ok(source)
    }

    fn hole_bounds(&self, source: BodyKey) -> Result<qymcad_math::Span3> {
        let read = self.native.read();
        let body = read.derived().body(source).expect("resolved body");
        let bounds = self.body_bounds.get(&source).copied().unwrap_or_else(|| body.built.mesh().bounds());
        let Box3::Spanned(span) = bounds else {
            return Err(Error::Invalid(format!("body {} has no bounding box for a through hole", BodyId::from(source))));
        };
        Ok(span)
    }

    fn make_hole(&mut self, source: BodyKey, feature: HoleFeature, name: Option<&str>) -> Result<(Id, Rebuild)> {
        self.create_feature(self.body_owner(source), FeatureKind::Hole(feature), name, "hole", json!({"name":name}))
    }

    fn sketch_hole_positive(&self, n: &Num, key: &str) -> Result<f64> {
        let value = self.eval_num(n)?;
        if !(value > 0.0 && value.is_finite()) {
            return Err(Error::Invalid(format!("hole {key} must be finite and positive, got {value}")));
        }
        Ok(value)
    }

    fn hole_shape(&self, kind: HoleKind, recess: Option<(&Num, &Num)>, diameter: f64, depth: f64, sketch: bool) -> Result<HoleShape> {
        if kind == HoleKind::Plain {
            return Ok(HoleShape::Simple);
        }
        let (d, h) = recess.ok_or_else(|| {
            Error::Invalid(if sketch {
                "counterbore or countersink needs dia2 and depth2".into()
            } else {
                "a counterbore or countersink needs `dia2` and `depth2`".into()
            })
        })?;
        let (d2, h2) = if sketch {
            (self.sketch_hole_positive(d, "dia2")?, self.sketch_hole_positive(h, "depth2")?)
        } else {
            (self.positive(d, "dia2")?, self.positive(h, "depth2")?)
        };
        if sketch && (d2 <= diameter || h2 >= depth) {
            return Err(Error::Invalid("hole needs dia2 > diameter and 0 < depth2 < depth".into()));
        }
        check_recess(diameter, depth, d2, h2)?;
        let (diameter, depth) = (Value::typed(d.input()?), Value::typed(h.input()?));
        Ok(if kind == HoleKind::Counterbore {
            HoleShape::Counterbore { diameter, depth }
        } else {
            HoleShape::Countersink { diameter, depth }
        })
    }
}

pub(crate) fn check_recess(diameter: f64, depth: f64, d2: f64, h2: f64) -> Result<()> {
    if d2 <= diameter {
        return Err(Error::Invalid(format!("dia2 ({d2}) must be larger than the diameter ({diameter})")));
    }
    if h2 >= depth {
        return Err(Error::Invalid(format!("depth2 ({h2}) must be less than the hole depth ({depth})")));
    }
    Ok(())
}

fn hole_depth(depth: Option<&Num>) -> Result<Value> {
    Ok(match depth {
        Some(depth) => Value::typed(depth.input()?),
        None => Value::literal(THROUGH_DEPTH),
    })
}
