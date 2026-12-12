//! Native Part clones and copies (ADR 0053): the app's tree actions «Сделать клон» (`Project::clone_part`) and
//! Copy/Paste of a Part (`Project::clone_component`).

use crate::assembly::PartRef;
use crate::assembly::PartRotation;
use crate::error::Error;
use crate::error::Result;
use crate::session::Session;
use serde_json::Value;

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// The app's tree Copy then «Вставить сюда» on the Part's row (`clone_component` into its parent assembly): a deep
    /// copy of every body with an independent recipe. Formulas are copied verbatim, so global parameters still
    /// drive the copy. Joints and connectors are not copied. Without a placement the copy stands where the source
    /// stands, as natively; grounding is copied too.
    pub fn part_copy(
        &mut self,
        source: &PartRef,
        name: &str,
        translation_mm: Option<[f64; 3]>,
        rotation: Option<&PartRotation>,
    ) -> Result<Value> {
        Err(Error::NotPorted("part_copy"))
    }

    // PORT-STUB
    /// The app's «Сделать клон» (`act-clone-part`): a new root-child Part whose one PartInstance node repeats the
    /// source's body. A clone of a clone repeats the original. Without a placement the app's place beside the
    /// source is kept. Refused for a source with other than one solid body (F-146).
    pub fn part_instance(
        &mut self,
        source: &PartRef,
        name: &str,
        translation_mm: Option<[f64; 3]>,
        rotation: Option<&PartRotation>,
    ) -> Result<Value> {
        Err(Error::NotPorted("part_instance"))
    }
}
