//! Modifiers of an existing body: fillet, chamfer, shell, push face, draft, thicken, hole. Each call is atomic (see
//! `Session::atomic`): if the new feature does not build, the document is left unchanged and QymCAD's reason is
//! returned. Every numeric argument may be an expression; it is stored as a feature dimension so the GUI and
//! `param_set` keep the feature parametric.

use crate::error::Error;
use crate::error::Result;
use crate::session::Rebuild;
use crate::session::Session;
use crate::topology::Sel;
use crate::value::Num;
use crate::Id;
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;

/// Which side of the faces a shell's wall goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// The wall is taken out of the body; the outer surface stays.
    #[default]
    Inward,
    /// The wall is added outside; the original surface becomes the inner one.
    Outward,
    /// Half of the wall on each side.
    Centred,
}

/// The kind of a hole.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HoleKind {
    /// A flat-bottomed cylinder.
    #[default]
    Plain,
    /// Plus a wider cylinder (`dia2` × `depth2`) at the face.
    Counterbore,
    /// Plus a cone from `dia2` at the face down to `diameter` over `depth2`.
    Countersink,
}

/// Native chamfer options. `angle` is stored as native `d2` in degrees.
#[derive(Clone, Debug, PartialEq)]
pub struct Chamfer {
    /// Current source body, or the current body when omitted.
    pub body: Option<Id>,
    /// Edges resolved to persistent picks; seam edges are dropped.
    pub edges: Sel,
    /// First setback in millimetres, positive.
    pub dist: Num,
    /// Second setback in millimetres, exclusive with `angle`.
    pub d2: Option<Num>,
    /// Angle in degrees, strictly between zero and ninety, exclusive with `d2`.
    pub angle: Option<Num>,
    /// Exactly one source face adjacent to every selected non-seam edge.
    pub reference_face: Option<Sel>,
    /// Native automatic reference-side switch, overridden by an explicit reference face.
    pub flip: bool,
    /// Name of the new native feature.
    pub name: Option<String>,
}

/// The retained native mode and reference side of a chamfer.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ChamferInfo {
    /// `symmetric`, `two_dist` or `dist_angle`.
    pub mode: String,
    /// Persistent manually selected face, or native automatic selection.
    pub reference_face: Option<u32>,
    /// Retained native side switch.
    pub flip: bool,
}

/// Arguments of `Session::hole`.
#[derive(Clone, Debug, PartialEq)]
pub struct Hole {
    /// Body to drill (default: the current body).
    pub body: Option<Id>,
    /// The face to drill into; must resolve to exactly one planar face. The hole goes along −(outward normal).
    pub face: Sel,
    /// Centre, world mm. Projected onto the face plane along its normal, so only the in-plane position matters.
    /// Default: the face centroid. Not parametric (QymCAD stores the point as numbers). Excludes `offset`.
    pub at: Option<[f64; 3]>,
    /// Centre as a shift `[u, v]` from the face's area centroid as the face stands (other cut-outs in it move the
    /// centroid, F-087) along the face's axes, mm, numbers or formulas (QymCAD's
    /// `off_u`/`off_v`, which follow parameters). The axes: for a face facing ±Z, u = +X and v = normal × u (+Y
    /// on a top face, −Y on a bottom face); otherwise u = Z × normal (horizontal) and v = normal × u. Excludes `at`.
    pub offset: Option<[Num; 2]>,
    /// Diameter of the bore, mm (number or expression).
    pub diameter: Num,
    /// Depth from the face (counterbore/countersink included). `None` = 10000 mm; refused at creation when
    /// the body's bbox diagonal exceeds that bound. Later stock growth beyond this depth can make it blind.
    pub depth: Option<Num>,
    /// Plain, counterbore or countersink.
    pub kind: HoleKind,
    /// Counterbore/countersink only: diameter at the face, mm; must exceed `diameter`.
    pub dia2: Option<Num>,
    /// Counterbore/countersink only: depth of the recess (cylinder or cone), mm; less than the depth.
    pub depth2: Option<Num>,
    /// Name for the new feature, usable instead of its id later.
    pub name: Option<String>,
}

/// Arguments of `Session::draft` (native Draft, the app's Draft command).
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    /// Body to draft (default: the current body).
    pub body: Option<Id>,
    /// Faces to tilt. Ids are stored as native picks, descriptions as the creation query (kind leaves frozen).
    pub faces: Sel,
    /// Exactly one planar face of the same body, not among `faces`: its outward normal is the pull direction and
    /// the plane through its centroid stays fixed.
    pub neutral: Sel,
    /// Degrees, signed, `0 < |angle| <= 60` (the app's command range); a formula is kept as feature dimension
    /// `angle`. Positive widens the solid moving against the pull direction.
    pub angle: Num,
    /// The app's flip switch: reverses the pull direction (the same as negating the angle).
    pub flip: bool,
    /// Name of the new native feature.
    pub name: Option<String>,
}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// Bevel persistent picked edges using the native app adder and formula write path.
    pub fn chamfer_ex(&mut self, a: &Chamfer) -> Result<(Id, Rebuild)> {
        Err(Error::NotPorted("chamfer_ex"))
    }

    // PORT-STUB
    /// Inspect the native retained chamfer mode and reference side.
    pub fn chamfer_info(&self, id: Id) -> Result<ChamferInfo> {
        Err(Error::NotPorted("chamfer_info"))
    }

    // PORT-STUB
    /// Tilt faces about a neutral face (see `Draft`). The app's recipe: `add_draft` with the angle formula kept.
    pub fn draft(&mut self, a: &Draft) -> Result<(Id, Rebuild)> {
        Err(Error::NotPorted("draft"))
    }

    /// Round edges of a body. The selection (ids or a description) is resolved now and stored as a pick list of
    /// persistent edge names: QymCAD re-binds them across upstream edits (F-010) and warns `EdgesDropped` when
    /// some vanish. A stored edge *query* is not used: after the document is reopened in QymCAD.app it
    /// re-evaluates against an empty edge pool and rounds every edge (F-024).
    pub fn fillet(&mut self, body: Option<Id>, edges: &Sel, radius: &Num, name: Option<&str>) -> Result<(Id, Rebuild)> {
        self.fillet_body(body.map(crate::BodyId::from), edges, radius, name).map(|(id, report, _)| (id, report))
    }

    // PORT-STUB
    /// Drill a hole into a planar face (see `Hole`).
    pub fn hole(&mut self, a: &Hole) -> Result<(Id, Rebuild)> {
        Err(Error::NotPorted("hole"))
    }

    // PORT-STUB
    /// Move one planar face along its outward normal by `dist` (negative pushes it in).
    pub fn push_face(&mut self, body: Option<Id>, face: &Sel, dist: &Num, name: Option<&str>) -> Result<(Id, Rebuild)> {
        Err(Error::NotPorted("push_face"))
    }

    // PORT-STUB
    /// Remove selected faces and heal the source body. Face witnesses are captured from the current topology before mutation.
    pub fn remove_face(&mut self, body: Option<Id>, faces: &Sel, name: Option<&str>) -> Result<(Id, Vec<u32>, Rebuild)> {
        Err(Error::NotPorted("remove_face"))
    }

    // PORT-STUB
    pub fn repick_chamfer(&mut self, feature: Id, edges: &Sel, reference_face: Option<&Sel>) -> Result<(Id, Vec<u32>, Rebuild)> {
        Err(Error::NotPorted("repick_chamfer"))
    }

    // PORT-STUB
    /// Replace the drafted faces (and the neutral face when given) of an existing Draft node, preserving its id,
    /// angle formula and flip and rebuilding dependents. Returns the body, the face ids and the neutral face id.
    pub fn repick_draft(&mut self, feature: Id, faces: &Sel, neutral: Option<&Sel>) -> Result<(Id, Vec<u32>, u32, Rebuild)> {
        Err(Error::NotPorted("repick_draft"))
    }

    pub fn repick_fillet(&mut self, feature: Id, edges: &Sel) -> Result<(Id, Vec<crate::TopoId>, Rebuild)> {
        self.replace_fillet_edges(feature, edges).map(|(id, edges, report, _)| (id, edges, report))
    }

    // PORT-STUB
    /// Replace the face of an existing PushFace node, preserving its distance formula and rebuilding dependents.
    pub fn repick_push_face(&mut self, feature: Id, face: &Sel) -> Result<(Id, Vec<u32>, Rebuild)> {
        Err(Error::NotPorted("repick_push_face"))
    }

    // PORT-STUB
    /// Replace the complete face set of an existing RemoveFace node, preserving its id and rebuilding dependents.
    pub fn repick_remove_face(&mut self, feature: Id, faces: &Sel) -> Result<(Id, Vec<u32>, Rebuild)> {
        Err(Error::NotPorted("repick_remove_face"))
    }

    // PORT-STUB
    /// Replace the opening faces of an existing shell, preserving its dimensions and rebuilding dependents.
    pub fn repick_shell(&mut self, feature: Id, open_faces: &Sel) -> Result<(Id, Vec<u32>, Rebuild)> {
        Err(Error::NotPorted("repick_shell"))
    }

    // PORT-STUB
    /// Replace the face of an existing Thicken node, refreshing its centroid/normal witness (the app's edit
    /// keeps the old witness), preserving the thickness formula and rebuilding dependents.
    pub fn repick_thicken(&mut self, feature: Id, face: &Sel) -> Result<(Id, u32, Rebuild)> {
        Err(Error::NotPorted("repick_thicken"))
    }

    // PORT-STUB
    /// Hollow a body leaving walls of `thickness`, removing `open_faces` (at least one: QymCAD has no closed
    /// hollow shell, F-035).
    pub fn shell(&mut self, body: Option<Id>, open_faces: &Sel, thickness: &Num, side: Side, name: Option<&str>) -> Result<(Id, Rebuild)> {
        Err(Error::NotPorted("shell"))
    }

    // PORT-STUB
    /// Add a plate of `thickness` on one face, united with the part (native Thicken; the app's recipe). The face
    /// is frozen to its persistent id: native Thicken stores a bare id, not a query.
    pub fn thicken(&mut self, body: Option<Id>, face: &Sel, thickness: &Num, name: Option<&str>) -> Result<(Id, Rebuild)> {
        Err(Error::NotPorted("thicken"))
    }
}
