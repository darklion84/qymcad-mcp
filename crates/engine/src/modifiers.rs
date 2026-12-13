//! Modifiers of an existing body: fillet, chamfer, shell, push face, draft, thicken, hole. Each call is atomic (see
//! `Session::atomic`): if the new feature does not build, the document is left unchanged and QymCAD's reason is
//! returned. Every numeric argument may be an expression; it is stored as a feature dimension so the GUI and
//! `param_set` keep the feature parametric.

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
    pub body: Option<crate::BodyId>,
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
    pub reference_face: Option<crate::TopoId>,
    /// Retained native side switch.
    pub flip: bool,
}

/// Arguments of `Session::hole`.
#[derive(Clone, Debug, PartialEq)]
pub struct Hole {
    /// Body to drill (default: the current body).
    pub body: Option<crate::BodyId>,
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
    pub body: Option<crate::BodyId>,
    /// Faces to tilt, stored as the app's picks of the persistent names they match now.
    pub faces: Sel,
    /// Exactly one planar face of the same body, not among `faces`: its outward normal is the pull direction and
    /// the plane through its centroid stays fixed.
    pub neutral: Sel,
    /// Degrees, `0 < angle <= 60` (the app's range; QymCAD 0.2 takes no negative angle); a formula is kept as feature
    /// dimension `angle`. The solid widens moving against the pull direction.
    pub angle: Num,
    /// The app's flip switch: reverses the pull direction (the other lean).
    pub flip: bool,
    /// Name of the new native feature.
    pub name: Option<String>,
}

impl Session {
    /// Round edges of a body. The selection (ids or a description) is resolved now and stored as a pick list of
    /// persistent edge names: QymCAD re-binds them across upstream edits (F-010) and warns `EdgesDropped` when
    /// some vanish. A stored edge *query* is not used: after the document is reopened in QymCAD.app it
    /// re-evaluates against an empty edge pool and rounds every edge (F-024).
    pub fn fillet(&mut self, body: Option<Id>, edges: &Sel, radius: &Num, name: Option<&str>) -> Result<(Id, Rebuild)> {
        self.fillet_body(body.map(crate::BodyId::from), edges, radius, name).map(|(id, report, _)| (id, report))
    }

    pub fn repick_fillet(&mut self, feature: Id, edges: &Sel) -> Result<(Id, Vec<crate::TopoId>, Rebuild)> {
        self.replace_fillet_edges(feature, edges).map(|(id, edges, report, _)| (id, edges, report))
    }
}
