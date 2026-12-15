//! A picture of the model as QymCAD 0.2 draws it on the processor: the app's own scene (`qymcad_scene::scene_of`),
//! camera (`qymcad_view`, a standard view framed on the whole scene as the thumbnail of a part is) and CPU renderer
//! (`qymcad_raster::CpuRenderer` through `picture_of_view`, the door of the app's screenshot and help pictures). This
//! module only chooses the inputs: which bodies (view-state ticks, `HandShown`, which change no document), which
//! standard view, the light palette, edges on, no floor grid. No geometry, camera or light of its own.

use crate::error::Error;
use crate::error::Result;
use crate::session::Session;
use crate::BodyId;
use qymcad_doc::{BodyRef, ItemRef, Visibility};
use qymcad_math::Point3;
use qymcad_ops::ContextPath;
use qymcad_raster::{Canvas, CpuRenderer, EdgeLook, FaceLook, FloorLook, FrameInput, Grid, NoLetters, OverlayList, PixelSize};
use qymcad_scene::{DocCurves, Editing, HandShown, Outlines, SceneCache, SceneInput, SegmentBudget, ShowRules};
use qymcad_settings::{FaceShading, GhostAlpha};
use qymcad_view::{orbit_of, scene_extent, Camera, Projection, Scale, ScreenPoint, ScreenRect, StandardView, ViewState};
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;
use std::collections::HashSet;

/// A view direction. Orthographic; +Z is up in every side view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum View {
    /// Isometric from front-right-top (camera at +X −Y +Z), QymCAD's home view.
    #[default]
    Iso,
    /// From +Z looking down: +X right, +Y up.
    Top,
    /// From −Z looking up: −X right, +Y up.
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
            View::Bottom => "from below: -X right, +Y up",
            View::Front => "from the front (-Y): +X right, +Z up",
            View::Back => "from the back (+Y): -X right, +Z up",
            View::Left => "from the left (-X): -Y right, +Z up",
            View::Right => "from the right (+X): +Y right, +Z up",
        }
    }

    /// The app's standard view of the same name (`qymcad_view::StandardView`); iso is its home view.
    fn standard(self) -> StandardView {
        match self {
            View::Iso => StandardView::Home,
            View::Top => StandardView::Top,
            View::Bottom => StandardView::Bottom,
            View::Front => StandardView::Front,
            View::Back => StandardView::Back,
            View::Left => StandardView::Left,
            View::Right => StandardView::Right,
        }
    }
}

/// A rendered image.
#[derive(Clone, Debug)]
pub struct Rendered {
    /// PNG file bytes (8-bit RGBA, opaque), as QymCAD's `Picture::png` writes them.
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub view: View,
    /// The bodies drawn.
    pub bodies: Vec<BodyId>,
    /// Hidden current bodies omitted by the opt-in visibility filter.
    pub skipped_hidden: Vec<BodyId>,
    /// World-space union of the drawn bodies' `bbox_world` (their display meshes placed), `[xmin, ymin, zmin, xmax, ymax, zmax]` mm.
    pub bbox: [f64; 6],
}

/// Pixel limits for one side of the image.
pub const RENDER_MIN_SIDE: u32 = 64;

pub const RENDER_MAX_SIDE: u32 = 2048;

/// The background colour (sRGB): the 3D view's background in QymCAD's light palette. Anything else in an image is
/// the model or its edges.
pub fn render_background() -> [u8; 3] {
    let c = qymcad_scheme::light().colour(qymcad_scheme::Role::ViewportBg);
    [c.r, c.g, c.b]
}

impl Session {
    /// Render with opt-in visibility filtering. QymCAD 0.2 draws shown bodies only, so hidden bodies are refused unless
    /// `visible_only`, which skips them (an explicitly listed hidden body is refused either way).
    /// Precondition: the current thread must not hold the kernel gate (F-069/F-073).
    pub fn render_visible(&self, view: View, width: u32, height: u32, bodies: Option<&[BodyId]>, visible_only: bool) -> Result<Rendered> {
        for (what, v) in [("width", width), ("height", height)] {
            if !(RENDER_MIN_SIDE..=RENDER_MAX_SIDE).contains(&v) {
                return Err(Error::Invalid(format!("{what} must be {RENDER_MIN_SIDE}..={RENDER_MAX_SIDE} pixels, got {v}")));
            }
        }
        let chosen = self.output_bodies(bodies, visible_only, "rendering")?;
        let palette = qymcad_scheme::light();
        let wanted: HashSet<BodyRef> = chosen.drawn.iter().map(|b| BodyRef::from(b.key)).collect();
        // The other bodies are put aside by view-state ticks, as the tree's eye does without touching the document.
        let hand: Vec<HandShown> = {
            let read = self.native.read();
            let all: Vec<BodyRef> = read.derived().bodies().keys().map(|key| BodyRef::from(*key)).collect();
            all.into_iter()
                .filter(|body| !wanted.contains(body))
                .map(|body| HandShown { item: ItemRef::Body(body), visibility: Visibility::Hidden })
                .collect()
        };
        let scene = self.with_scene_input(&hand, &palette, |input| qymcad_scene::scene_of(input, &mut SceneCache::default()));
        // The caption names what the scene holds, not what was asked for.
        let in_scene: HashSet<ItemRef> = scene.items().iter().map(|item| item.item()).collect();
        let drawn: Vec<&crate::output_bodies::Chosen> =
            chosen.drawn.iter().filter(|b| in_scene.contains(&ItemRef::Body(b.key.into()))).collect();
        if let Some(missing) = chosen.drawn.iter().find(|b| !in_scene.contains(&ItemRef::Body(b.key.into()))) {
            return Err(Error::Internal(format!("QymCAD did not draw body {}", missing.id)));
        }
        let whole = qymcad_raster::whole_scene(&scene).ok_or_else(|| Error::Invalid("the selected bodies have no display mesh".into()))?;
        let size = PixelSize { width, height };
        let start = Camera {
            frame: qymcad_math::Placement::IDENTITY,
            orbit: orbit_of(view.standard()),
            target: whole.centre().unwrap_or(Point3::ORIGIN),
            scale: Scale::px_per_mm(1.0),
            framed_at: Scale::px_per_mm(1.0),
            projection: Projection::Ortho,
            viewport: ScreenRect { min: ScreenPoint { x: 0.0, y: 0.0 }, max: ScreenPoint { x: f64::from(width), y: f64::from(height) } },
            scene: scene_extent(whole),
        };
        let mut state = ViewState::new(qymcad_view::View::Space(start));
        if let Some(fit) = qymcad_raster::fit_whole(&scene) {
            let _framed = state.apply(fit);
        }
        let camera = state.camera().copied().unwrap_or(start);
        let overlays = OverlayList::new();
        let frame = FrameInput {
            scene: &scene,
            camera: &camera,
            overlays: &overlays,
            palette: &palette,
            floor: FloorLook { grid: Grid::Hidden, canvas: Canvas::Viewport },
            faces: FaceLook { shading: FaceShading::Smooth, ghost: GhostAlpha::default() },
            edges: EdgeLook::On { picked: &[], budget: SegmentBudget::FRAME },
            pixels: size,
            letters: &NoLetters,
        };
        let mut renderer = CpuRenderer::new(crate::session::thread_budget()?);
        let refused = |why: qymcad_raster::PictureRefused| Error::Internal(format!("QymCAD did not draw the picture: {why:?}"));
        let picture = qymcad_raster::picture_of_view(&mut renderer, &frame, size).map_err(refused)?;
        let png = picture.png().map_err(refused)?;
        let mut bbox = [f64::INFINITY, f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
        for b in &drawn {
            for k in 0..3 {
                bbox[k] = bbox[k].min(b.bbox_world[k]);
                bbox[k + 3] = bbox[k + 3].max(b.bbox_world[k + 3]);
            }
        }
        let bodies = drawn.iter().map(|b| b.id).collect();
        Ok(Rendered { png, width, height, view, bodies, skipped_hidden: chosen.skipped_hidden, bbox })
    }

    /// The app's scene input for the whole document seen from the root, with `hand` ticks: what `render` draws and the
    /// visibility rule it judges bodies by (`qymcad_scene::shown`: the body's tick, its Part and the Parts above it).
    pub(crate) fn with_scene_input<T>(
        &self,
        hand: &[HandShown],
        palette: &qymcad_scheme::Palette,
        f: impl FnOnce(&SceneInput<'_>) -> T,
    ) -> T {
        let read = self.native.read();
        let curves = DocCurves::new(read.derived());
        let context = ContextPath::root();
        let input = SceneInput {
            doc: read.state(),
            derived: read.derived(),
            context: &context,
            editing: Editing::Nothing,
            section: None,
            tool_looks: &[],
            show: ShowRules { sketches: Outlines::OnlyInHand, datums: Outlines::OnlyInHand, ..ShowRules::default() },
            hand,
            palette,
            curves: &curves,
            carried: &[],
        };
        f(&input)
    }
}
