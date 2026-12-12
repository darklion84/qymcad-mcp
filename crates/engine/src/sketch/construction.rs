//! `sketch_edit` op construction: the app's toggle of sketch curves between ordinary and construction geometry.

use crate::error::Error;
use crate::error::Result;
use crate::session::Session;
use crate::sketch::EditedSketch;
use crate::Id;
use qymcad_doc::EntityUse;
use qymcad_ops::{SetUse, SketchOp};
use serde::Serialize;

/// A curve and whether it is construction geometry after the edit.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ConstructionState {
    pub id: Id,
    pub construction: bool,
}

/// What a construction edit did: the usual sketch-edit report and the final state of each named curve.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ConstructionEdit {
    pub edit: EditedSketch,
    pub entities: Vec<ConstructionState>,
}

impl Session {
    /// The app's `toggle_construction` (button, X key): one state for the whole set, construction while any
    /// member is ordinary, ordinary once all are construction. `to` states the state the caller wants; when the
    /// app's rule would give the other state the call is refused unchanged, so a repeated call cannot invert.
    /// The switch itself is the app's `SetConstruction` with that one state.
    pub fn sketch_construction(&mut self, sketch: Id, entities: &[Id], to: bool) -> Result<ConstructionEdit> {
        if entities.is_empty() {
            return Err(Error::Invalid("entities must be non-empty".into()));
        }
        let id = self.sketch_id(sketch)?;
        let rec = self.sketch_record(id);
        let mut curves = Vec::new();
        for raw in entities {
            if let Some(entity) = rec.entities.ids().find(|e| e.raw() == *raw) {
                if !curves.contains(&entity) {
                    curves.push(entity);
                }
                continue;
            }
            let what = if rec.texts.ids().any(|t| t.raw() == *raw) {
                "is a sketch text, which the app's construction toggle does not switch (it is set when the text is created)"
            } else if rec.points.ids().any(|p| p.raw() == *raw) {
                "is a sketch point, not a curve; the app's construction toggle switches curves only"
            } else {
                "is not a curve of this sketch"
            };
            return Err(Error::Invalid(format!("entity {raw} {what}")));
        }
        self.refuse_pattern_copies(id, &curves)?;
        let ordinary_left = curves.iter().any(|e| rec.entities.get(*e).is_some_and(|e| e.usage != EntityUse::Construction));
        if ordinary_left != to {
            return Err(Error::Invalid(format!(
                "the app's toggle gives the whole set one state, and these curves would become {}; they are already all {}",
                if ordinary_left { "construction" } else { "ordinary" },
                if to { "construction" } else { "ordinary" }
            )));
        }
        let usage = if to { EntityUse::Construction } else { EntityUse::Geometry };
        let edit = self.report_sketch_edit(sketch, |s, sketch| {
            s.sketch_op(SketchOp::SetConstruction(SetUse { sketch, entities: curves.clone(), usage }), "sketch_edit")?;
            Ok(Vec::new())
        })?;
        let after = self.sketch_record(id);
        let entities = curves
            .iter()
            .filter_map(|e| after.entities.get(*e))
            .map(|e| ConstructionState { id: e.id.raw(), construction: e.usage == EntityUse::Construction })
            .collect();
        Ok(ConstructionEdit { edit, entities })
    }
}
