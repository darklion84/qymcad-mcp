//! Which current bodies `render` draws, by the old server's rules where QymCAD 0.2 allows them. QymCAD 0.2 draws shown
//! bodies only, by the scene's visibility rule (`qymcad_scene::shown`: the body's own tick, its Part and every Part above
//! it), so a hidden body can only be skipped (`visible_only`), never included. (`export` keeps its own selection in
//! `export.rs`, by QymCAD's export set, which applies the same rule, with the same texts.)

use crate::error::{Error, Result};
use crate::session::{words, Session};
use crate::BodyId;
use qymcad_doc::{AnyId, BodyRef, ItemRef};
use qymcad_rebuild::BodyKey;
use qymcad_scene::{HiddenBecause, Shown};
use std::collections::{HashMap, HashSet};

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
        // The timeline is read once for every body named below, not once per body.
        let keys = self.body_keys();
        let palette = qymcad_scheme::light();
        // Why each current body is not shown, by the scene's own rule (no view-state ticks).
        let hidden_because: Vec<Option<HiddenBecause>> = self.with_scene_input(&[], &palette, |input| {
            results
                .iter()
                .map(|row| match keys.key(row.body_id()) {
                    Ok(key) => match qymcad_scene::shown(input, ItemRef::Body(BodyRef::from(key))) {
                        Shown::Yes(_) => None,
                        Shown::No(why) => Some(why),
                    },
                    Err(_) => Some(HiddenBecause::Gone),
                })
                .collect()
        });
        let hidden_refused = || Error::Invalid(format!("{doing} hidden bodies is not available in QymCAD 0.2"));
        let chosen = |row: &crate::BodyInfo| -> Result<Chosen> {
            Ok(Chosen { id: row.body_id(), key: keys.key(row.body_id())?, bbox_world: row.bbox_world })
        };
        let Some(asked) = bodies else {
            if results.is_empty() {
                return Err(Error::Invalid("the document has no bodies yet; build something first".into()));
            }
            let (shown, hidden): (Vec<_>, Vec<_>) = results.iter().zip(&hidden_because).partition(|(_, why)| why.is_none());
            if !hidden.is_empty() && !visible_only {
                return Err(hidden_refused());
            }
            if shown.is_empty() {
                return Err(Error::Invalid("the document has no visible current bodies; show a body first".into()));
            }
            let drawn = shown.into_iter().map(|(row, _)| chosen(row)).collect::<Result<_>>()?;
            return Ok(OutputBodies { drawn, skipped_hidden: hidden.iter().map(|(row, _)| row.body_id()).collect() });
        };
        if asked.is_empty() {
            return Err(Error::Invalid("`bodies` is empty; omit it to use every result body".into()));
        }
        // Each result row by its key, the first row when several have one: a search of the rows per listed body would
        // cost the length of the list times the number of rows.
        let mut row_of: HashMap<BodyKey, (&crate::BodyInfo, &Option<HiddenBecause>)> = HashMap::new();
        for (row, why) in results.iter().zip(&hidden_because) {
            if let Ok(key) = keys.key(row.body_id()) {
                row_of.entry(key).or_insert((row, why));
            }
        }
        let mut drawn: Vec<Chosen> = Vec::new();
        let mut taken: HashSet<BodyKey> = HashSet::new();
        for &id in asked {
            let key = keys.current(id)?;
            let (row, why) = row_of.get(&key).copied().ok_or_else(|| Error::Invalid(format!("{id} is not a current result body")))?;
            if let Some(why) = why {
                if !visible_only {
                    return Err(hidden_refused());
                }
                let part = match why {
                    HiddenBecause::ComponentHidden { component } => {
                        let read = self.native.read();
                        let name = words().name(&qymcad_doc::display_name(&read.doc(), AnyId::Component(*component)));
                        format!(" (its Part `{name}` is hidden)")
                    }
                    _ => String::new(),
                };
                return Err(Error::Invalid(format!("body {} (`{}`) is hidden{part}; show it first", row.body_id(), row.name)));
            }
            if taken.insert(key) {
                drawn.push(chosen(row)?);
            }
        }
        Ok(OutputBodies { drawn, skipped_hidden: Vec::new() })
    }
}
