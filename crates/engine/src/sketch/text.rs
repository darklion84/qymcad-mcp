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

impl TextFont {
    /// The built-in default face (Arial face 0); the MCP layer exempts it from its path checks.
    pub const DEFAULT_PATH: &'static str = "/System/Library/Fonts/Supplemental/Arial.ttf";
}

/// The largest font file read (brief decision 5: a regular file of at most 64 MiB).
const MAX_FONT_BYTES: u64 = 64 * 1024 * 1024;

/// The longest text outlined in one call, in characters (U6 F1, U7 F4): QymCAD keeps every glyph's contours in the
/// document; the app itself sets no limit.
pub const MAX_TEXT_CHARS: usize = 4096;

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
    pub font: Option<TextFont>,
    /// Resolved font family recorded at creation.
    pub family: Option<String>,
    /// Em height in mm, rather than visible capital height.
    pub height: Option<f64>,
    /// Baseline anchor in sketch coordinates, mm.
    pub at: [f64; 2],
    /// Rotation about the baseline anchor, degrees.
    pub angle: f64,
    /// Construction text does not contribute profiles.
    pub construction: bool,
    /// Number of saved closed glyph loops, including counters.
    pub contours: usize,
}

impl Session {
    /// Bake and add a native text object. Geometry is fixed because native height edits can swap profiles.
    pub fn sketch_text(&mut self, sketch: Id, a: &TextSpec) -> Result<Id> {
        self.draw_text(sketch, a)
    }
}

impl Session {
    fn draw_text(&mut self, sketch: Id, spec: &TextSpec) -> Result<Id> {
        use qymcad_curve2::text::{family_name, label};
        use qymcad_doc::{AnyId, FontRef, GlyphLoop, ValueInput};
        use qymcad_math::{Angle, Length, Point2};
        use qymcad_ops::{Shape, TextBy};
        use qymcad_phrase::Said;

        let id = self.sketch_id(sketch)?;
        let length = spec.text.chars().count();
        if length > MAX_TEXT_CHARS {
            return Err(Error::Invalid(format!("text has {length} characters, at most {MAX_TEXT_CHARS}")));
        }
        let default = TextFont { path: TextFont::DEFAULT_PATH.into(), index: 0 };
        let font = spec.font.as_ref().unwrap_or(&default);
        let path = std::path::Path::new(&font.path);
        let allowed = path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "ttf" | "ttc" | "otf" | "otc"));
        if !allowed {
            return Err(Error::Invalid("font file must end in .ttf, .ttc, .otf or .otc".into()));
        }
        let font_path = path.canonicalize().map_err(|error| Error::Io(format!("font {}: {error}", font.path)))?;
        if font_path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_none_or(|ext| !matches!(ext.to_ascii_lowercase().as_str(), "ttf" | "ttc" | "otf" | "otc"))
        {
            return Err(Error::Invalid("font target must end in .ttf, .ttc, .otf or .otc".into()));
        }
        if !spec.height.is_finite()
            || spec.height <= 0.0
            || !spec.angle.is_finite()
            || !spec.at.iter().all(|coordinate| coordinate.is_finite())
        {
            return Err(Error::Invalid("text needs finite coordinates and angle and a positive height".into()));
        }
        let bytes = read_font(&font_path).map_err(|error| match error {
            FontRead::Io(error) => Error::Io(format!("font {}: {error}", font.path)),
            FontRead::NotAFile => Error::Invalid(format!("font {} is not a regular file", font.path)),
            FontRead::TooLarge => {
                Error::Invalid(format!("font {} is larger than {MAX_FONT_BYTES} bytes (64 MiB), the most a font file may be", font.path))
            }
        })?;
        let family = family_name(&bytes, font.index)
            .ok_or_else(|| Error::Invalid(format!("unreadable font face {} in {}", font.index, font.path)))?;
        let traced = label(&qymcad_curve2::text::TextSpec {
            font: &bytes,
            face: font.index,
            text: &spec.text,
            height: Length::mm(1.0),
            origin: Point2::ORIGIN,
        })
        .map_err(|error| Error::Invalid(crate::session::words().say(&error.phrase())))?;
        // The characters that have contours, gathered once: one pass over the rows, not one per character (U6 F1).
        let outlined: std::collections::BTreeSet<usize> =
            traced.iter().filter(|row| !row.curves.is_empty()).map(|row| row.character).collect();
        let missing: String = spec
            .text
            .chars()
            .enumerate()
            .filter(|(index, ch)| !ch.is_whitespace() && !outlined.contains(index))
            .map(|(_, ch)| ch)
            .collect();
        if !missing.is_empty() {
            return Err(Error::Invalid(format!("font has no outline contours for {missing:?}")));
        }
        let outlines = traced
            .into_iter()
            .filter(|row| !row.curves.is_empty())
            .map(|row| GlyphLoop { character: row.character as u32, curves: row.curves })
            .collect();
        let shape = Shape::Text(TextBy {
            at: Point2 { x: spec.at[0], y: spec.at[1] },
            content: spec.text.clone(),
            height: ValueInput::Literal(spec.height),
            turn: Angle::degrees(spec.angle),
            outlines,
            font: Some(FontRef { family, path: font.path.clone(), face: font.index }),
        });
        self.draw(id, shape, spec.construction)?
            .into_iter()
            .find_map(|made| match made {
                AnyId::Text(id) => Some(id.raw()),
                _ => None,
            })
            .ok_or_else(|| Error::Internal("QymCAD did not create a text record".into()))
    }
}

enum FontRead {
    Io(std::io::Error),
    NotAFile,
    TooLarge,
}

/// The bytes of a regular font file of at most [`MAX_FONT_BYTES`]: the path is a regular file before it is opened (a
/// FIFO or a device would block the open), and the file opened is checked again and read with the limit (the race with
/// another process swapping the path in between is a known limit, `docs/ARCHITECTURE.md`).
fn read_font(path: &std::path::Path) -> std::result::Result<Vec<u8>, FontRead> {
    use std::io::Read;
    if !std::fs::metadata(path).map_err(FontRead::Io)?.is_file() {
        return Err(FontRead::NotAFile);
    }
    let file = std::fs::File::open(path).map_err(FontRead::Io)?;
    let meta = file.metadata().map_err(FontRead::Io)?;
    if !meta.is_file() {
        return Err(FontRead::NotAFile);
    }
    if meta.len() > MAX_FONT_BYTES {
        return Err(FontRead::TooLarge);
    }
    let mut bytes = Vec::new();
    file.take(MAX_FONT_BYTES + 1).read_to_end(&mut bytes).map_err(FontRead::Io)?;
    if bytes.len() as u64 > MAX_FONT_BYTES {
        return Err(FontRead::TooLarge);
    }
    Ok(bytes)
}
