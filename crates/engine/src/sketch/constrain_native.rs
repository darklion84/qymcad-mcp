//! Translate the MCP sketch reference grammar to native points, curve references and solver requests.

use super::native::{settled_sketch, PointId};
use super::{
    ConstrainSpec, Constrained, ConstraintKind as Kind, DistAxis, FrameRef, PointRole, PointRoleSel, SketchCurveKind, SketchCurveSel,
    SketchRef,
};
use crate::error::Result;
use crate::{Error, Id, Session};
use qymcad_curve2::Segment2;
use qymcad_doc::{
    ConstraintKind as Tie, CurveRef, CurveSide, DimMode, DistanceAxis, EntityKind, EntityRec, EntityUse, LaidCurves, LinePoints, RoundSize,
    SketchRec, SplineEnds, ValueInput,
};
use qymcad_ops::{AddConstraint, FreedomAnswer, HeldSize, HeldTie, SketchOp};

pub(super) fn find_curve<'a>(s: &Session, rec: &'a SketchRec, laid: LaidCurves<'_>, sel: &SketchCurveSel) -> Result<&'a EntityRec> {
    let entities: Vec<_> = match sel {
        SketchCurveSel::Id(id) => rec.entities.iter().filter(|entity| entity.id.raw() == *id).collect(),
        SketchCurveSel::Ids(ids) => {
            // Every id must be a curve of this sketch: one foreign id is not dropped to leave "exactly one".
            if ids.iter().any(|id| !rec.entities.ids().any(|entity| entity.raw() == *id)) {
                return Err(Error::Invalid("entities must name curves in the selected sketch".into()));
            }
            rec.entities.iter().filter(|entity| ids.contains(&entity.id.raw())).collect()
        }
        SketchCurveSel::Query(query) => {
            if query.kind.is_none() && query.nearest.is_none() {
                return Err(Error::Invalid("a curve query needs kind or nearest".into()));
            }
            if query.nearest.is_some() != query.within.is_some() {
                return Err(Error::Invalid("nearest and within must be given together".into()));
            }
            let candidates = rec.entities.iter().filter(|entity| {
                query.construction.is_none_or(|construction| construction == (entity.usage == EntityUse::Construction))
                    && query.kind.is_none_or(|kind| curve_kind(&entity.kind) == kind)
            });
            if let Some(([x, y], within)) = query.nearest.as_ref().zip(query.within.as_ref()) {
                let point = s.xy(x, y)?;
                let within = s.eval_num(within)?;
                if within <= 0.0 {
                    return Err(Error::Invalid("within must be positive".into()));
                }
                let mut ranked: Vec<_> = candidates
                    .filter_map(|entity| {
                        let nearest = rec.curve_as_laid(entity, laid)?.nearest(point);
                        let distance = nearest.point.distance(point);
                        (distance <= within).then_some((entity, distance))
                    })
                    .collect();
                ranked.sort_by(|a, b| a.1.total_cmp(&b.1));
                ranked.first().map_or_else(Vec::new, |(_, best)| {
                    ranked.iter().take_while(|(_, distance)| (distance - best).abs() <= 1e-6).map(|(entity, _)| *entity).collect()
                })
            } else {
                candidates.collect()
            }
        }
    };
    match entities.as_slice() {
        [one] => Ok(one),
        _ => Err(Error::Invalid(format!("curve selection must match exactly one curve; it matched {}", entities.len()))),
    }
}

fn curve_kind(kind: &EntityKind) -> SketchCurveKind {
    match kind {
        EntityKind::Line(_) => SketchCurveKind::Line,
        EntityKind::Circle { .. } => SketchCurveKind::Circle,
        EntityKind::Arc(_) => SketchCurveKind::Arc,
        EntityKind::Ellipse { span: None, .. } => SketchCurveKind::Ellipse,
        EntityKind::Ellipse { span: Some(_), .. } => SketchCurveKind::EllipseArc,
        EntityKind::Spline { .. } => SketchCurveKind::Spline,
    }
}

enum Ref<'a> {
    Point(PointId),
    Line(LinePoints),
    Entity(&'a EntityRec),
}

impl Ref<'_> {
    fn point(&self) -> Option<PointId> {
        match self {
            Self::Point(id) => Some(*id),
            Self::Entity(entity) => entity.kind.round_centre(),
            _ => None,
        }
    }

    fn line(&self) -> Option<LinePoints> {
        match self {
            Self::Line(line) | Self::Entity(EntityRec { kind: EntityKind::Line(line), .. }) => Some(*line),
            _ => None,
        }
    }

    fn curve(&self) -> Option<CurveRef> {
        match self {
            Self::Point(point) => Some(CurveRef::Point { point: *point }),
            Self::Line(line) => Some(CurveRef::Line(*line)),
            Self::Entity(entity) => Some(match &entity.kind {
                EntityKind::Line(line) => CurveRef::Line(*line),
                EntityKind::Circle { centre, .. } => CurveRef::Round { centre: *centre },
                EntityKind::Arc(arc) => CurveRef::Arc(*arc),
                EntityKind::Ellipse { frame, span, .. } => CurveRef::Oval { ellipse: *frame, span: *span },
                EntityKind::Spline { .. } => CurveRef::Spline { curve: entity.id },
            }),
        }
    }
}

pub(super) fn role_point(entity: &EntityRec, sel: &PointRoleSel) -> Option<PointId> {
    if (sel.role == PointRole::Node) != sel.node_index.is_some() {
        return None;
    }
    match (sel.role, &entity.kind) {
        (PointRole::Start, EntityKind::Line(line)) => Some(line.start),
        (PointRole::End, EntityKind::Line(line)) => Some(line.end),
        (PointRole::Start, EntityKind::Arc(arc)) => Some(arc.start),
        (PointRole::End, EntityKind::Arc(arc)) => Some(arc.end),
        (PointRole::Start, EntityKind::Ellipse { span: Some(span), .. }) => Some(span.from),
        (PointRole::End, EntityKind::Ellipse { span: Some(span), .. }) => Some(span.to),
        (PointRole::Centre, EntityKind::Ellipse { frame, .. }) => Some(frame.centre),
        (PointRole::Centre, kind) => kind.round_centre(),
        (PointRole::Major, EntityKind::Ellipse { frame, .. }) => Some(frame.major),
        (PointRole::Minor, EntityKind::Ellipse { frame, .. }) => Some(frame.minor),
        (PointRole::Start, EntityKind::Spline { nodes, ends: SplineEnds::Open }) => nodes.first().map(|n| n.point),
        (PointRole::End, EntityKind::Spline { nodes, ends: SplineEnds::Open }) => nodes.last().map(|n| n.point),
        (PointRole::Node, EntityKind::Spline { nodes, .. }) => nodes.get(sel.node_index?).map(|n| n.point),
        _ => None,
    }
}

fn resolve_ref<'a>(s: &Session, rec: &'a SketchRec, laid: LaidCurves<'_>, arg: &SketchRef) -> Result<Ref<'a>> {
    Ok(match arg {
        SketchRef::Id(raw) => {
            if let Some(id) = rec.points.ids().find(|id| id.raw() == *raw) {
                Ref::Point(id)
            } else if let Some(entity) = rec.entities.iter().find(|entity| entity.id.raw() == *raw) {
                Ref::Entity(entity)
            } else {
                return Err(Error::NotFound(format!("point or entity {raw} in sketch {}", rec.id.raw())));
            }
        }
        SketchRef::Frame(FrameRef::Origin) => Ref::Point(rec.frame.origin),
        SketchRef::Frame(axis) => Ref::Line(LinePoints {
            start: rec.frame.anchor,
            end: if *axis == FrameRef::XAxis { rec.frame.x_guide } else { rec.frame.y_guide },
        }),
        SketchRef::Curve(sel) => Ref::Entity(find_curve(s, rec, laid, sel)?),
        SketchRef::Point(sel) => Ref::Point(
            role_point(find_curve(s, rec, laid, &sel.curve)?, sel)
                .ok_or_else(|| Error::Invalid(format!("curve has no {:?} point", sel.role)))?,
        ),
    })
}

fn make_tie(rec: &SketchRec, request: &ConstrainSpec, refs: &[Ref<'_>]) -> Result<(Option<Tie>, Tie)> {
    let bad = || Error::Invalid(format!("invalid references for {:?}", request.kind));
    let point = |index: usize| refs.get(index).and_then(Ref::point).ok_or_else(bad);
    let line = |index: usize| refs.get(index).and_then(Ref::line).ok_or_else(bad);
    let curve = |index: usize| refs.get(index).and_then(Ref::curve).ok_or_else(bad);
    let ends = || -> Result<_> {
        let l = line(0)?;
        Ok((l.start, l.end))
    };
    let pair = || Ok((point(0)?, point(1)?));
    let mut before = None;
    let tie = match (request.kind, refs.len()) {
        (Kind::Horizontal | Kind::Vertical, 1 | 2) => {
            let (first, second) = if refs.len() == 1 { ends()? } else { pair()? };
            if request.kind == Kind::Horizontal {
                Tie::Horizontal { first, second }
            } else {
                Tie::Vertical { first, second }
            }
        }
        (Kind::Coincident | Kind::Concentric, 2) => {
            let (first, second) = pair()?;
            if request.kind == Kind::Concentric || refs.iter().all(|arg| matches!(arg, Ref::Entity(_))) {
                Tie::Concentric { first_centre: first, second_centre: second }
            } else {
                Tie::Coincident { first, second }
            }
        }
        (Kind::Parallel, 2) => Tie::Parallel { first: line(0)?, second: line(1)? },
        (Kind::Perpendicular, 2) => Tie::Perpendicular { first: line(0)?, second: line(1)? },
        (Kind::Collinear, 2) => Tie::Collinear { first: line(0)?, second: line(1)? },
        (Kind::Equal, 2) if refs.iter().all(|arg| arg.line().is_some()) => Tie::Equal { first: line(0)?, second: line(1)? },
        (Kind::Equal, 2) => Tie::EqualRadius { first_centre: point(0)?, second_centre: point(1)? },
        (Kind::Tangent, 2) => Tie::TangentCurves { first: curve(0)?, second: curve(1)?, near: None, at_end: None },
        (Kind::Midpoint, 2) => Tie::Midpoint { point: point(0)?, of: line(1)? },
        (Kind::PointOnLine, 2) if refs[1].line().is_some() => Tie::PointOnLine { point: point(0)?, line: line(1)? },
        (Kind::PointOnLine, 2) => Tie::PointOnCircle { point: point(0)?, centre: point(1)? },
        (Kind::PointOnCurve, 2) => Tie::PointOnCurve { point: point(0)?, curve: curve(1)? },
        (Kind::CurveDistance, 2) => Tie::CurveDistance { from: curve(0)?, to: curve(1)? },
        (Kind::Symmetric, 3) => Tie::Symmetric { first: point(0)?, second: point(1)?, axis: line(2)? },
        (Kind::Fix, 1) => Tie::Fixed { point: point(0)? },
        (Kind::Distance, 2) if refs.iter().any(|arg| arg.line().is_some()) => {
            let to = usize::from(refs[1].line().is_some());
            let line = line(to)?;
            let other = &refs[1 - to];
            let point = if let Some(other) = other.line() {
                if !request.reference {
                    before = Some(Tie::Parallel { first: other, second: line });
                }
                other.start
            } else {
                point(1 - to)?
            };
            let at = |id| rec.point_at(id).ok_or_else(bad);
            let segment = Segment2 { from: at(line.start)?, to: at(line.end)? };
            Tie::DistancePL { point, line, side: CurveSide::of(segment, at(point)?) }
        }
        (Kind::Distance, 1 | 2) => {
            let (first, second) = if refs.len() == 1 { ends()? } else { pair()? };
            let axis = match request.axis {
                DistAxis::Aligned => DistanceAxis::Aligned,
                DistAxis::X => DistanceAxis::Horizontal,
                DistAxis::Y => DistanceAxis::Vertical,
            };
            Tie::Distance { first, second, axis }
        }
        (Kind::Angle, 2) => Tie::AngleLines { first: line(0)?, second: line(1)? },
        (Kind::Diameter | Kind::Radius, 1) => {
            Tie::Diameter { centre: point(0)?, size: if request.kind == Kind::Diameter { RoundSize::Diameter } else { RoundSize::Radius } }
        }
        _ => return Err(bad()),
    };
    Ok((before, tie))
}

impl Session {
    pub(super) fn constrain_native(&mut self, sketch: Id, spec: &ConstrainSpec) -> Result<Constrained> {
        let id = self.sketch_id(sketch)?;
        let read = self.native.read();
        let held = read.doc().sketch(id).expect("resolved sketch");
        let derived = read.derived().sketch(id);
        let rec = settled_sketch(held, derived);
        let laid = LaidCurves::from(derived.map(|d| &d.projected));
        let refs = spec.refs.iter().map(|arg| resolve_ref(self, rec, laid, arg)).collect::<Result<Vec<_>>>()?;
        let (before, tie) = make_tie(rec, spec, &refs)?;
        // The radii of the round curves the call names, in order: a tangency is measured on these, not on another
        // curve that shares a centre (round D3, D3-13).
        let radii: Vec<f64> =
            refs.iter().filter_map(|r| if let Ref::Entity(e) = r { rec.radius_of(e).map(|r| r.mm) } else { None }).collect();
        let first = held.constraints.len();
        let asked = tie.clone();
        self.edit_group("sketch_constrain", serde_json::json!({"sketch": sketch}), |s| {
            if let Some(kind) = before {
                s.sketch_op(SketchOp::Constrain(AddConstraint { sketch: id, kind, if_held: HeldTie::LeftOut }), "sketch_constrain")?;
            }
            if tie.dimension_kind().is_some() {
                let value = match &spec.value {
                    Some(value) => value.input()?,
                    None if spec.reference => ValueInput::Literal(1.0),
                    None => return Err(Error::Invalid("a driving dimension needs a value".into())),
                };
                let mode = if spec.reference { DimMode::Driven } else { DimMode::Driving };
                s.dimension(id, tie, value, mode, HeldSize::Refused)?;
            } else {
                if spec.value.is_some() || spec.reference {
                    return Err(Error::Invalid("a geometric constraint does not take value or reference".into()));
                }
                s.sketch_op(SketchOp::Constrain(AddConstraint { sketch: id, kind: tie, if_held: HeldTie::LeftOut }), "sketch_constrain")?;
            }
            let read = s.native.read();
            let held = read.doc().sketch(id).expect("resolved sketch");
            let FreedomAnswer::Counted(freedom) = qymcad_ops::sketch_freedom(held, &read.head().evaluation, &read.trials()) else {
                return Err(Error::Internal("QymCAD sketch solver did not return degrees of freedom".into()));
            };
            if freedom.conflicts != 0 || freedom.unsolved != 0 {
                return Err(Error::Invalid("the constraint over-constrains the sketch or cannot be solved".into()));
            }
            let indices: Vec<_> = (first..held.constraints.len()).collect();
            let index = indices.last().copied();
            let measured = indices.is_empty().then(|| tangent_miss(held, &asked, &radii)).flatten();
            if let Some(miss) = measured.flatten().filter(|m| *m > qymcad_math::tol::TANGENT.to_radians()) {
                return Err(Error::Invalid(format!(
                    "the curves are not tangent ({:.4} degrees off where they meet): QymCAD 0.2 judges this tangency held already and does not write it (F-041); nothing was changed; make them touch first (move an end, or draw the line from the touching point) and constrain again",
                    miss.to_degrees()
                )));
            }
            Ok(Constrained {
                index,
                indices,
                note: index.is_none().then(|| match measured {
                    // An ellipse or a spline: QymCAD left the tie out as held, and the server has no measure of it.
                    Some(None) => "QymCAD 0.2 judges this tangency held already and wrote nothing; not verified: the server cannot measure the tangency of an ellipse or a spline, check the curves".into(),
                    _ => "the constraint already holds".into(),
                }),
                dof: (freedom.free as i32, freedom.redundant as i32),
            })
        })
    }

    pub(super) fn touching_circle(&mut self, sketch: Id, spec: &super::TangentCircleSpec) -> Result<super::Added> {
        let id = self.sketch_id(sketch)?;
        let read = self.native.read();
        let derived = read.derived().sketch(id);
        let rec = settled_sketch(read.doc().sketch(id).expect("resolved sketch"), derived);
        let laid = LaidCurves::from(derived.map(|d| &d.projected));
        let curves = spec.curves.iter().map(|sel| find_curve(self, rec, laid, sel).map(|entity| entity.id)).collect::<Result<Vec<_>>>()?;
        if curves[0] == curves[1] {
            return Err(Error::Invalid("give two different curves".into()));
        }
        let near = self.xy(&spec.near[0], &spec.near[1])?;
        let shape = qymcad_ops::Shape::Circle(qymcad_ops::CircleBy::Touching { curves, near, radius: spec.radius.input()? });
        let made = self.draw(id, shape, spec.construction)?;
        Ok(self.added(id, &made))
    }
}

/// How far a tangency the app left out as held already misses, as an angle (F-041): the app judges a tie held by the
/// rank of its row at the solution, and a line ending on an arc's end adds no rank there while it still crosses the arc.
/// The angle between the tangents of the two curves where they cross ([`round_pair_miss`], and for a line the angle
/// at which it cuts the circle), on the radii of the curves the call names (`radii`, in order). `None` for a tie that
/// is no tangency; `Some(None)` for a tangency the server cannot measure (an ellipse, a spline, a missing point).
fn tangent_miss(sketch: &SketchRec, tie: &Tie, radii: &[f64]) -> Option<Option<f64>> {
    enum Side {
        Line(LinePoints),
        Round(qymcad_doc::Id<qymcad_doc::SketchPointRec>),
    }
    let side = |curve: &CurveRef| match curve {
        CurveRef::Line(line) => Some(Side::Line(*line)),
        CurveRef::Round { centre } => Some(Side::Round(*centre)),
        CurveRef::Arc(arc) => Some(Side::Round(arc.centre)),
        _ => None,
    };
    let radius = |centre| {
        let round = sketch.entities.iter().find(|e| match &e.kind {
            EntityKind::Circle { centre: at, .. } => *at == centre,
            EntityKind::Arc(arc) => arc.centre == centre,
            _ => false,
        })?;
        sketch.radius_of(round).map(|r| r.mm)
    };
    let line_and_round = |line: LinePoints, centre, r: f64| {
        let (p, q, c) = (sketch.point_at(line.start)?, sketch.point_at(line.end)?, sketch.point_at(centre)?);
        let length = p.distance(q);
        if length <= 0.0 || r <= 0.0 {
            return None;
        }
        let distance = ((q.x - p.x) * (c.y - p.y) - (q.y - p.y) * (c.x - p.x)).abs() / length;
        Some(if distance <= r { (distance / r).acos() } else { (distance - r) / r })
    };
    let named = |k: usize, centre| radii.get(k).copied().or_else(|| radius(centre));
    let two_rounds = |first, second, touch: Option<qymcad_doc::Touch>| {
        let (r1, r2) = (named(0, first)?, named(1, second)?);
        let gap = sketch.point_at(first)?.distance(sketch.point_at(second)?);
        Some(round_pair_miss(r1, r2, gap, touch))
    };
    Some(match tie {
        Tie::Tangent { line, centre, fallback_radius } => line_and_round(*line, *centre, named(0, *centre).unwrap_or(fallback_radius.mm)),
        Tie::CircleTangent { first_centre, second_centre, touch } => two_rounds(*first_centre, *second_centre, Some(*touch)),
        Tie::TangentCurves { first, second, .. } => match (side(first), side(second)) {
            (Some(Side::Line(line)), Some(Side::Round(centre))) | (Some(Side::Round(centre)), Some(Side::Line(line))) => {
                named(0, centre).and_then(|r| line_and_round(line, centre, r))
            }
            (Some(Side::Round(a)), Some(Side::Round(b))) => two_rounds(a, b, None),
            (Some(Side::Line(_)), Some(Side::Line(_))) => return None,
            _ => None,
        },
        _ => return None,
    })
}

/// The angle between the tangents of two circles of radii `r1`, `r2` whose centres are `gap` apart, where they cross:
/// the angle between the radii to a crossing point (law of cosines), against a straight angle for circles touching
/// outside and against zero for one inside the other (`touch`; `None`: the nearer). Circles that do not cross miss
/// by their gap over the larger radius, as before.
fn round_pair_miss(r1: f64, r2: f64, gap: f64, touch: Option<qymcad_doc::Touch>) -> f64 {
    if gap > r1 + r2 || gap < (r1 - r2).abs() || r1 <= 0.0 || r2 <= 0.0 {
        let outside = (gap - (r1 + r2)).abs();
        let inside = (gap - (r1 - r2).abs()).abs();
        let miss = match touch {
            Some(qymcad_doc::Touch::External) => outside,
            Some(_) => inside,
            None => outside.min(inside),
        };
        return miss / r1.max(r2);
    }
    let between = ((r1 * r1 + r2 * r2 - gap * gap) / (2.0 * r1 * r2)).clamp(-1.0, 1.0).acos();
    let (outside, inside) = (std::f64::consts::PI - between, between);
    match touch {
        Some(qymcad_doc::Touch::External) => outside,
        Some(_) => inside,
        None => outside.min(inside),
    }
}

#[cfg(test)]
mod tangent_tests {
    /// Round D3 (D3-13): two arcs of radius 10 meeting at 179° (their tangents 1° apart) were judged by the relative
    /// error of their centre distance, 7.6e-5, under the 1e-4 rad tolerance; the angle between the tangents is 1°.
    #[test]
    fn two_arcs_one_degree_apart_miss_by_one_degree() {
        let gap = (200.0 - 200.0 * 179.0_f64.to_radians().cos()).sqrt();
        assert!((20.0 - gap) / 10.0 < 1e-4, "the old measure let it pass");
        let miss = super::round_pair_miss(10.0, 10.0, gap, Some(qymcad_doc::Touch::External));
        assert!((miss.to_degrees() - 1.0).abs() < 1e-9, "{}", miss.to_degrees());
        assert!(super::round_pair_miss(10.0, 10.0, 20.0, Some(qymcad_doc::Touch::External)) < 1e-6);
        assert!(super::round_pair_miss(10.0, 4.0, 6.0, None) < 1e-6, "inside");
    }
}
