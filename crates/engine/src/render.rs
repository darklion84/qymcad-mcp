//! A small CPU renderer: an orthographic, shaded view of result bodies with dark feature edges, as a PNG, so an
//! agent (a vision model) can look at what it built.
//!
//! Adapted from QymCAD's thumbnail rasterizer `render_component_thumbnail`
//! (`crates/qymcad/src/gui/render_scene.rs` in QymCAD v0.1.0-dev.20261001, AGPL-3.0-or-later like this crate; it is
//! `pub(crate)` in the app crate, so it is copied rather than called). Kept from it: the body display meshes placed
//! by their transform, the isometric camera basis of `Cam3::default()`, back-face culling, the edge-function
//! triangle fill with a z-buffer. Changed: any view and size, a fit to the projected extent, a light fixed to the
//! camera, a light background, 2×2 supersampling, and edges drawn where the B-rep face under a pixel changes (an
//! id buffer), which gives face boundaries and silhouettes with hidden lines removed.

use crate::error::Error;
use crate::error::Result;
use crate::session::Session;
use crate::Id;
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;

/// A view direction. Orthographic; +Z is up in every side view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum View {
    /// Isometric from front-right-top (camera at +X −Y +Z), QymCAD's default camera.
    #[default]
    Iso,
    /// From +Z looking down: +X right, +Y up.
    Top,
    /// From −Z looking up: +X right, −Y up.
    Bottom,
    /// From −Y: +X right, +Z up.
    Front,
    /// From +Y: −X right, +Z up.
    Back,
    /// From −X: −Y right, +Z up.
    Left,
    /// From +X: +Y right, +Z up.
    Right,
}

impl View {
    /// How the world axes appear on screen, for the caption.
    pub fn describe(self) -> &'static str {
        match self {
            View::Iso => "isometric from front-right-top: +X to the lower right, +Y to the upper right, +Z up",
            View::Top => "from above: +X right, +Y up",
            View::Bottom => "from below: +X right, -Y up",
            View::Front => "from the front (-Y): +X right, +Z up",
            View::Back => "from the back (+Y): -X right, +Z up",
            View::Left => "from the left (-X): -Y right, +Z up",
            View::Right => "from the right (+X): +Y right, +Z up",
        }
    }
}

/// A rendered image.
#[derive(Clone, Debug)]
pub struct Rendered {
    /// PNG file bytes (8-bit RGB).
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub view: View,
    /// The bodies drawn.
    pub bodies: Vec<Id>,
    /// Hidden current bodies omitted by the opt-in visibility filter.
    pub skipped_hidden: Vec<Id>,
    /// World-space union of the drawn bodies' B-rep bounding boxes, `[xmin, ymin, zmin, xmax, ymax, zmax]` mm.
    pub bbox: [f64; 6],
}

/// Pixel limits for one side of the image.
pub const RENDER_MIN_SIDE: u32 = 64;

pub const RENDER_MAX_SIDE: u32 = 2048;

/// The background colour (sRGB). Anything else in an image is the model or its edges.
pub const RENDER_BACKGROUND: [u8; 3] = [246, 247, 249];

#[allow(unused_variables)]
impl Session {
    // PORT-STUB: QymCAD 0.2 has a public windowless CPU renderer, crate `qymcad-raster` (`view.rs:29`
    // `picture_of_view`, `view.rs:62` `thumbnail`, `CpuRenderer`, `Picture::png`) fed by `qymcad_scene::scene_of` as
    // the app's `qymcad/src/scene.rs:196-216` does; that crate is not a dependency of this workspace (absent from
    // Cargo.lock) and step 4b adds none. Taking it is one package of the same git tag (its own dependencies are locked).
    /// Render with opt-in visibility filtering; explicitly selected hidden bodies are refused.
    /// Precondition: the current thread must not hold the kernel gate (F-069/F-073).
    pub fn render_visible(&self, view: View, width: u32, height: u32, bodies: Option<&[Id]>, visible_only: bool) -> Result<Rendered> {
        Err(Error::NotPorted("render_visible"))
    }
}
