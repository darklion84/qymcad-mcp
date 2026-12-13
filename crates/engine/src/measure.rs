//! Read-only measurement with the app's own ruler (`qymcad_math::measure`) over the facts the last rebuild left
//! (`DerivedFacts`): what the Measure tool of the QymCAD 0.2 body view reads, in world coordinates.

use crate::error::Error;
use crate::error::Result;
use crate::session::Session;
use crate::topology::{one_pick, Sel, TopoId};
use crate::{BodyId, Element};
use qymcad_kernel_port::SurfaceKind;
use qymcad_math::measure::{self, Circle3, CurveLength, Cylinder, Item, ItemPair, Measured, Segment3, Size};
use qymcad_math::{Length, Plane, Point3};
use qymcad_ops::{DatumBase, DatumOn, DerivedFacts, FaceAxis};
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum MeasureAt {
    Start,
    End,
    Mid,
    Center,
}

#[derive(Clone, Debug)]
pub enum MeasureOperand {
    Point([f64; 3]),
    Face { body: BodyId, selection: Sel },
    Edge { body: BodyId, selection: Sel, at: Option<MeasureAt> },
}

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct ResolvedMeasure {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<BodyId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub face: Option<TopoId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edge: Option<TopoId>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct MeasureResult {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub distance_mm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub distance_kind: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub angle_deg: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub angle_kind: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta_mm: Option<[f64; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub length_mm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub length_kind: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radius_mm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diameter_mm: Option<f64>,
    pub resolved: Vec<ResolvedMeasure>,
    pub coordinate_frame: &'static str,
}

/// One operand as the ruler takes it, with the curve length of an edge measured alone.
struct Pick {
    item: Item,
    resolved: ResolvedMeasure,
    length: Option<f64>,
}

fn invalid(text: &str) -> Error {
    Error::Invalid(text.into())
}

fn point(p: [f64; 3]) -> Result<Point3> {
    if p.iter().all(|n| n.is_finite()) {
        Ok(Point3 { x: p[0], y: p[1], z: p[2] })
    } else {
        Err(invalid("measurement coordinates and directions must be finite"))
    }
}

/// What each pair's distance is: the names of the old server where its rule is the same, new names where the app's
/// ruler reads another distance (circles and cylinders: rim to rim and wall to wall, never negative).
fn pair_kind(a: &Item, b: &Item) -> &'static str {
    use Item::*;
    match (a, b) {
        (Point(_), Point(_)) => "point_point",
        (Point(_), Line(_)) | (Line(_), Point(_)) => "point_support_line",
        (Line(_), Line(_)) => "support_lines",
        (Point(_), Plane(_)) | (Plane(_), Point(_)) => "point_support_plane",
        (Plane(_), Plane(_)) | (Line(_), Plane(_)) | (Plane(_), Line(_)) => "support_plane_gap",
        (Point(_), Cylinder(_)) | (Cylinder(_), Point(_)) => "point_cylinder_surface",
        (Point(_), Circle(_)) | (Circle(_), Point(_)) => "point_full_circle",
        (Circle(_), Circle(_)) => "circle_rims",
        (Cylinder(_), Cylinder(_)) => "cylinder_walls",
        (Line(_), Circle(_)) | (Circle(_), Line(_)) => "support_line_circle",
        (Line(_), Cylinder(_)) | (Cylinder(_), Line(_)) => "support_line_cylinder",
        (Circle(_), Plane(_)) | (Plane(_), Circle(_)) => "circle_support_plane",
        (Circle(_), Cylinder(_)) | (Cylinder(_), Circle(_)) => "circle_cylinder",
        (Plane(_), Cylinder(_)) | (Cylinder(_), Plane(_)) => "support_plane_cylinder",
        (Curve(_), _) | (_, Curve(_)) => "curve",
    }
}

impl Session {
    /// Measure current geometry with the app's ruler, in world coordinates.
    /// Caller must not hold a kernel gate. Does not create history or modify the modelling recipe.
    pub fn measure(&mut self, a: MeasureOperand, b: Option<MeasureOperand>) -> Result<MeasureResult> {
        let a = self.measure_pick(a)?;
        let b = b.map(|b| self.measure_pick(b)).transpose()?;
        let mut out = MeasureResult {
            distance_mm: None,
            distance_kind: None,
            angle_deg: None,
            angle_kind: None,
            delta_mm: None,
            length_mm: None,
            length_kind: None,
            radius_mm: None,
            diameter_mm: None,
            resolved: vec![a.resolved.clone()],
            coordinate_frame: "world",
        };
        match b {
            Some(b) => {
                if matches!(a.item, Item::Curve(_)) || matches!(b.item, Item::Curve(_)) {
                    return Err(invalid("spline/other edges cannot be paired; use edge `at` to measure from a point"));
                }
                let found = match measure::pair(ItemPair { first: a.item, second: b.item }) {
                    Measured::Value(found) => found,
                    Measured::NoValue => return Err(invalid("measurement exceeds finite numeric range")),
                };
                out.distance_mm = found.distance.map(|d| d.mm);
                out.distance_kind = found.distance.map(|_| pair_kind(&a.item, &b.item));
                out.angle_deg = found.angle.map(qymcad_math::Angle::to_degrees);
                out.angle_kind = found.angle.map(|_| "acute_unsigned");
                out.delta_mm = found.delta.map(|d| [d.x, d.y, d.z]);
                out.resolved.push(b.resolved);
            }
            None => {
                let size = match measure::one(&a.item) {
                    Measured::Value(found) => found.size,
                    Measured::NoValue => None,
                };
                match (a.item, size) {
                    (Item::Line(_), Some(Size::Length(length))) => out.length_mm = Some(length.mm),
                    (Item::Curve(curve), _) => {
                        out.length_mm = Some(curve.length().mm);
                        out.length_kind = Some("polyline_approximation");
                    }
                    (Item::Circle(_) | Item::Cylinder(_), Some(Size::Diameter(diameter))) => {
                        out.radius_mm = Some(diameter.mm / 2.0);
                        out.diameter_mm = Some(diameter.mm);
                        out.length_mm = a.length;
                    }
                    _ => return Err(invalid("a point or planar face alone has no size; give a second operand")),
                }
            }
        }
        let numbers = out.distance_mm.into_iter().chain(out.angle_deg).chain(out.delta_mm.into_iter().flatten()).chain(out.length_mm);
        if numbers.chain(out.radius_mm).chain(out.diameter_mm).any(|v| !v.is_finite()) {
            return Err(invalid("measurement exceeds finite numeric range"));
        }
        Ok(out)
    }

    /// The item an operand is, as the body view's ruler takes a pick (`qymcad-part` `body/measure.rs` `measurable`).
    fn measure_pick(&mut self, operand: MeasureOperand) -> Result<Pick> {
        let (body, selection, element, at) = match operand {
            MeasureOperand::Point(p) => {
                return Ok(Pick { item: Item::Point(point(p)?), resolved: ResolvedMeasure::default(), length: None })
            }
            MeasureOperand::Face { body, selection } => (body, selection, Element::Faces, None),
            MeasureOperand::Edge { body, selection, at } => (body, selection, Element::Edges, at),
        };
        let (body, ids, _) = self.select_body(Some(body), element, &selection)?;
        let [id] = ids.as_slice() else {
            return Err(Error::Invalid(format!(
                "measurement selection must match exactly one current element of body {body}; matched {}",
                ids.len()
            )));
        };
        let key = self.require_current_body(body)?;
        let body_ref = qymcad_doc::BodyRef::from(key);
        let reference = one_pick(*id);
        let read = self.native.read();
        let facts = read.facts();
        let stale = || invalid("measurement needs current, successfully built bodies; rebuild the document first");
        let degenerate = || invalid("measurement direction is zero or degenerate");
        let mut resolved = ResolvedMeasure { body: Some(key.into()), ..ResolvedMeasure::default() };
        if element == Element::Faces {
            resolved.face = Some(*id);
            let face = facts.face_facts(body_ref, &reference).ok_or_else(stale)?;
            let item = match (face.surface, face.axis) {
                (SurfaceKind::Cylinder, FaceAxis::Round(round)) => {
                    Item::Cylinder(Cylinder::new(round.axis, round.radius).ok_or_else(degenerate)?)
                }
                (SurfaceKind::Plane, _) => {
                    let place = facts.face_place(body_ref, &reference).ok_or_else(stale)?;
                    Item::Plane(Plane { origin: place.origin, normal: place.normal })
                }
                _ => {
                    return Err(invalid(
                        "only planar and cylindrical faces are supported; choose an edge with `at` to measure from a point",
                    ))
                }
            };
            return Ok(Pick { item, resolved, length: None });
        }
        resolved.edge = Some(*id);
        let facts_of_edge = facts.edge_facts(body_ref, &reference).ok_or_else(stale)?;
        let edge = &facts_of_edge.edge;
        // A circular edge's axis is its circle's centre and normal (`MeshEdge::axis`); its start lies on the rim.
        let circle = edge.is_circular().then(|| edge.axis());
        if let Some(at) = at {
            let p = match (at, circle) {
                (MeasureAt::Start, _) => edge.start,
                (MeasureAt::End, _) => edge.end,
                (MeasureAt::Mid, _) => edge.middle,
                (MeasureAt::Center, Some(axis)) => axis.origin,
                (MeasureAt::Center, None) => return Err(invalid("at:center requires a circle or arc edge")),
            };
            return Ok(Pick { item: Item::Point(p), resolved, length: None });
        }
        let item = match circle {
            Some(axis) => {
                let radius = Length::mm(edge.start.distance(axis.origin));
                Item::Circle(Circle3::new(axis.origin, axis.direction, radius).ok_or_else(degenerate)?)
            }
            None => {
                // The app's own judgement of a straight edge: the one its datum axis door uses (`body/measure.rs`).
                let base = DatumBase { on: DatumOn::AxisEdge, body: body_ref, geometry: &reference };
                if qymcad_ops::datum_base_refusal(&facts, base).is_none() {
                    Item::Line(Segment3::new(edge.start, edge.end - edge.start).ok_or_else(degenerate)?)
                } else {
                    let length = CurveLength::new(facts_of_edge.length);
                    Item::Curve(length.ok_or_else(|| invalid("measurement edge length must be finite and positive"))?)
                }
            }
        };
        Ok(Pick { item, resolved, length: Some(facts_of_edge.length.mm) })
    }
}
