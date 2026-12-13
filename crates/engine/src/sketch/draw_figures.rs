//! Native drawings with typed size fields or dimensions.

use super::native::SketchId;
use super::{Added, EllipseArcSpec, EllipseSpec, PolygonSpec, SlotSpec, SplineSpec, Xy};
use crate::error::Result;
use crate::{Error, Id, Num, Session};
use qymcad_doc::{AnyId, ConstraintKind, DimensionValue, EntityKind, RoundSize, SketchItem, SketchItemValue, SplineEnds, ValueKey};
use qymcad_math::{Point2, Vec2};
use qymcad_ops::{
    EllipseArcBy, EllipseBy, FigureSize, OpRequest, PolygonBy, PolygonFit, SetFigure, SetUse, SetValue, Shape, SketchOp, SlotBy, SplineBy,
    ValueOp,
};

impl Session {
    pub(super) fn draw_polygon(&mut self, sketch: Id, spec: &PolygonSpec, sides: &Num) -> Result<Added> {
        let id = self.sketch_id(sketch)?;
        let centre = self.xy(&spec.cx, &spec.cy)?;
        let count = self.eval_num(sides)?;
        if count.fract() != 0.0 || !(3.0..=64.0).contains(&count) {
            return Err(Error::Invalid(format!("polygon sides must be an integer in 3..=64, got {count}")));
        }
        let zero = Num::Value(0.0);
        let angle = spec.angle.as_ref().unwrap_or(&zero);
        let vertex = match (&spec.r, &spec.vertex) {
            (Some(radius), None) => {
                let r = self.eval_num(radius)?;
                if r <= 0.0 {
                    return Err(Error::Invalid(format!("polygon radius must be positive, got {r}")));
                }
                let (sin, cos) = self.eval_num(angle)?.to_radians().sin_cos();
                centre + Vec2 { x: r * cos, y: r * sin }
            }
            (None, Some(Xy(x, y))) if spec.angle.is_none() => {
                if spec.dimensioned && (x.expr().is_some() || y.expr().is_some()) {
                    return Err(Error::Invalid("polygon vertex coordinate formulas are not available in QymCAD 0.2".into()));
                }
                self.xy(x, y)?
            }
            _ => return Err(Error::Invalid("give polygon r or vertex, not both".into())),
        };
        if !spec.dimensioned {
            return Err(Error::Invalid("an undimensioned polygon is not available in QymCAD 0.2".into()));
        }
        let shape =
            Shape::Polygon(PolygonBy { first: self.spot(id, centre), second: vertex, sides: sides.input()?, fit: PolygonFit::Inscribed });
        self.edit_group("sketch_add", serde_json::json!({"sketch":sketch}), |s| {
            let made = s.draw(id, shape, spec.construction)?;
            if spec.construction {
                let entities = made
                    .iter()
                    .filter_map(|made| match made {
                        AnyId::Entity(id) => Some(*id),
                        _ => None,
                    })
                    .collect();
                s.sketch_op(
                    SketchOp::SetConstruction(SetUse { sketch: id, entities, usage: qymcad_doc::EntityUse::Construction }),
                    "sketch_add",
                )?;
            }
            let added = s.added(id, &made);
            let figure = made
                .iter()
                .find_map(|made| match made {
                    AnyId::Figure(id) => Some(*id),
                    _ => None,
                })
                .ok_or_else(|| Error::Internal("QymCAD did not create a polygon figure".into()))?;
            s.locate_new(id, &made, added.points[0], &spec.cx, &spec.cy)?;
            if let Some(radius) = &spec.r {
                let rec = s.native.read().doc().sketch(id).expect("resolved sketch");
                let dimension = rec
                    .constraints
                    .iter()
                    .find(|c| {
                        matches!(c.kind,
                    ConstraintKind::Diameter { centre, size: RoundSize::Radius } if centre.raw() == added.points[0])
                    })
                    .ok_or_else(|| Error::Internal("QymCAD did not create the polygon radius".into()))?
                    .id;
                s.set_sketch_number(ValueKey::Dimension(DimensionValue { sketch: id, constraint: dimension }), radius)?;
                if spec.angle.is_some() {
                    s.set_item(id, SketchItem::PolygonTurn(figure), angle)?;
                }
            }
            Ok(added)
        })
    }

    pub(super) fn draw_slot(&mut self, sketch: Id, spec: &SlotSpec) -> Result<Added> {
        let id = self.sketch_id(sketch)?;
        let first = self.xy(&spec.x1, &spec.y1)?;
        let second = self.xy(&spec.x2, &spec.y2)?;
        let shape = Shape::Slot(SlotBy { first: self.spot(id, first), second, width: spec.width.input()? });
        self.edit_group("sketch_add", serde_json::json!({"sketch":sketch}), |s| {
            let made = s.draw(id, shape, spec.construction)?;
            let mut added = s.added(id, &made);
            let rec = s.native.read().doc().sketch(id).expect("resolved sketch");
            let centres: Vec<_> = made
                .iter()
                .filter_map(|made| match made {
                    AnyId::Entity(entity) => rec.entities.get(*entity)?.kind.round_centre(),
                    _ => None,
                })
                .rev()
                .map(qymcad_doc::Id::raw)
                .collect();
            let [first, second] = centres.as_slice() else {
                return Err(Error::Internal("QymCAD did not create two slot centres".into()));
            };
            added.points = centres.clone();
            if spec.dimensioned {
                s.locate_new(id, &made, *first, &spec.x1, &spec.y1)?;
                s.locate_new(id, &made, *second, &spec.x2, &spec.y2)?;
                let figure = made
                    .iter()
                    .find_map(|made| match made {
                        AnyId::Figure(id) => Some(*id),
                        _ => None,
                    })
                    .ok_or_else(|| Error::Internal("QymCAD did not create a slot figure".into()))?;
                let size = FigureSize::Slot { length: None, width: Some(spec.width.input()?) };
                s.sketch_op(SketchOp::SetFigure(SetFigure { sketch: id, figure, size, references: Vec::new() }), "sketch_add")?;
            } else if spec.width.expr().is_some_and(|text| text.parse::<f64>().is_err()) {
                return Err(Error::Invalid("a free slot with a driving width is not available in QymCAD 0.2".into()));
            }
            Ok(added)
        })
    }

    pub(super) fn draw_spline(&mut self, sketch: Id, spec: &SplineSpec) -> Result<Added> {
        let id = self.sketch_id(sketch)?;
        let points = spec.points.iter().map(|Xy(x, y)| self.xy(x, y)).collect::<Result<Vec<_>>>()?;
        let (kind, need) = if spec.closed { ("closed", 3) } else { ("open", 2) };
        if points.len() < need {
            return Err(Error::Invalid(format!("a {kind} spline needs at least {need} points, got {}", points.len())));
        }
        for (i, point) in points.iter().enumerate() {
            if let Some(j) = points[..i].iter().position(|earlier| point.distance(*earlier) <= 1e-6) {
                return Err(Error::Invalid(format!("spline nodes {j} and {i} coincide (must be more than 1e-6 mm apart)")));
            }
        }
        let nodes = points.into_iter().map(|point| self.spot(id, point)).collect();
        let ends = if spec.closed { SplineEnds::Closed } else { SplineEnds::Open };
        self.edit_group("sketch_add", serde_json::json!({"sketch":sketch}), |s| {
            let made = s.draw(id, Shape::Spline(SplineBy { nodes, ends }), spec.construction)?;
            let added = s.added(id, &made);
            if spec.dimensioned {
                for (point, Xy(x, y)) in added.points.iter().zip(&spec.points) {
                    s.locate_new(id, &made, *point, x, y)?;
                }
            }
            Ok(added)
        })
    }

    fn set_sketch_number(&mut self, key: ValueKey, value: &Num) -> Result<()> {
        self.edit(&OpRequest::Value(ValueOp::SetValue(SetValue { key, input: value.input()? })), "sketch_add", serde_json::Value::Null)?;
        Ok(())
    }

    fn set_item(&mut self, sketch: SketchId, item: SketchItem, value: &Num) -> Result<()> {
        self.set_sketch_number(ValueKey::SketchItem(SketchItemValue { sketch, item }), value)
    }

    pub(super) fn draw_ellipse(&mut self, sketch: Id, spec: &EllipseSpec, arc: Option<&EllipseArcSpec>) -> Result<Added> {
        let id = self.sketch_id(sketch)?;
        let centre = self.xy(&spec.cx, &spec.cy)?;
        let rx = self.eval_num(&spec.rx)?;
        let ry = self.eval_num(&spec.ry)?;
        let turn = self.eval_num(&spec.turn)?;
        if rx <= 0.0 || ry <= 0.0 || !(0.0..=180.0).contains(&turn) {
            return Err(Error::Invalid("ellipse axes must be positive and turn must be between 0 and 180 degrees".into()));
        }
        let (sin, cos) = turn.to_radians().sin_cos();
        let major = Vec2 { x: rx * cos, y: rx * sin };
        let minor = Vec2 { x: -ry * sin, y: ry * cos };
        let ellipse = EllipseBy { centre: self.spot(id, centre), major: centre + major, through: centre + minor };
        let shape = if let Some(arc) = arc {
            let formula = |num: &Num| num.expr().is_some_and(|text| text.parse::<f64>().is_err());
            if spec.dimensioned && [&spec.cx, &spec.cy, &spec.rx, &spec.ry, &spec.turn].into_iter().any(formula) {
                // QymCAD 0.2 holds no end angle of an elliptical arc (its ends are free points on the curve): a formula
                // that later moves the centre or changes the axes or the turn would slide the ends along the curve.
                return Err(Error::Invalid(
                    "a dimensioned elliptical arc takes numbers only in QymCAD 0.2: it holds no end angle, so a formula change of its centre, axes or turn would move its ends along the curve; give numbers, or dimensioned: false".into(),
                ));
            }
            let end = |angle: &Num| -> Result<Point2> {
                let degrees = self.eval_num(angle)?;
                if degrees <= 0.0 || degrees >= 180.0 {
                    return Err(Error::Invalid("ellipse-arc endpoint angles must be strictly between 0 and 180 degrees".into()));
                }
                if angle.expr().is_some_and(|text| text.parse::<f64>().is_err()) {
                    return Err(Error::Invalid("elliptical arc endpoint formulas are not available in QymCAD 0.2".into()));
                }
                let (sin, cos) = degrees.to_radians().sin_cos();
                Ok(centre + major * cos + minor * sin)
            };
            let start = end(&arc.start_angle)?;
            let end = end(&arc.end_angle)?;
            let (start, end) = if arc.ccw { (start, end) } else { (end, start) };
            Shape::EllipseArc(EllipseArcBy { ellipse, start, end })
        } else {
            Shape::Ellipse(ellipse)
        };
        self.edit_group("sketch_add", serde_json::json!({"sketch":sketch}), |s| {
            let made = s.draw(id, shape, spec.construction)?;
            let added = s.added(id, &made);
            if spec.dimensioned {
                let entity = made
                    .iter()
                    .find_map(|made| match made {
                        AnyId::Entity(id) => Some(*id),
                        _ => None,
                    })
                    .ok_or_else(|| Error::Internal("QymCAD did not create an ellipse".into()))?;
                s.locate_new(id, &made, added.points[0], &spec.cx, &spec.cy)?;
                let double = |num: &Num| match num {
                    Num::Value(v) => Num::Value(v * 2.0),
                    Num::Expr(s) => Num::Expr(format!("2*({s})")),
                };
                s.set_item(id, SketchItem::EllipseWidth(entity), &double(&spec.rx))?;
                s.set_item(id, SketchItem::EllipseHeight(entity), &double(&spec.ry))?;
                s.set_item(id, SketchItem::EllipseTurn(entity), &spec.turn)?;
                if arc.is_some() {
                    let rec = s.native.read().doc().sketch(id).expect("resolved sketch");
                    let Some(EntityKind::Ellipse { span: Some(span), .. }) = rec.entities.get(entity).map(|row| &row.kind) else {
                        return Err(Error::Internal("QymCAD did not create an ellipse arc".into()));
                    };
                    let ends = [span.from, span.to];
                    let points = ends.map(|end| rec.point_at(end).expect("ellipse arc endpoint"));
                    for (end, point) in ends.into_iter().zip(points) {
                        s.locate(id, end, &point.x.into(), &point.y.into())?;
                    }
                }
            }
            Ok(added)
        })
    }
}
