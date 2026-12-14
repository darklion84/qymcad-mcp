//! `SketchDetail`: everything `sketch_constrain` needs to refer to — entities, points, constraints — on top of
//! the compact `SketchInfo` summary.

use crate::error::Error;
use crate::error::Result;
use crate::session::Session;
use crate::sketch::SketchInfo;
use crate::Id;
use serde::Serialize;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct PointInfo {
    pub id: Id,
    #[serde(serialize_with = "crate::session::serialize_coordinate")]
    pub x: f64,
    #[serde(serialize_with = "crate::session::serialize_coordinate")]
    pub y: f64,
    /// Frame points: `origin` (0,0), `frame` (the axes' anchor at 0,0), `x_axis` (1,0), `y_axis` (0,1);
    /// `angle_reference`: a construction point on the +x side of a centre, the zero of its direction dimensions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<&'static str>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct EntityInfo {
    pub id: Id,
    /// `line`, `arc`, `circle`, `ellipse`, `ellipse_arc` or `spline`.
    #[serde(rename = "type")]
    pub kind: &'static str,
    /// line: [start, end]; arc: [centre, start, end]; circle: [centre]; ellipse: [centre, major, minor].
    pub points: Vec<Id>,
    /// Ordered interpolation node ids of a spline.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nodes: Option<Vec<Id>>,
    /// Whether a spline is closed; its ordered nodes are also listed in `points`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub closed: Option<bool>,
    /// Radius of a circle or arc.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r: Option<f64>,
    /// Arc direction from start to end.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ccw: Option<bool>,
    /// Construction geometry (not part of any profile).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub construction: bool,
    /// Native projection record still owns this curve (also true for unknown sources).
    pub driven: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub projection: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    /// attached / unknown while associated; detached after a release observed in this Session.
    pub projection_state: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub projection_body: Option<crate::BodyId>,
    /// Associated projection from another part, carried through the placements when its source rebuilds (F-109).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cross_part: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub projection_source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub geometry: Option<serde_json::Value>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ConstraintInfo {
    /// Position in the sketch's constraint list (`sketch_remove` takes it; later ones shift on removal).
    pub index: usize,
    /// e.g. `distance_x`, `radius`, `angle`, `horizontal`, `point_on_line`, `tangent`.
    pub kind: String,
    /// The point ids it acts on.
    pub points: Vec<Id>,
    /// A dimension's value (mm or degrees; a point-line distance is signed by side).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    /// A dimension's expression.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expr: Option<String>,
    /// A reference dimension: measures, constrains nothing.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub reference: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct SketchDetail {
    #[serde(flatten)]
    pub summary: SketchInfo,
    pub entities: Vec<EntityInfo>,
    pub points: Vec<PointInfo>,
    pub constraints: Vec<ConstraintInfo>,
}

#[allow(unused_variables)]
impl Session {
    /// The sketch summary plus its entities, points and constraints.
    pub fn sketch_detail(&self, sketch: Id) -> Result<SketchDetail> {
        self.native_detail(sketch)
    }
}

use super::native::settled_sketch;
use super::outlines::ContourOutlineReader;
use super::{
    text::{TextFont, TextInfo},
    ContourInfo, IsolatedPointInfo, SketchWorldFrame,
};
use crate::session::words;
use qymcad_doc::{
    AnyId, ConstraintKind as Tie, ContourClosure, DimMode, DistanceAxis, EntityKind, EntityUse, LaidCurves, ProjectionFollow,
    ProjectionSource, RoundSize, SketchPlane, SplineEnds, Turning, ValueInput, ValueKey,
};
use qymcad_math::Placement;
use qymcad_ops::{sketch_freedom, FreedomAnswer};

/// The curve of a projection in the 0.1.1 wire form: its points' coordinates as the last solve left them.
fn projected_geometry(rec: &qymcad_doc::SketchRec, kind: &EntityKind) -> serde_json::Value {
    let xy = |id| rec.point_at(id).map(|p| (p.x, p.y));
    match kind {
        EntityKind::Line(line) => serde_json::json!({"start": xy(line.start), "end": xy(line.end)}),
        EntityKind::Arc(arc) => serde_json::json!({
            "center": xy(arc.centre), "start": xy(arc.start), "end": xy(arc.end),
            "ccw": arc.turning == Turning::CounterClockwise
        }),
        EntityKind::Circle { centre, radius } => serde_json::json!({"center": xy(*centre), "radius": radius.mm}),
        EntityKind::Ellipse { frame, span, .. } => serde_json::json!({
            "center": xy(frame.centre), "major": xy(frame.major), "minor": xy(frame.minor),
            "span": span.map(|span| serde_json::json!({
                "from": xy(span.from), "to": xy(span.to), "ccw": span.turning == Turning::CounterClockwise
            }))
        }),
        EntityKind::Spline { nodes, ends } => serde_json::json!({
            "nodes": nodes.iter().map(|node| xy(node.point)).collect::<Vec<_>>(), "closed": *ends == SplineEnds::Closed
        }),
    }
}

fn tie_name(kind: &Tie) -> &'static str {
    match kind {
        Tie::Fixed { .. } => "fix",
        Tie::FixedRadius { .. } => "fixed_radius",
        Tie::Horizontal { .. } => "horizontal",
        Tie::Vertical { .. } => "vertical",
        Tie::Orientation { .. } => "orientation",
        Tie::Coincident { .. } => "coincident",
        Tie::Distance { axis, .. } => match axis {
            DistanceAxis::Horizontal => "distance_x",
            DistanceAxis::Vertical => "distance_y",
            DistanceAxis::Aligned => "distance",
        },
        Tie::Parallel { .. } => "parallel",
        Tie::Perpendicular { .. } => "perpendicular",
        Tie::Equal { .. } | Tie::EqualRadius { .. } => "equal",
        Tie::Angle { .. } | Tie::AngleLines { .. } => "angle",
        Tie::Collinear { .. } => "collinear",
        Tie::Midpoint { .. } | Tie::MidpointOnArc { .. } => "midpoint",
        Tie::Tangent { .. } | Tie::CircleTangent { .. } | Tie::TangentCurves { .. } => "tangent",
        Tie::Symmetric { .. } => "symmetric",
        Tie::PointOnLine { .. } => "point_on_line",
        Tie::PointOnCircle { .. } => "point_on_circle",
        Tie::PointOnEllipse { .. } => "point_on_ellipse",
        Tie::PointOnCurve { .. } => "point_on_curve",
        Tie::Concentric { .. } => "concentric",
        Tie::Diameter { size: RoundSize::Diameter, .. } => "diameter",
        Tie::Diameter { size: RoundSize::Radius, .. } => "radius",
        Tie::DistancePL { .. } => "distance_point_line",
        Tie::EdgeDistance { .. } => "edge_distance",
        Tie::CurveDistance { .. } => "curve_distance",
        Tie::ArcLength { .. } => "arc_length",
    }
}

impl Session {
    fn native_detail(&self, sketch: Id) -> Result<SketchDetail> {
        let id = self.sketch_id(sketch)?;
        let part = self.native_sketch_owner(id)?;
        let read = self.native.read();
        let doc = read.doc();
        let derived = read.derived().sketch(id);
        let held = doc.sketch(id).expect("resolved sketch");
        let rec = settled_sketch(held, derived);
        let eval = read.head().evaluation.as_ref();
        let freedom = if crate::session::faults::detail_fails() { None } else { Some(sketch_freedom(rec, eval, &read.trials())) };
        let Some(FreedomAnswer::Counted(freedom)) = freedom else {
            return Err(Error::Internal("QymCAD sketch solver did not return degrees of freedom".into()));
        };
        let plane = match &rec.plane {
            SketchPlane::World(base) => words().say(&qymcad_phrase::Phrase::new(base.word())),
            SketchPlane::Datum(plane) => {
                let name = words().name(&qymcad_doc::display_name(&doc, AnyId::Plane(*plane)));
                let id = qymcad_doc::node_holding(doc, AnyId::Plane(*plane)).map_or(plane.raw(), |node| node.id.raw());
                format!("{name} (plane {id})")
            }
            SketchPlane::Face { body, .. } => format!("face of body {}", body.node.raw()),
        };
        let world = qymcad_doc::component_world(&doc, part, read.derived().assembly()).unwrap_or(Placement::IDENTITY);
        let world_frame = derived.map(|value| {
            let frame = value.frame.moved(world);
            SketchWorldFrame {
                origin: crate::topology_read::xyz(frame.origin),
                x_axis: crate::topology_read::direction(frame.x),
                y_axis: crate::topology_read::direction(frame.y),
                normal: crate::topology_read::direction(frame.normal()),
            }
        });
        let laid = LaidCurves::from(derived.map(|d| &d.projected));
        let mut outlines = ContourOutlineReader::new(rec, laid);
        let contours = rec
            .contours
            .iter()
            .filter_map(|contour| {
                let outline = outlines.outline(contour)?;
                Some(ContourInfo {
                    id: contour.id.raw(),
                    parent: contour.parent.map(qymcad_doc::Id::raw),
                    closed: contour.closure == ContourClosure::Closed,
                    area: outline.signed_area().abs(),
                })
            })
            .collect();

        let entities: Vec<_> = rec
            .entities
            .iter()
            .map(|entity| {
                let points: Vec<_> = entity.kind.points().into_iter().map(qymcad_doc::Id::raw).collect();
                let (kind, r, ccw, closed, nodes) = match &entity.kind {
                    EntityKind::Line(_) => ("line", None, None, None, None),
                    EntityKind::Circle { radius, .. } => ("circle", Some(radius.mm), None, None, None),
                    EntityKind::Arc(arc) => {
                        let r = rec.point_at(arc.centre).zip(rec.point_at(arc.start)).map(|(centre, start)| centre.distance(start));
                        ("arc", r, Some(arc.turning == Turning::CounterClockwise), None, None)
                    }
                    EntityKind::Ellipse { span, .. } => (
                        if span.is_some() { "ellipse_arc" } else { "ellipse" },
                        None,
                        span.map(|span| span.turning == Turning::CounterClockwise),
                        None,
                        None,
                    ),
                    EntityKind::Spline { ends, .. } => ("spline", None, None, Some(*ends == SplineEnds::Closed), Some(points.clone())),
                };
                let projection = rec.projections.iter().find(|projection| projection.curves.iter().any(|curve| curve.entity == entity.id));
                let (projection_body, projection_source, cross_part) = projection.map_or((None, None, false), |projection| {
                    let (body, source) = match projection.source {
                        ProjectionSource::Edge { body, .. } => (body, "edge"),
                        ProjectionSource::Face { body, .. } => (body, "face"),
                    };
                    (
                        Some(crate::BodyId::from(qymcad_rebuild::BodyKey::from(body))),
                        Some(source.into()),
                        doc.node(body.node).is_some_and(|node| node.part != part),
                    )
                });
                let driven = projection.is_some_and(|p| p.follow == ProjectionFollow::Associative);
                EntityInfo {
                    id: entity.id.raw(),
                    kind,
                    points,
                    nodes,
                    closed,
                    r,
                    ccw,
                    construction: entity.usage == EntityUse::Construction,
                    driven,
                    projection: projection.map(|p| p.id.raw()),
                    // Associated curves the last rebuild laid again from their edge are attached; a source that does
                    // not resolve now leaves its curves where they were (0.1.1 called that state unknown).
                    projection_state: projection.map(|_| match driven {
                        true if derived.is_some_and(|d| d.projected.contains_key(&entity.id)) => "attached",
                        true => "unknown",
                        false => "detached",
                    }),
                    projection_body,
                    cross_part: cross_part && driven,
                    projection_source,
                    geometry: projection.map(|_| projected_geometry(rec, &entity.kind)),
                }
            })
            .collect();

        let points = rec
            .points
            .iter()
            .map(|point| PointInfo {
                id: point.id.raw(),
                x: point.at.x,
                y: point.at.y,
                role: if point.id == rec.frame.origin {
                    Some("origin")
                } else if point.id == rec.frame.anchor {
                    Some("frame")
                } else if point.id == rec.frame.x_guide {
                    Some("x_axis")
                } else if point.id == rec.frame.y_guide {
                    Some("y_axis")
                } else {
                    None
                },
            })
            .collect();
        let isolated_points = rec
            .points
            .iter()
            .filter(|point| !rec.frame.holds(point.id) && !entities.iter().any(|entity| entity.points.contains(&point.id.raw())))
            .map(|point| IsolatedPointInfo {
                id: point.id.raw(),
                x: point.at.x,
                y: point.at.y,
                dimensioned: !freedom.free_points.contains(&point.id),
            })
            .collect();

        let constraints = rec
            .constraints
            .iter()
            .enumerate()
            .map(|(index, constraint)| {
                let mut points = Vec::new();
                constraint.kind.each_point(&mut |point| points.push(point.raw()));
                let reference = constraint.dimension().is_some_and(|d| d.mode == DimMode::Driven);
                // A reference shows the formula it keeps for when it drives again, as the 0.1.1 server showed it. A
                // driving row with a number shows none: the app writes the row of a pattern's copy as a number and
                // leaves a formula of its laying beside it, which no edit of the source reaches.
                let expr = constraint.dimension().and_then(|d| match d.value.input() {
                    ValueInput::Formula(formula) => Some(formula.text().to_owned()),
                    _ if reference => d.kept.as_ref().map(|formula| formula.text().to_owned()),
                    _ => None,
                });
                ConstraintInfo {
                    index,
                    kind: tie_name(&constraint.kind).into(),
                    points,
                    value: eval
                        .number(&ValueKey::Dimension(qymcad_doc::DimensionValue { sketch: id, constraint: constraint.id }))
                        .ok()
                        .map(|value| match constraint.kind {
                            Tie::DistancePL { side, .. } => value * side.sign(),
                            _ => value,
                        }),
                    expr,
                    reference,
                }
            })
            .collect();

        let texts = rec
            .texts
            .iter()
            .map(|text| TextInfo {
                id: text.id.raw(),
                text: text.text.clone(),
                font: text.font.as_ref().map(|font| TextFont { path: font.path.clone(), index: font.face }),
                family: text.font.as_ref().map(|font| font.family.clone()),
                height: eval
                    .number(&ValueKey::SketchItem(qymcad_doc::SketchItemValue {
                        sketch: id,
                        item: qymcad_doc::SketchItem::TextHeight(text.id),
                    }))
                    .ok(),
                at: [text.at.x, text.at.y],
                angle: text.turn.to_radians().to_degrees(),
                construction: text.usage == EntityUse::Construction,
                contours: text.outlines.len(),
            })
            .collect();
        let dof = (freedom.free as i32, freedom.redundant as i32);
        Ok(SketchDetail {
            summary: SketchInfo {
                id: sketch,
                name: words().name(&qymcad_doc::display_name(&doc, AnyId::Node(self.sketch_node(id)?))),
                owner_part: self.has_assembly_structure().then_some(part.raw()),
                plane,
                world_frame,
                dof,
                contours,
                isolated_points,
                texts,
            },
            points,
            entities,
            constraints,
        })
    }
}
