//! The report every native sketch edit returns, read by comparing the sketch record before and after the edit, and
//! the strict selectors the edits share.

use super::constrain_native::find_curve;
use super::native::{settled_sketch, PointId, SketchId};
use super::{ConstraintInfo, EditedSketch, PointSel, SketchCurveSel};
use crate::error::Result;
use crate::{Error, Id, Session};
use qymcad_doc::{ConstraintRec, DimMode, EntityRec, Id as NativeId, LaidCurves, SketchRec};
use qymcad_ops::{sketch_freedom, FreedomAnswer};
use std::collections::BTreeSet;

pub(super) type EntityId = NativeId<EntityRec>;

impl Session {
    /// The sketch record as the document holds it now.
    pub(super) fn sketch_record(&self, id: SketchId) -> SketchRec {
        self.native.read().doc().sketch(id).expect("resolved sketch").clone()
    }

    /// Run native edits of one sketch and report what they changed. `edit` returns the driving dimensions that hold
    /// the sizes asked for, in the order of the request.
    pub(super) fn report_sketch_edit(
        &mut self,
        sketch: Id,
        edit: impl FnOnce(&mut Self, SketchId) -> Result<Vec<NativeId<ConstraintRec>>>,
    ) -> Result<EditedSketch> {
        let id = self.sketch_id(sketch)?;
        let before = self.sketch_record(id);
        let before_rows = self.sketch_detail(sketch)?.constraints;
        // One unit also when called outside a tool: a refusal after a native step takes that step back.
        self.edit_group("sketch_edit", serde_json::json!({"sketch": sketch}), |s| {
            let dimensions = edit(s, id)?;
            s.edit_report(sketch, &before, &before_rows, dimensions)
        })
    }

    /// What a sketch edit changed, from the record before it and the record now.
    fn edit_report(
        &self,
        sketch: Id,
        before: &SketchRec,
        before_rows: &[ConstraintInfo],
        dimensions: Vec<NativeId<ConstraintRec>>,
    ) -> Result<EditedSketch> {
        let id = self.sketch_id(sketch)?;
        let after = self.sketch_record(id);
        let detail = self.sketch_detail(sketch)?;
        let index_after = |constraint: NativeId<ConstraintRec>| after.constraints.iter().position(|c| c.id == constraint);
        let dimensions = dimensions
            .into_iter()
            .map(|constraint| index_after(constraint).ok_or_else(|| Error::Internal("an edit dimension is not in the sketch".into())))
            .collect::<Result<Vec<_>>>()?;
        let gone: Vec<ConstraintInfo> = before
            .constraints
            .iter()
            .zip(before_rows)
            .filter(|(constraint, _)| !after.constraints.contains(constraint.id))
            .map(|(_, row)| row.clone())
            .collect();
        let dropped_formulas = gone.iter().filter(|row| row.expr.as_deref().is_some_and(|e| !e.is_empty())).cloned().collect();
        Ok(EditedSketch {
            created_entities: after.entities.ids().filter(|e| !before.entities.contains(*e)).map(NativeId::raw).collect(),
            removed_entities: before.entities.ids().filter(|e| !after.entities.contains(*e)).map(NativeId::raw).collect(),
            changed_entities: after
                .entities
                .iter()
                .filter(|entity| before.entities.get(entity.id).is_some_and(|old| !same_entity(before, &after, old, entity)))
                .map(|entity| entity.id.raw())
                .collect(),
            created_points: after.points.ids().filter(|p| !before.points.contains(*p)).map(NativeId::raw).collect(),
            removed_points: before.points.ids().filter(|p| !after.points.contains(*p)).map(NativeId::raw).collect(),
            dimensions,
            dropped_formulas,
            released_offsets: before.offsets.ids().filter(|o| !after.offsets.contains(*o)).map(NativeId::raw).collect(),
            released_constraints: gone,
            dof: detail.summary.dof,
            free_points: self.free_points(id)?.into_iter().map(NativeId::raw).collect(),
        })
    }

    /// The points some motion the constraints allow still moves.
    pub(super) fn free_points(&self, id: SketchId) -> Result<BTreeSet<PointId>> {
        let read = self.native.read();
        let rec = read.doc().sketch(id).expect("resolved sketch");
        let rec = settled_sketch(rec, read.derived().sketch(id));
        match sketch_freedom(rec, read.head().evaluation.as_ref(), &read.trials()) {
            FreedomAnswer::Counted(freedom) => Ok(freedom.free_points),
            _ => Err(Error::Internal("QymCAD sketch solver did not return degrees of freedom".into())),
        }
    }

    /// Exactly one curve of the sketch.
    pub(super) fn one_curve(&self, id: SketchId, sel: &SketchCurveSel) -> Result<EntityId> {
        let read = self.native.read();
        let rec = read.doc().sketch(id).expect("resolved sketch");
        let laid = LaidCurves::from(read.derived().sketch(id).map(|d| &d.projected));
        find_curve(self, rec, laid, sel).map(|entity| entity.id)
    }

    /// A nonempty set of curves: ids (each must be a curve of the sketch; duplicates removed) or one query match.
    pub(super) fn some_curves(&self, id: SketchId, sel: &SketchCurveSel) -> Result<Vec<EntityId>> {
        let ids = match sel {
            SketchCurveSel::Id(raw) => vec![*raw],
            SketchCurveSel::Ids(raw) => raw.clone(),
            SketchCurveSel::Query(_) => return Ok(vec![self.one_curve(id, sel)?]),
        };
        self.curve_ids(id, &ids)
    }

    /// Curve ids of the sketch, in the order given, duplicates removed; refuses an empty list and unknown ids.
    pub(super) fn curve_ids(&self, id: SketchId, raw: &[Id]) -> Result<Vec<EntityId>> {
        if raw.is_empty() {
            return Err(Error::Invalid("entities must be non-empty".into()));
        }
        let read = self.native.read();
        let rec = read.doc().sketch(id).expect("resolved sketch");
        let mut out: Vec<EntityId> = Vec::new();
        for raw in raw {
            let entity = rec
                .entities
                .ids()
                .find(|entity| entity.raw() == *raw)
                .ok_or_else(|| Error::Invalid("entities must name curves in the selected sketch".into()))?;
            if !out.contains(&entity) {
                out.push(entity);
            }
        }
        Ok(out)
    }

    /// A point of the sketch: an id, the origin, or a role on one curve.
    pub(super) fn one_point(&self, id: SketchId, sel: &PointSel) -> Result<PointId> {
        let read = self.native.read();
        let rec = read.doc().sketch(id).expect("resolved sketch");
        match sel {
            PointSel::Id(raw) => rec
                .points
                .ids()
                .find(|point| point.raw() == *raw)
                .ok_or_else(|| Error::NotFound(format!("point {raw} in sketch {}", self.sketch_node(id).map_or(0, NativeId::raw)))),
            PointSel::Origin(_) => Ok(rec.frame.origin),
            PointSel::Role(role) => {
                let laid = LaidCurves::from(read.derived().sketch(id).map(|d| &d.projected));
                let entity = find_curve(self, rec, laid, &role.curve)?;
                super::constrain_native::role_point(entity, role)
                    .ok_or_else(|| Error::Invalid(format!("curve has no {:?} point", role.role)))
            }
        }
    }

    /// Refuses curves that are copies laid by a sketch pattern: the pattern lays them again from its source. The
    /// copy of a mirror is not refused here: the mirror is no `sketch_pattern`, and its ties of symmetry answer for it.
    pub(super) fn refuse_pattern_copies(&self, id: SketchId, entities: &[EntityId]) -> Result<()> {
        let read = self.native.read();
        let rec = read.doc().sketch(id).expect("resolved sketch");
        for entity in entities {
            if let Some(pattern) =
                rec.patterns.iter().find(|p| !matches!(p.kind, qymcad_doc::PatternKind::Mirror(_)) && p.copies.contains(entity))
            {
                return Err(Error::Invalid(format!(
                    "entity {} is an instance of sketch pattern {}; edit the pattern instead",
                    entity.raw(),
                    pattern.id.raw()
                )));
            }
        }
        Ok(())
    }

    /// The new driving dimensions of a sketch, in record order.
    pub(super) fn new_driving_dimensions(before: &SketchRec, after: &SketchRec) -> Vec<NativeId<ConstraintRec>> {
        after
            .constraints
            .iter()
            .filter(|c| !before.constraints.contains(c.id) && c.dimension().is_some_and(|d| d.mode == DimMode::Driving))
            .map(|c| c.id)
            .collect()
    }
}

fn same_entity(before: &SketchRec, after: &SketchRec, old: &EntityRec, new: &EntityRec) -> bool {
    old == new
        && new
            .kind
            .points()
            .into_iter()
            .all(|point| before.points.get(point).zip(after.points.get(point)).is_some_and(|(a, b)| a.at == b.at))
}
