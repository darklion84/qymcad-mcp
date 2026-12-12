//! Native text glyph baking with fixed numeric geometry and an explicit, persisted font.

use crate::error::Error;
use crate::error::Result;
use crate::session::Session;
use crate::Id;
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;

/// A deterministic font file and face; family substitution is never performed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TextFont {
    /// Absolute or relative font file path, retained in the native document.
    pub path: String,
    /// Face within the file or collection (default 0).
    #[serde(default)]
    pub index: u32,
}

/// Fixed text geometry. Recreate the text to change height; upstream contour identities are unstable.
#[derive(Clone, Debug)]
pub struct TextSpec {
    /// Label characters, all of which must be supported by the font.
    pub text: String,
    /// Baseline anchor in sketch coordinates, mm.
    pub at: [f64; 2],
    /// Positive em height, mm; a literal value rather than a formula.
    pub height: f64,
    /// Rotation about the baseline anchor, degrees.
    pub angle: f64,
    /// Font file and face; omitted selects Supplemental Arial.ttf face 0.
    pub font: Option<TextFont>,
    /// Construction text is visible in the sketch but contributes no profile contours.
    pub construction: bool,
}

/// A native sketch text record and its baked contour count.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TextInfo {
    /// Native text id, accepted by sketch_remove's entity argument.
    pub id: Id,
    /// Original label.
    pub text: String,
    /// Recorded file and face, needed when retyping in the app.
    pub font: TextFont,
    /// Resolved font family recorded at creation.
    pub family: String,
    /// Em height in mm, rather than visible capital height.
    pub height: f64,
    /// Baseline anchor in sketch coordinates, mm.
    pub at: [f64; 2],
    /// Rotation about the baseline anchor, degrees.
    pub angle: f64,
    /// Construction text does not contribute profiles.
    pub construction: bool,
    /// Number of saved closed glyph loops, including counters.
    pub contours: usize,
}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// Bake and add a native text object. Geometry is fixed because native height edits can swap profiles.
    pub fn sketch_text(&mut self, sketch: Id, a: &TextSpec) -> Result<Id> {
        Err(Error::NotPorted("sketch_text"))
    }
}
