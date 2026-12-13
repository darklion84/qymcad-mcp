//! Which current bodies `render` draws, by the old server's rules where QymCAD 0.2 allows them. QymCAD 0.2 draws shown
//! bodies only (`qymcad_scene::shown`), so a hidden body can only be skipped (`visible_only`), never included. (`export`
//! keeps its own selection in `export.rs`, with the same texts.)

use crate::error::{Error, Result};
use crate::session::Session;
use crate::BodyId;
use qymcad_rebuild::BodyKey;

/// A current body an output takes.
pub(crate) struct Chosen {
    pub(crate) id: BodyId,
    pub(crate) key: BodyKey,
    /// World-space B-rep bounding box, as `doc_info` reports it.
    pub(crate) bbox_world: [f64; 6],
}

/// The bodies an output takes, in result order, and the hidden ones the visibility filter skipped.
pub(crate) struct OutputBodies {
    pub(crate) drawn: Vec<Chosen>,
    pub(crate) skipped_hidden: Vec<BodyId>,
}

impl Session {
    /// The bodies `bodies` (all current results when `None`) names for an output; `doing` names it in refusals
    /// ("rendering", "exporting"). Refuses while any timeline node has a regeneration error.
    pub(crate) fn output_bodies(&self, bodies: Option<&[BodyId]>, visible_only: bool, doing: &str) -> Result<OutputBodies> {
        let errors = self.diagnostics().errors;
        if !errors.is_empty() {
            return Err(Error::Rebuild(errors.iter().map(ToString::to_string).collect()));
        }
        let results = self.result_bodies();
        let hidden_refused = || Error::Invalid(format!("{doing} hidden bodies is not available in QymCAD 0.2"));
        let chosen = |row: &crate::BodyInfo| -> Result<Chosen> {
            Ok(Chosen { id: row.body_id(), key: self.body_key(row.body_id())?, bbox_world: row.bbox_world })
        };
        let Some(asked) = bodies else {
            if results.is_empty() {
                return Err(Error::Invalid("the document has no bodies yet; build something first".into()));
            }
            let (shown, hidden): (Vec<_>, Vec<_>) = results.iter().partition(|row| row.visible);
            if !hidden.is_empty() && !visible_only {
                return Err(hidden_refused());
            }
            if shown.is_empty() {
                return Err(Error::Invalid("the document has no visible current bodies; show a body first".into()));
            }
            let drawn = shown.into_iter().map(chosen).collect::<Result<_>>()?;
            return Ok(OutputBodies { drawn, skipped_hidden: hidden.iter().map(|row| row.body_id()).collect() });
        };
        if asked.is_empty() {
            return Err(Error::Invalid("`bodies` is empty; omit it to use every result body".into()));
        }
        let mut drawn: Vec<Chosen> = Vec::new();
        for &id in asked {
            let key = self.require_current_body(id)?;
            let row = results
                .iter()
                .find(|row| self.body_key(row.body_id()).is_ok_and(|k| k == key))
                .ok_or_else(|| Error::Invalid(format!("{id} is not a current result body")))?;
            if !row.visible {
                if visible_only {
                    return Err(Error::Invalid(format!("body {} (`{}`) is hidden; show it first", row.body_id(), row.name)));
                }
                return Err(hidden_refused());
            }
            if !drawn.iter().any(|c| c.key == key) {
                drawn.push(chosen(row)?);
            }
        }
        Ok(OutputBodies { drawn, skipped_hidden: Vec::new() })
    }
}
