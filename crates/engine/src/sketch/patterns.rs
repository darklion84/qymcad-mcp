//! Native linked sketch patterns (`SketchOp::Pattern`): a row, a grid of rows or a turn of copies of curves.

use crate::error::Error;
use crate::error::Result;
use crate::session::Rebuild;
use crate::session::Session;
use crate::value::Num;
use crate::Id;
use qymcad_doc::{
    Id as NativeId, PatternField, PatternKind, PatternNumber, PatternRec, RowFrom, RowWay, SketchItem, SketchItemValue, SketchRec,
    ValueInput, ValueKey,
};
use qymcad_ops::{LinearLayout, OpRequest, PatternLayout, PatternRowBy, RowDirectionBy, SketchOp, SketchPattern};
use serde::Serialize;
use std::collections::HashMap;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct SketchPatternResult {
    pub pattern: Id,
    pub sketch: Id,
    pub source: Vec<Id>,
    pub created_instances: Vec<Id>,
    pub removed_instances: Vec<Id>,
    pub evaluated: HashMap<String, f64>,
    pub directions: HashMap<String, &'static str>,
    pub formulas: HashMap<String, String>,
    pub names: HashMap<String, String>,
    pub contours: Vec<crate::ContourInfo>,
    pub rebuild: Option<Rebuild>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SketchPatternKind {
    Linear { count: Num, dx: Num, dy: Num, count2: Option<Num>, dx2: Option<Num>, dy2: Option<Num> },
    Circular { count: Num, centre: [Num; 2], angle: Num },
}

impl Session {
    pub fn sketch_pattern_create(&mut self, sketch: Id, entities: &[Id], kind: &SketchPatternKind) -> Result<SketchPatternResult> {
        self.sketch_pattern_edit(sketch, entities, None, kind)
    }

    pub fn sketch_pattern_update(
        &mut self,
        sketch: Id,
        pattern: Id,
        entities: Option<&[Id]>,
        kind: &SketchPatternKind,
    ) -> Result<SketchPatternResult> {
        self.sketch_pattern_edit(sketch, entities.unwrap_or(&[]), Some(pattern), kind)
    }

    fn sketch_pattern_edit(
        &mut self,
        sketch: Id,
        entities: &[Id],
        pattern: Option<Id>,
        kind: &SketchPatternKind,
    ) -> Result<SketchPatternResult> {
        let id = self.sketch_id(sketch)?;
        let before = self.sketch_record(id);
        let (existing, source, points) = match pattern {
            Some(raw) => {
                let p = layout_patterns(&before)
                    .find(|p| p.id.raw() == raw)
                    .ok_or_else(|| Error::NotFound(format!("pattern {raw} in sketch {sketch}")))?;
                let stored: Vec<Id> = p.source.iter().map(|e| e.raw()).collect();
                if !entities.is_empty() && entities != stored.as_slice() {
                    return Err(Error::Invalid(format!("pattern update entities must equal the stored source {stored:?}")));
                }
                (Some(p.id), p.source.clone(), p.points.clone())
            }
            None => (None, self.curve_ids(id, entities)?, Vec::new()),
        };
        self.refuse_pattern_copies(id, &source)?;
        let layout = self.pattern_layout(kind)?;
        let old_copies = existing.and_then(|p| before.patterns.get(p)).map(|p| p.copies.clone()).unwrap_or_default();
        let op = SketchPattern { sketch: id, pattern: existing, source: source.clone(), points, layout };
        let args = serde_json::json!({"sketch": sketch, "pattern": pattern});
        // Every field of the reply is read inside the group: a read that fails takes the pattern back.
        self.edit_group("sketch_pattern", args, |s| {
            s.edit(&OpRequest::Sketch(SketchOp::Pattern(op)), "sketch_pattern", serde_json::Value::Null)?;
            let after = s.sketch_record(id);
            let made = match existing {
                Some(p) => p,
                None => after
                    .patterns
                    .ids()
                    .find(|p| !before.patterns.contains(*p))
                    .ok_or_else(|| Error::Internal("QymCAD did not create a sketch pattern".into()))?,
            };
            s.refresh_volumes();
            let new_copies = after.patterns.get(made).map(|p| p.copies.clone()).unwrap_or_default();
            let (evaluated, formulas, names, directions) = s.pattern_values(id, made);
            let detail = s.sketch_detail(sketch)?;
            Ok(SketchPatternResult {
                pattern: made.raw(),
                sketch,
                source: source.iter().map(|e| e.raw()).collect(),
                created_instances: new_copies.iter().filter(|e| !old_copies.contains(e)).map(|e| e.raw()).collect(),
                removed_instances: old_copies.iter().filter(|e| !new_copies.contains(e)).map(|e| e.raw()).collect(),
                evaluated,
                directions,
                formulas,
                names,
                contours: detail.summary.contours,
                rebuild: Some(s.current_rebuild()),
            })
        })
    }

    /// The native layout of the request, validated with the old server's strict counts and angle range.
    fn pattern_layout(&self, kind: &SketchPatternKind) -> Result<PatternLayout> {
        let number = |key: &str, n: &Num| -> Result<f64> {
            let value = self.eval_num(n)?;
            if !value.is_finite() {
                return Err(Error::Invalid(format!("pattern `{key}` is not finite")));
            }
            Ok(value)
        };
        let count = |key: &str, n: &Num| -> Result<f64> {
            let value = number(key, n)?;
            check_count(key, value)?;
            Ok(value)
        };
        let layout = match kind {
            SketchPatternKind::Linear { count: c, dx, dy, count2, dx2, dy2 } => {
                let mut total = count("count", c)?;
                number("dx", dx)?;
                number("dy", dy)?;
                if let Some(n) = count2 {
                    total *= count("count2", n)?;
                }
                let zero = Num::Value(0.0);
                let (dx2, dy2) = (dx2.as_ref().unwrap_or(&zero), dy2.as_ref().unwrap_or(&zero));
                number("dx2", dx2)?;
                number("dy2", dy2)?;
                check_total(total)?;
                let second = count2.as_ref().map(|n| self.pattern_row(n, dx2, dy2)).transpose()?;
                PatternLayout::Linear(Box::new(LinearLayout { first: self.pattern_row(c, dx, dy)?, second }))
            }
            SketchPatternKind::Circular { count: c, centre, angle } => {
                let total = count("count", c)?;
                check_total(total)?;
                let at = self.eval_num(&centre[0]).and_then(|x| Ok((x, self.eval_num(&centre[1])?)))?;
                if !at.0.is_finite() || !at.1.is_finite() {
                    return Err(Error::Invalid("circular pattern centre must be finite".into()));
                }
                let degrees = number("angle", angle)?;
                if !(degrees > 0.0 && degrees <= 360.0) {
                    return Err(Error::Invalid(format!("angle must be in (0, 360], got {degrees}")));
                }
                PatternLayout::Circular { centre: qymcad_math::Point2 { x: at.0, y: at.1 }, count: c.input()?, total_angle: angle.input()? }
            }
        };
        Ok(layout)
    }

    /// Evaluated numbers, stored inputs and given names of a pattern's values, by the keys `dimension_set` takes.
    fn pattern_values(&self, sketch: SketchId, pattern: NativeId<PatternRec>) -> PatternValues {
        let read = self.native.read();
        let doc = read.doc();
        let mut out = PatternValues::default();
        let Some(rec) = doc.sketch(sketch).and_then(|rec| rec.patterns.get(pattern)) else { return out };
        for (key, value_key) in pattern_keys(sketch, rec) {
            if let Some(direction) = step_direction(&doc, &value_key) {
                out.3.insert(key.clone(), direction);
            }
            if let Ok(number) = read.head().evaluation.number(&value_key) {
                out.0.insert(key.clone(), number);
            }
            if let Some(value) = qymcad_doc::stored_value(&doc, &value_key) {
                out.1.insert(key.clone(), input_text(value.input()));
            }
            if let Some(name) = doc.names().name_of(&value_key) {
                out.2.insert(key, name.as_str().into());
            }
        }
        out
    }
}

type SketchId = NativeId<SketchRec>;
type PatternValues = (HashMap<String, f64>, HashMap<String, String>, HashMap<String, String>, HashMap<String, &'static str>);

/// The patterns `sketch_pattern` makes and edits: every pattern of a layout, never a mirror.
pub(crate) fn layout_patterns(rec: &SketchRec) -> impl Iterator<Item = &PatternRec> {
    rec.patterns.iter().filter(|p| !matches!(p.kind, PatternKind::Mirror(_)))
}

/// The text a stored input was typed as.
pub(crate) fn input_text(input: &ValueInput) -> String {
    match input {
        ValueInput::Literal(number) => number.to_string(),
        ValueInput::Formula(formula) => formula.text().into(),
    }
}

/// The keys of a pattern's numbers: `count`, `count2`, and per row `dx`/`dy` (`dx2`/`dy2`) when it runs along a
/// sketch axis at angle 0, else `spacing` and `direction` (`spacing2`, `direction2`); a circular pattern's `count`
/// and total `angle`.
pub(crate) fn pattern_keys(sketch: SketchId, rec: &PatternRec) -> Vec<(String, ValueKey)> {
    let key = |field| ValueKey::SketchItem(SketchItemValue { sketch, item: SketchItem::Pattern(PatternNumber { pattern: rec.id, field }) });
    let mut out = Vec::new();
    match &rec.kind {
        PatternKind::Linear(linear) => {
            let rows = [(&linear.first, "", PatternField::Count, PatternField::Spacing, PatternField::Angle)].into_iter().chain(
                linear.second.as_ref().map(|r| (r, "2", PatternField::SecondCount, PatternField::SecondSpacing, PatternField::SecondAngle)),
            );
            for (row, suffix, count, spacing, angle) in rows {
                out.push((format!("count{suffix}"), key(count)));
                let along = matches!(row.direction.angle.input(), ValueInput::Literal(a) if *a == 0.0);
                match row.direction.from {
                    RowFrom::AxisX if along => out.push((format!("dx{suffix}"), key(spacing))),
                    RowFrom::AxisY if along => out.push((format!("dy{suffix}"), key(spacing))),
                    _ => {
                        out.push((format!("spacing{suffix}"), key(spacing)));
                        out.push((format!("direction{suffix}"), key(angle)));
                    }
                }
            }
        }
        PatternKind::Circular(_) => {
            out.push(("count".into(), key(PatternField::Count)));
            out.push(("angle".into(), key(PatternField::TotalAngle)));
        }
        PatternKind::Path(_) | PatternKind::Mirror(_) => {}
    }
    out
}

/// The text of a stored input, negated when `negated`: `-(f)` for a formula (or `f` back from `-(f)`), the negative
/// number for a literal.
/// The row of a linear pattern a spacing key belongs to, when the server shows it as a signed `dx`/`dy` (`dx2`/`dy2`):
/// a row along a sketch axis at the literal angle 0.
fn axis_row<'a>(doc: &qymcad_doc::DocView<'a>, key: &ValueKey) -> Option<(&'a PatternRec, bool)> {
    let ValueKey::SketchItem(SketchItemValue { sketch, item: SketchItem::Pattern(PatternNumber { pattern, field }) }) = key else {
        return None;
    };
    let second = match field {
        PatternField::Spacing => false,
        PatternField::SecondSpacing => true,
        _ => return None,
    };
    let rec = doc.sketch(*sketch)?.patterns.get(*pattern)?;
    let PatternKind::Linear(linear) = &rec.kind else { return None };
    let row = if second { linear.second.as_ref()? } else { &linear.first };
    let along = matches!(row.direction.angle.input(), ValueInput::Literal(a) if *a == 0.0);
    (along && matches!(row.direction.from, RowFrom::AxisX | RowFrom::AxisY)).then_some((rec, second))
}

/// Native row orientation, separate from the magnitude read by formulas.
pub(crate) fn step_direction(doc: &qymcad_doc::DocView<'_>, key: &ValueKey) -> Option<&'static str> {
    let (rec, second) = axis_row(doc, key)?;
    let PatternKind::Linear(linear) = &rec.kind else { return None };
    let row = if second { linear.second.as_ref()? } else { &linear.first };
    Some(if row.direction.way == RowWay::Against { "against" } else { "along" })
}

impl Session {
    /// A signed `dx`/`dy` written the way `sketch_pattern` writes it: a negative number runs against the axis as its
    /// length, anything else along it. The value door when the row keeps its way; the app's pattern edit (the way the
    /// Edit pattern dialog turns a row round) when it changes. `None` for any other key.
    pub(crate) fn signed_step_request(&self, key: &ValueKey, value: &Num) -> Result<Option<OpRequest>> {
        let doc = self.native.read().doc();
        let Some((rec, second)) = axis_row(&doc, key) else { return Ok(None) };
        let (spacing, way) = self.step_input(value)?;
        if (step_direction(&doc, key) == Some("against")) == (way == RowWay::Against) {
            return Ok(Some(OpRequest::Value(qymcad_ops::ValueOp::SetValue(qymcad_ops::SetValue { key: key.clone(), input: spacing }))));
        }
        let PatternKind::Linear(linear) = &rec.kind else { return Ok(None) };
        let row_by = |row: &qymcad_doc::PatternRow| PatternRowBy {
            count: row.count.input().clone(),
            spacing: row.spacing.input().clone(),
            direction: RowDirectionBy { from: row.direction.from, angle: row.direction.angle.input().clone(), way: row.direction.way },
        };
        let mut first = row_by(&linear.first);
        let mut other = linear.second.as_ref().map(row_by);
        let row = if second { other.as_mut().expect("second row") } else { &mut first };
        row.spacing = spacing;
        row.direction.way = way;
        let ValueKey::SketchItem(SketchItemValue { sketch, .. }) = key else { return Ok(None) };
        Ok(Some(OpRequest::Sketch(SketchOp::Pattern(SketchPattern {
            sketch: *sketch,
            pattern: Some(rec.id),
            source: rec.source.clone(),
            points: rec.points.clone(),
            layout: PatternLayout::Linear(Box::new(LinearLayout { first, second: other })),
        }))))
    }

    /// The `count`/`count2` rules of `sketch_pattern` for a count set alone: integral 2..=1000, at most 1000 copies with
    /// the other row's count.
    pub(crate) fn check_pattern_count(&self, key: &ValueKey, label: &str, value: f64) -> Result<()> {
        let ValueKey::SketchItem(SketchItemValue { sketch, item: SketchItem::Pattern(PatternNumber { pattern, field }) }) = key else {
            return Ok(());
        };
        let other = match field {
            PatternField::Count => PatternField::SecondCount,
            PatternField::SecondCount => PatternField::Count,
            _ => return Ok(()),
        };
        check_count(label, value)?;
        let read = self.native.read();
        let doc = read.doc();
        let has_second = doc
            .sketch(*sketch)
            .and_then(|rec| rec.patterns.get(*pattern))
            .is_some_and(|rec| matches!(&rec.kind, PatternKind::Linear(linear) if linear.second.is_some()));
        let other = ValueKey::SketchItem(SketchItemValue {
            sketch: *sketch,
            item: SketchItem::Pattern(PatternNumber { pattern: *pattern, field: other }),
        });
        let times = if has_second { read.head().evaluation.number(&other).unwrap_or(1.0) } else { 1.0 };
        check_total(value * times)
    }
}

/// One native row from the old `dx`/`dy` step. Native rows store a spacing and an angle: a step along one axis keeps its
/// formula as the spacing (a negative step runs against the axis); a diagonal step must be two literal numbers.
impl Session {
    fn step_input(&self, step: &Num) -> Result<(ValueInput, RowWay)> {
        if self.eval_num(step)? < 0.0 {
            Ok((step.negated().input()?, RowWay::Against))
        } else {
            Ok((step.input()?, RowWay::Along))
        }
    }

    fn pattern_row(&self, count: &Num, dx: &Num, dy: &Num) -> Result<PatternRowBy> {
        let literal = |n: &Num| match n.input() {
            Ok(ValueInput::Literal(v)) => Some(v),
            _ => None,
        };
        let along = |from, step: &Num| -> Result<PatternRowBy> {
            let (spacing, way) = self.step_input(step)?;
            Ok(PatternRowBy { count: count.input()?, spacing, direction: RowDirectionBy { from, angle: ValueInput::Literal(0.0), way } })
        };
        match (literal(dx), literal(dy)) {
        (_, Some(0.0)) => along(RowFrom::AxisX, dx),
        (Some(0.0), _) => along(RowFrom::AxisY, dy),
        (Some(x), Some(y)) => Ok(PatternRowBy {
            count: count.input()?,
            spacing: ValueInput::Literal(x.hypot(y)),
            direction: RowDirectionBy { from: RowFrom::AxisX, angle: ValueInput::Literal(y.atan2(x).to_degrees()), way: RowWay::Along },
        }),
        _ => Err(Error::Invalid(
            "a diagonal pattern step with a formula (dx and dy both nonzero) is not available in QymCAD 0.2: its rows store a spacing and an angle; give dx or dy as 0, or both as numbers".into(),
        )),
    }
    }
}

/// A count of copies, as `sketch_pattern` takes it: integral, 2 to 1000.
pub(crate) fn check_count(key: &str, value: f64) -> Result<()> {
    if !(2.0..=1000.0).contains(&value) || (value - value.round()).abs() > 1e-9 {
        return Err(Error::Invalid(format!("{key} must be an integral count from 2 to 1000, got {value}")));
    }
    Ok(())
}

pub(crate) fn check_total(total: f64) -> Result<()> {
    if total > 1000.0 {
        return Err(Error::Invalid(format!("{total} copies; a sketch pattern makes at most 1000")));
    }
    Ok(())
}

impl Session {
    /// The pattern of a sketch with this raw id, if any (layouts only).
    pub(crate) fn find_pattern(&self, raw: Id) -> Option<(SketchId, NativeId<PatternRec>)> {
        let doc = self.native.read().doc();
        doc.sketches().iter().find_map(|rec| layout_patterns(rec).find(|p| p.id.raw() == raw).map(|p| (rec.id, p.id)))
    }
}

impl Session {
    /// The sketch patterns whose evaluated layout lays more than 1000 instances (the source counted), by pattern: the
    /// rule `sketch_pattern` and `dimension_set` apply, read again after a value edit (`param_set`) that reaches a count
    /// through a formula (round D3, D3-11). QymCAD's own limit is 10 000 (`qymcad-value` `MAX_PATTERN_INSTANCES`).
    pub(crate) fn sketch_pattern_sizes(&self) -> std::collections::BTreeMap<NativeId<PatternRec>, (NativeId<SketchRec>, f64)> {
        let read = self.native.read();
        let doc = read.doc();
        let evaluation = &read.head().evaluation;
        let mut out = std::collections::BTreeMap::new();
        for sketch in doc.sketches().iter() {
            for pattern in layout_patterns(sketch) {
                let number = |field| {
                    let key = ValueKey::SketchItem(SketchItemValue {
                        sketch: sketch.id,
                        item: SketchItem::Pattern(PatternNumber { pattern: pattern.id, field }),
                    });
                    evaluation.number(&key).ok()
                };
                let total = match &pattern.kind {
                    PatternKind::Linear(linear) => {
                        let second = if linear.second.is_some() { number(PatternField::SecondCount) } else { Some(1.0) };
                        number(PatternField::Count).zip(second).map(|(a, b)| a.round() * b.round())
                    }
                    PatternKind::Circular(_) | PatternKind::Path(_) => number(PatternField::Count).map(f64::round),
                    PatternKind::Mirror(_) => None,
                };
                if let Some(total) = total.filter(|t| check_total(*t).is_err()) {
                    out.insert(pattern.id, (sketch.id, total));
                }
            }
        }
        out
    }
}
