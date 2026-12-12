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
        let made = self.edit_group("sketch_pattern", args, |s| {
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
            Ok(made)
        })?;
        let after = self.sketch_record(id);
        let new_copies = after.patterns.get(made).map(|p| p.copies.clone()).unwrap_or_default();
        let (evaluated, formulas, names) = self.pattern_values(id, made);
        let detail = self.sketch_detail(sketch)?;
        Ok(SketchPatternResult {
            pattern: made.raw(),
            sketch,
            source: source.iter().map(|e| e.raw()).collect(),
            created_instances: new_copies.iter().filter(|e| !old_copies.contains(e)).map(|e| e.raw()).collect(),
            removed_instances: old_copies.iter().filter(|e| !new_copies.contains(e)).map(|e| e.raw()).collect(),
            evaluated,
            formulas,
            names,
            contours: detail.summary.contours,
            rebuild: Some(self.current_rebuild()),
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
            if !(2.0..=1000.0).contains(&value) || (value - value.round()).abs() > 1e-9 {
                return Err(Error::Invalid(format!("{key} must be an integral count from 2 to 1000, got {value}")));
            }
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
                let second = count2.as_ref().map(|n| row(n, dx2, dy2)).transpose()?;
                PatternLayout::Linear(Box::new(LinearLayout { first: row(c, dx, dy)?, second }))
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
type PatternValues = (HashMap<String, f64>, HashMap<String, String>, HashMap<String, String>);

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

/// One native row from the old `dx`/`dy` step. Native rows store a spacing and an angle: a step along one axis keeps its
/// formula as the spacing (a negative literal runs against the axis); a diagonal step must be two literal numbers.
fn row(count: &Num, dx: &Num, dy: &Num) -> Result<PatternRowBy> {
    let literal = |n: &Num| match n.input() {
        Ok(ValueInput::Literal(v)) => Some(v),
        _ => None,
    };
    let along = |from, step: &Num| -> Result<PatternRowBy> {
        let (spacing, way) = match literal(step) {
            Some(v) if v < 0.0 => (ValueInput::Literal(-v), RowWay::Against),
            _ => (step.input()?, RowWay::Along),
        };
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

fn check_total(total: f64) -> Result<()> {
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
