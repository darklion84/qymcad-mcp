//! Translate sketch arguments into the application's drawing and dimension requests.

use super::native::{PointId, SketchId};
use super::{Added, AddedPoint, ArcSpec, LineSpec, PolylineSpec, RectAnchor, RectSpec, Xy};
use crate::error::Result;
use crate::{Error, Id, Num, Session};
use qymcad_doc::{AnyId, ConstraintKind, DimMode, LinePoints, RoundSize, SplineEnds, Turning};
use qymcad_math::{Angle, Point2, Vec2};
use qymcad_ops::{
    AddConstraint, ArcBy, CircleBy, FigureSize, HeldSize, HeldTie, LineBy, PolylineBy, RectBy, SetFigure, Shape, SketchOp, Spot,
};

impl Session {
    pub(super) fn draw_rectangle(&mut self, sketch: Id, spec: &RectSpec) -> Result<Vec<Id>> {
        let id = self.sketch_id(sketch)?;
        let anchor = self.xy(&spec.cx, &spec.cy)?;
        let width = self.eval_num(&spec.w)?;
        let height = self.eval_num(&spec.h)?;
        if width <= 0.0 || height <= 0.0 {
            return Err(Error::Invalid(format!("rectangle size must be positive, got {width} × {height}")));
        }
        let turn = self.eval_num(&spec.turn)?;
        if !(0.0..=180.0).contains(&turn) {
            return Err(Error::Invalid(format!("rectangle turn must be between 0 and 180 degrees, got {turn}")));
        }
        if spec.turn.expr().is_some_and(|text| text.parse::<f64>().is_err()) {
            return Err(Error::Invalid("rectangle turn formulas are not available in QymCAD 0.2".into()));
        }
        let (sin, cos) = turn.to_radians().sin_cos();
        let along = Vec2 { x: cos * width, y: sin * width };
        let across = Vec2 { x: -sin * height, y: cos * height };
        let shape = match (spec.anchor, turn == 0.0) {
            (RectAnchor::Centre, true) => RectBy::Centre { centre: self.spot(id, anchor), corner: anchor + (along + across) * 0.5 },
            (RectAnchor::Corner, true) => RectBy::Corners { first: self.spot(id, anchor), opposite: anchor + along + across },
            (RectAnchor::Corner, false) => {
                RectBy::ThreePoints { first: self.spot(id, anchor), second: anchor + along, across: anchor + along + across }
            }
            (RectAnchor::Centre, false) => {
                return Err(Error::Invalid("a turned centre-anchored rectangle is not available in QymCAD 0.2".into()))
            }
        };
        self.edit_group("sketch_add", serde_json::json!({"sketch":sketch}), |s| {
            let made = s.draw(id, Shape::Rect(shape), spec.construction)?;
            let figure = made
                .iter()
                .find_map(|made| match made {
                    AnyId::Figure(id) => Some(*id),
                    _ => None,
                })
                .ok_or_else(|| Error::Internal("QymCAD did not create a rectangle figure".into()))?;
            let read = s.native.read();
            let frame = match &read.doc().sketch(id).and_then(|rec| rec.figures.get(figure)).expect("created figure").shape {
                qymcad_doc::FigureShape::Rectangle(frame) => *frame,
                _ => return Err(Error::Internal("QymCAD created a different figure".into())),
            };
            let anchor_point = match frame.anchor {
                qymcad_doc::RectAnchor::Centre => frame.centre,
                qymcad_doc::RectAnchor::Corner(point) => point,
            };
            s.locate_new(id, &made, anchor_point.raw(), &spec.cx, &spec.cy)?;
            let size = FigureSize::Rect { width: spec.w.input()?, height: spec.h.input()? };
            s.sketch_op(SketchOp::SetFigure(SetFigure { sketch: id, figure, size, references: Vec::new() }), "sketch_add")?;
            Ok([frame.sides.first, frame.sides.second, frame.sides.third, frame.sides.fourth].map(qymcad_doc::Id::raw).to_vec())
        })
    }

    pub(super) fn draw_point(&mut self, sketch: Id, x: &Num, y: &Num, dimensioned: bool) -> Result<AddedPoint> {
        let id = self.sketch_id(sketch)?;
        let spot = self.spot(id, self.xy(x, y)?);
        if let Spot::On(point) = spot {
            return Ok(AddedPoint { point: point.raw(), reused: true });
        }
        self.edit_group("sketch_add", serde_json::json!({"sketch":sketch}), |s| {
            let made = s.draw(id, Shape::Point(spot), true)?;
            let point = made
                .iter()
                .find_map(|id| match id {
                    AnyId::SketchPoint(id) => Some(*id),
                    _ => None,
                })
                .ok_or_else(|| Error::Internal("QymCAD did not create a point".into()))?;
            if dimensioned {
                s.locate(id, point, x, y)?;
            }
            Ok(AddedPoint { point: point.raw(), reused: false })
        })
    }

    pub(super) fn draw_circle(&mut self, sketch: Id, cx: &Num, cy: &Num, d: &Num, construction: bool) -> Result<Id> {
        let id = self.sketch_id(sketch)?;
        let centre = self.xy(cx, cy)?;
        let diameter = self.eval_num(d)?;
        if diameter <= 0.0 {
            return Err(Error::Invalid(format!("circle diameter must be positive, got {diameter}")));
        }
        let shape =
            Shape::Circle(CircleBy::Centre { centre: self.spot(id, centre), rim: Point2 { x: centre.x + diameter / 2.0, y: centre.y } });
        self.edit_group("sketch_add", serde_json::json!({"sketch":sketch}), |s| {
            let made = s.draw(id, shape, construction)?;
            let added = s.added(id, &made);
            let entity = made
                .iter()
                .find_map(|id| match id {
                    AnyId::Entity(id) => Some(*id),
                    _ => None,
                })
                .ok_or_else(|| Error::Internal("QymCAD did not create a circle".into()))?;
            s.locate_new(id, &made, added.points[0], cx, cy)?;
            let centre = s
                .native
                .read()
                .doc()
                .sketch(id)
                .and_then(|sketch| sketch.entities.get(entity))
                .and_then(|entity| entity.kind.round_centre())
                .ok_or_else(|| Error::Internal("circle has no centre".into()))?;
            s.dimension(
                id,
                ConstraintKind::Diameter { centre, size: RoundSize::Diameter },
                d.input()?,
                DimMode::Driving,
                HeldSize::Refused,
            )?;
            Ok(entity.raw())
        })
    }

    pub(super) fn draw_line(&mut self, sketch: Id, line: &LineSpec) -> Result<Added> {
        let id = self.sketch_id(sketch)?;
        let from = self.spot(id, self.xy(&line.x1, &line.y1)?);
        let to = self.spot(id, self.xy(&line.x2, &line.y2)?);
        self.edit_group("sketch_add", serde_json::json!({"sketch":sketch}), |s| {
            let made = s.draw(id, Shape::Line(LineBy { from, to }), line.construction)?;
            let added = s.added(id, &made);
            if line.dimensioned {
                let [from, to] = added.points.as_slice() else {
                    return Err(Error::Internal("QymCAD did not create two line endpoints".into()));
                };
                s.locate_new(id, &made, *from, &line.x1, &line.y1)?;
                s.locate_new(id, &made, *to, &line.x2, &line.y2)?;
            }
            Ok(added)
        })
    }

    pub(super) fn draw_polyline(&mut self, sketch: Id, polyline: &PolylineSpec) -> Result<Added> {
        let id = self.sketch_id(sketch)?;
        if polyline.points.len() < if polyline.closed { 3 } else { 2 } {
            let (kind, min) = if polyline.closed { ("closed", 3) } else { ("open", 2) };
            return Err(Error::Invalid(format!("a {kind} polyline needs at least {min} points, got {}", polyline.points.len())));
        }
        let points = polyline.points.iter().map(|Xy(x, y)| Ok(self.spot(id, self.xy(x, y)?))).collect::<Result<Vec<_>>>()?;
        let ends = if polyline.closed { SplineEnds::Closed } else { SplineEnds::Open };
        self.edit_group("sketch_add", serde_json::json!({"sketch":sketch}), |s| {
            let made = s.draw(id, Shape::Polyline(PolylineBy { points, ends }), polyline.construction)?;
            let added = s.added(id, &made);
            if polyline.dimensioned {
                for (point, Xy(x, y)) in added.points.iter().zip(&polyline.points) {
                    s.locate_new(id, &made, *point, x, y)?;
                }
            }
            Ok(added)
        })
    }

    pub(super) fn draw_arc(&mut self, sketch: Id, arc: &ArcSpec) -> Result<Added> {
        let id = self.sketch_id(sketch)?;
        let centre = self.xy(&arc.cx, &arc.cy)?;
        // The polar form: the radius and the two end angles in degrees. Its ends are drawn at their evaluated places
        // and, dimensioned, held by the app's own ties: a radius dimension with the formula given and a turn of the
        // centre-to-end ray, so a new radius moves the ends along their rays.
        let (start, end, polar) = match (&arc.r, &arc.start_angle, &arc.end_angle, &arc.start, &arc.end) {
            (None, None, None, Some(start), Some(end)) => (start.clone(), end.clone(), None),
            (Some(radius), Some(from), Some(to), None, None) => {
                let r = self.eval_num(radius)?;
                if r <= 0.0 {
                    return Err(Error::Invalid(format!("arc radius must be positive, got {r}")));
                }
                let (from_deg, to_deg) = (self.eval_num(from)?, self.eval_num(to)?);
                if (to_deg - from_deg).rem_euclid(360.0).min((from_deg - to_deg).rem_euclid(360.0)) < 1e-6 {
                    return Err(Error::Invalid("start and end angles coincide; use a circle for a full circle".into()));
                }
                let formula = |num: &Num| num.expr().is_some_and(|text| text.parse::<f64>().is_err());
                if arc.dimensioned && (formula(from) || formula(to)) {
                    return Err(Error::Invalid(
                        "arc angle formulas are not available in QymCAD 0.2: an arc end is held by the turn of its ray from the centre, which takes a number; give start_angle and end_angle as numbers (r and the centre may be formulas), or dimensioned: false".into(),
                    ));
                }
                let at = |degrees: f64| {
                    let (sin, cos) = degrees.to_radians().sin_cos();
                    Xy(Num::Value(centre.x + r * cos), Num::Value(centre.y + r * sin))
                };
                (at(from_deg), at(to_deg), Some((radius, [from_deg, to_deg])))
            }
            _ => return Err(Error::Invalid("give either r + start_angle + end_angle, or start + end".into())),
        };
        let a = self.xy(&start.0, &start.1)?;
        let b = self.xy(&end.0, &end.1)?;
        let turning = if arc.ccw { Turning::CounterClockwise } else { Turning::Clockwise };
        let start_spot = self.spot(id, a);
        let end_spot = self.spot(id, b);
        let va = a - centre;
        let vb = b - centre;
        if (va.length() - vb.length()).abs() > 1e-6 {
            return Err(Error::Invalid("arc end must lie on the circle through start".into()));
        }
        let by = if matches!(end_spot, Spot::On(_)) {
            let from = va.heading().to_radians();
            let to = vb.heading().to_radians();
            let tau = std::f64::consts::TAU;
            let sweep = if arc.ccw { (to - from).rem_euclid(tau) } else { -(from - to).rem_euclid(tau) };
            let (sin, cos) = (from + sweep / 2.0).sin_cos();
            let through = centre + Vec2 { x: cos, y: sin } * va.length();
            ArcBy::ThreePoints { start: start_spot, through, end: end_spot }
        } else {
            ArcBy::Centre { centre: self.spot(id, centre), start: start_spot, end: b, turning }
        };
        let shape = Shape::Arc(by);
        self.edit_group("sketch_add", serde_json::json!({"sketch":sketch}), |s| {
            let made = s.draw(id, shape, arc.construction)?;
            let added = s.added(id, &made);
            if !arc.dimensioned {
                return Ok(added);
            }
            let Some((radius, angles)) = polar else {
                for (&point, (x, y)) in added.points.iter().zip([(&arc.cx, &arc.cy), (&start.0, &start.1), (&end.0, &end.1)]) {
                    s.locate_new(id, &made, point, x, y)?;
                }
                return Ok(added);
            };
            s.locate_new(id, &made, added.points[0], &arc.cx, &arc.cy)?;
            s.hold_arc_ends(id, &made, radius, angles)?;
            Ok(added)
        })
    }

    /// The radius dimension of a new polar arc, with the formula given, and each new end held on its ray from the
    /// centre: horizontal or vertical along the centre's axes, else the app's turn of the centre-to-end side
    /// (`Orientation`, the tie that holds a rectangle's or an ellipse's turn; it takes no formula).
    fn hold_arc_ends(&mut self, sketch: SketchId, made: &[AnyId], radius: &Num, angles: [f64; 2]) -> Result<()> {
        let entity = made
            .iter()
            .find_map(|made| if let AnyId::Entity(id) = made { Some(*id) } else { None })
            .ok_or_else(|| Error::Internal("QymCAD did not create an arc".into()))?;
        let (centre, ends) = {
            let read = self.native.read();
            let doc = read.doc();
            let rec = doc.sketch(sketch).expect("resolved sketch");
            let points = rec.entities.get(entity).map(|row| row.kind.points()).unwrap_or_default();
            let [centre, first, second] = points.as_slice() else {
                return Err(Error::Internal("QymCAD did not create an arc with a centre and two ends".into()));
            };
            let at = |point: PointId| rec.point_at(point).expect("arc point");
            let ends: Vec<_> = [*first, *second].into_iter().map(|end| (end, at(end) - at(*centre))).collect();
            (*centre, ends)
        };
        self.dimension(
            sketch,
            ConstraintKind::Diameter { centre, size: RoundSize::Radius },
            radius.input()?,
            DimMode::Driving,
            HeldSize::Reference,
        )?;
        let new = |point: PointId| made.iter().any(|made| matches!(made, AnyId::SketchPoint(id) if *id == point));
        for (end, ray) in ends.into_iter().filter(|(end, _)| new(*end)) {
            // The angle asked for whose ray this end lies on (the native arc may keep its ends in either order).
            let off = |degrees: f64| {
                let (sin, cos) = degrees.to_radians().sin_cos();
                (Vec2 { x: cos, y: sin } * ray.length() - ray).length()
            };
            let degrees = if off(angles[0]) <= off(angles[1]) { angles[0] } else { angles[1] };
            let quarter = degrees.rem_euclid(90.0);
            let kind = if quarter.min(90.0 - quarter) < 1e-9 {
                if (degrees / 90.0).round().rem_euclid(2.0) == 0.0 {
                    ConstraintKind::Horizontal { first: centre, second: end }
                } else {
                    ConstraintKind::Vertical { first: centre, second: end }
                }
            } else {
                ConstraintKind::Orientation { side: LinePoints { start: centre, end }, turn: Angle::degrees(degrees) }
            };
            s_constrain(self, sketch, kind)?;
        }
        Ok(())
    }
}

fn s_constrain(s: &mut Session, sketch: SketchId, kind: ConstraintKind) -> Result<()> {
    s.sketch_op(SketchOp::Constrain(AddConstraint { sketch, kind, if_held: HeldTie::LeftOut }), "sketch_add")?;
    Ok(())
}
