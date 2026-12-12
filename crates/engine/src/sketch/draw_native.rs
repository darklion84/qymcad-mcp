//! Translate sketch arguments into the application's drawing and dimension requests.

use super::{Added, AddedPoint, ArcSpec, LineSpec, PolylineSpec, RectAnchor, RectSpec, Xy};
use crate::error::Result;
use crate::{Error, Id, Num, Session};
use qymcad_doc::{AnyId, ConstraintKind, DimMode, RoundSize, SplineEnds, Turning};
use qymcad_math::{Point2, Vec2};
use qymcad_ops::{ArcBy, CircleBy, FigureSize, HeldSize, LineBy, PolylineBy, RectBy, SetFigure, Shape, SketchOp, Spot};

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
        let (start, end) = match (&arc.r, &arc.start_angle, &arc.end_angle, &arc.start, &arc.end) {
            (None, None, None, Some(start), Some(end)) => (start.clone(), end.clone()),
            (Some(radius), Some(start), Some(end), None, None) => {
                let coordinate = |origin: &Num, angle: &Num, trig: &str, value: f64| {
                    if [origin, radius, angle].iter().all(|arg| matches!(arg, Num::Value(_))) {
                        Num::Value(value)
                    } else {
                        let text = |num: &Num| match num {
                            Num::Value(v) => v.to_string(),
                            Num::Expr(s) => s.clone(),
                        };
                        Num::Expr(format!("({})+({})*{trig}({})", text(origin), text(radius), text(angle)))
                    }
                };
                let xy = |angle: &Num| -> Result<Xy> {
                    let r = self.eval_num(radius)?;
                    let (sin, cos) = self.eval_num(angle)?.to_radians().sin_cos();
                    Ok(Xy(coordinate(&arc.cx, angle, "cos", centre.x + r * cos), coordinate(&arc.cy, angle, "sin", centre.y + r * sin)))
                };
                (xy(start)?, xy(end)?)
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
            if arc.dimensioned {
                for (&point, (x, y)) in added.points.iter().zip([(&arc.cx, &arc.cy), (&start.0, &start.1), (&end.0, &end.1)]) {
                    s.locate_new(id, &made, point, x, y)?;
                }
            }
            Ok(added)
        })
    }
}
