//! Feature tools: datum planes, extrude, revolve, sweep, loft; modifiers (fillet, chamfer, hole, shell, push face, draft,
//! thicken); arrays and
//! mirror. Every feature is atomic: if it does not build, nothing changes and QymCAD's reason is returned.

use super::common::{err, rebuild_json, BodyArg, ObjRef, PlaneArg};
use super::topology::{AxisArg, SelArg};
use super::{tool, Tool};
use qymcad_engine::{
    ArrayDir, Axis, Chamfer, Direction, Draft, Extrude, Hole, HoleKind, HoleSketch, Id, Loft, LoftSection, Move, Num, Op, Revolve,
    Rotation, Session, Side, Sweep, SweepPath, STITCH_TOLERANCE_DEFAULT,
};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlaneOffsetArgs {
    /// A base plane ("XY", "XZ", "YZ") or {"plane": <datum plane>}.
    pub base: PlaneArg,
    /// Offset distance, mm (number or expression), finite within ±100000: toward +Z from XY, +Y from XZ, +X from YZ, or along a datum base's current (tilted) normal. Applied before this plane's own tilt. Later evaluated edits retain this limit.
    pub dist: Num,
    /// Native Tilt X in degrees (number or expression), finite within ±360. Default 0; no angle normalization. Also checked on later evaluated edits.
    #[serde(default = "zero")]
    pub tilt_x: Num,
    /// Native Tilt Y in degrees (number or expression), finite within ±360. Default 0; applied after Tilt X around the original plane axes.
    #[serde(default = "zero")]
    pub tilt_y: Num,
    /// Native Turn about the tilted normal in degrees (number or expression), finite within ±360. Default 0. A child datum inherits its parent's normal, without inheriting Turn.
    #[serde(default = "zero")]
    pub turn: Num,
    /// Name for the new datum plane (timeline node), usable instead of its id later. Default: QymCAD's generic name. Names interpreted as numeric ids are refused.
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExtrudeArgs {
    /// Sketch id or name.
    pub sketch: ObjRef,
    /// Contour ids from sketch_info. Default: every top-level contour, including all text glyph outlines with counters kept as holes.
    #[serde(default)]
    pub profiles: Option<Vec<Id>>,
    /// Pick contours by points [[x, y], ...] in sketch coordinates instead of ids: each point takes the innermost
    /// closed contour around it, as a click in the app does. Evaluated once. Excludes `profiles`. Picking both an outer contour and its nested contour extrudes both filled regions; it does not make a hole.
    #[serde(default)]
    pub profiles_at: Option<Vec<[Num; 2]>>,
    /// Distance, mm (number or expression). Not needed with `through`.
    #[serde(default)]
    pub height: Option<Num>,
    /// Second-side length in mm (number or expression), finite and greater than 1e-9. Gives native Two sides: normal spans [-down, height], reverse [-height, down]. Excludes symmetric and through. Checked only here: QymCAD 0.2 keeps it signed on later parameter/dimension edits, as the app does (a negative value lifts the body off the sketch plane). Omit for one side.
    #[serde(default)]
    pub down: Option<Num>,
    /// add (default; creates the first body), cut, intersect, new_body.
    #[serde(default)]
    pub op: Op,
    /// normal (default), reverse, symmetric — relative to the sketch plane's normal (XY +Z, XZ −Y, YZ +X, face: outward).
    #[serde(default)]
    pub direction: Direction,
    /// Go through the whole body to the chosen side (cut/add/intersect only): `normal` or `reverse` reach the
    /// stock boundary on that side; `symmetric` goes through on both sides of the sketch plane.
    #[serde(default)]
    pub through: bool,
    /// Body to modify (id or name); must be a current body, not one consumed by a later feature. Default: the
    /// part's current body. Not allowed with op new_body.
    #[serde(default)]
    pub target: Option<BodyArg>,
    /// Name for the new feature, usable as its id; numeric names are refused.
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RevolveArgs {
    /// Sketch id or name.
    pub sketch: ObjRef,
    /// Contour ids from sketch_info. Default: every top-level contour, each minus the contours inside it.
    #[serde(default)]
    pub profiles: Option<Vec<Id>>,
    /// Pick contours by points [[x, y], ...] in sketch coordinates instead of ids: each point takes the innermost
    /// closed contour around it, as a click in the app does. Evaluated once. Excludes `profiles`. Picking both an outer contour and its nested contour extrudes both filled regions; it does not make a hole.
    #[serde(default)]
    pub profiles_at: Option<Vec<[Num; 2]>>,
    /// The axis to revolve about; must lie in the sketch plane and must not cross the profile: "sketch_x" /
    /// "sketch_y", {"line": <line id of this sketch>}, "X"/"Y"/"Z", {"origin", "dir"}, {"face", "body"?}
    /// (axis of a round face) or {"datum": <id>}.
    pub axis: AxisArg,
    /// Degrees, (0, 360] (number or expression). Default 360.
    #[serde(default)]
    pub angle: Option<Num>,
    /// normal (default): right-hand rule about the axis direction (about sketch_y on XY, +X turns towards −Z); \
    /// reverse; symmetric (half each way).
    #[serde(default)]
    pub direction: Direction,
    /// add (default; creates the first body), cut, intersect, new_body.
    #[serde(default)]
    pub op: Op,
    /// Body to modify (id or name); must be a current body, not one consumed by a later feature. Default: the
    /// part's current body. Not allowed with op new_body.
    #[serde(default)]
    pub target: Option<BodyArg>,
    /// Name for the new feature, usable as its id; numeric names are refused.
    #[serde(default)]
    pub name: Option<String>,
}

/// The path of a sweep: a contour of another sketch, or a chain of body edges.
#[derive(Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum PathArg {
    /// A contour of another sketch, open or closed.
    Sketch(SketchPathArg),
    /// Edges of a body joining end to end into one chain.
    Edges(EdgePathArg),
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SketchPathArg {
    /// Path sketch id or name (not the profile sketch).
    pub sketch: ObjRef,
    /// Path contour id from sketch_info; required when the sketch has more than one.
    #[serde(default)]
    pub profile: Option<Id>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EdgePathArg {
    /// Body id or name. Default: the part's current body.
    #[serde(default)]
    pub body: Option<ObjRef>,
    /// The edges: ids from topology or a description; stored by their persistent names.
    pub edges: SelArg,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SweepArgs {
    /// Profile sketch id or name.
    pub sketch: ObjRef,
    /// Closed profile contour ids. Default: every top-level closed contour.
    #[serde(default)]
    pub profiles: Option<Vec<Id>>,
    /// Pick profile contours by points [[x, y], ...] in sketch coordinates instead of ids. Excludes `profiles`.
    #[serde(default)]
    pub profiles_at: Option<Vec<[Num; 2]>>,
    /// {"sketch": <path sketch>, "profile"?: <contour id>} or {"body"?: <body>, "edges": <selection>}.
    pub path: PathArg,
    /// add (default; creates the first body), cut, intersect, new_body.
    #[serde(default)]
    pub op: Op,
    /// Body to modify (id or name). Default: the part's current body. Not allowed with op new_body.
    #[serde(default)]
    pub target: Option<ObjRef>,
    /// Name for the new feature, usable as its id; numeric names are refused.
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SectionArg {
    /// Section sketch id or name.
    pub sketch: ObjRef,
    /// Its closed contour id; required when the sketch has more than one. Excludes `profile_at`.
    #[serde(default)]
    pub profile: Option<Id>,
    /// Pick the contour by a point [x, y] inside it, in sketch coordinates. Excludes `profile`.
    #[serde(default)]
    pub profile_at: Option<[Num; 2]>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LoftArgs {
    /// At least two sections, in order; usually sketches on parallel datum planes.
    pub sections: Vec<SectionArg>,
    /// Straight faces between sections (default false: smooth, the app's default).
    #[serde(default)]
    pub ruled: bool,
    /// add (default; creates the first body), cut, intersect, new_body.
    #[serde(default)]
    pub op: Op,
    /// Body to modify (id or name). Default: the part's current body. Not allowed with op new_body.
    #[serde(default)]
    pub target: Option<ObjRef>,
    /// A sheet through the sections instead of a solid; only with op new_body.
    #[serde(default)]
    pub surface: bool,
    /// Name for the new feature, usable as its id; numeric names are refused.
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FilletArgs {
    /// Body id or name. Default: the part's current body. Not accepted with `feature`.
    #[serde(default)]
    pub body: Option<BodyArg>,
    /// The edges to round: ids from `topology` (current body only) or a description, e.g.
    /// {"edges_of": {"facing": "+z"}}. Resolved now and stored by persistent edge names. Seam edges are
    /// automatically dropped with a result note; a selection containing only seams is refused. With `feature`,
    /// resolved against that fillet's source body and replaces its whole edge set.
    #[schemars(transform = super::topology::with_sel_brief)]
    pub edges: SelArg,
    /// Radius, mm (number or expression). Required when `feature` is absent; with `feature`, use `dimension_set` for values.
    #[serde(default)]
    pub radius: Option<Num>,
    /// Existing Fillet feature id/name to re-pick. With this set, `edges` is required and all other value fields are refused.
    #[serde(default)]
    pub feature: Option<ObjRef>,
    /// Name for the new feature, usable as its id; numeric names are refused. Not accepted with `feature`.
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChamferArgs {
    /// Body id or name. Default: the part's current body. Not accepted with `feature`.
    #[serde(default)]
    pub body: Option<BodyArg>,
    /// The edges to bevel: ids from `topology` (current body only) or a description, as for fillet.
    /// Seam edges are automatically dropped with a result note; a selection containing only seams is refused.
    /// With `feature`, resolved against that chamfer's source body and replaces its whole edge set.
    #[schemars(transform = super::topology::with_sel_brief)]
    pub edges: SelArg,
    /// Setback, mm (number or expression). Required when `feature` is absent; with `feature`, use `dimension_set` for values.
    #[serde(default)]
    pub dist: Option<Num>,
    /// Second positive setback on the other face, mm: native Two distances. Excludes angle. Stored as native dimension key d2.
    #[serde(default)]
    pub d2: Option<Num>,
    /// Native Leg and angle, degrees (number or expression), strictly between 0 and 90 on creation and every evaluated edit. Excludes d2; stored as native dimension key d2, whose unit is degrees in this mode.
    #[serde(default)]
    pub angle: Option<Num>,
    /// Exactly one face adjacent to every selected non-seam edge; dist lies on that face. Stored as its persistent id. Allowed with d2 or angle; lost adjacency after an upstream edit refuses atomically.
    #[serde(default)]
    pub reference_face: Option<SelArg>,
    /// Swap the native automatic adjacent-face choice (default false). Allowed with d2 or angle. An explicit reference_face overrides the automatic choice.
    #[serde(default)]
    pub flip: bool,
    /// Existing Chamfer feature id/name to re-pick. With this set, value fields are refused; use `dimension_set`.
    #[serde(default)]
    pub feature: Option<ObjRef>,
    /// Name for the new feature, usable as its id; numeric names are refused. Not accepted with `feature`.
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HoleArgs {
    /// Body id or name. Default: the part's current body.
    #[serde(default)]
    pub body: Option<BodyArg>,
    /// The planar face to drill into; must match exactly one face, e.g. {"facing": "+z"} or a face id. The hole
    /// goes into the body, against the face's outward normal. Give exactly one of face or sketch.
    #[serde(default)]
    pub face: Option<SelArg>,
    /// Sketch id or name: drills every isolated point along the negative sketch normal. Excludes face, at and offset.
    /// Saved dependency metadata rebuilds global/named coordinate edits; unnamed in-app dimension edits leave holes stale.
    #[serde(default)]
    pub sketch: Option<ObjRef>,
    /// Isolated point ids of the sketch. Default every eligible point. Native drilling uses all points: an explicit
    /// list must contain every currently eligible id exactly once; subsets, duplicates and foreign ids are refused.
    #[serde(default)]
    pub points: Option<Vec<Id>>,
    /// Sketch placement only: reverse the drilling direction to the positive sketch normal. Default false;
    /// even an explicit false is refused with face placement.
    #[serde(default)]
    pub flip: Option<bool>,
    /// Hole centre in WORLD coordinates [x, y, z], mm; projected onto the face along its normal, so only the
    /// in-plane position matters. Default: the face centroid. Plain numbers, kept as a shift from the face centre:
    /// the hole moves with that centre when the face changes size (use sketch points for a fixed or parametric
    /// position). Face placement only.
    #[serde(default)]
    pub at: Option<[f64; 3]>,
    /// Hole centre as a shift [u, v] from the face's area centroid (as the face stands: other cut-outs in it move
    /// the centroid) along the face's axes, mm, numbers or expressions; it
    /// follows parameters (QymCAD's off_u/off_v). Axes: on a face facing ±Z, u = +X and v = +Y on a top face (−Y
    /// on a bottom face); otherwise u is horizontal (Z × normal) and v = normal × u. Excludes `at` and sketch placement.
    #[serde(default)]
    pub offset: Option<[Num; 2]>,
    /// Diameter, mm (number or expression).
    pub diameter: Num,
    /// Depth from the face or sketch marker plane, mm (number or expression). Give `depth` or `through`.
    #[serde(default)]
    pub depth: Option<Num>,
    /// Stored as a fixed 10000 mm depth (the app's own maximum; QymCAD holes have no through-all). Creation is
    /// refused if the body's bbox diagonal (face) or the full directed span from the marker plane (sketch) exceeds 10000 mm.
    /// Explicit depth edits switch to blind.
    #[serde(default)]
    pub through: bool,
    /// plain (default), counterbore (dia2 × depth2 at the face), countersink (cone from dia2 at the face down to
    /// the diameter over depth2).
    #[serde(default)]
    pub kind: HoleKind,
    /// Counterbore/countersink only: diameter at the face, mm (number or expression); must exceed `diameter`.
    #[serde(default)]
    pub dia2: Option<Num>,
    /// Counterbore/countersink only: depth of the recess, mm (number or expression); counterbore = depth of
    /// the wide cylinder, countersink = depth of the cone. Must be less than the hole depth.
    #[serde(default)]
    pub depth2: Option<Num>,
    /// Name for the new feature, usable as its id; numeric names are refused.
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShellArgs {
    /// Body id or name. Default: the part's current body; not accepted with `feature`.
    #[serde(default)]
    pub body: Option<BodyArg>,
    /// Faces to remove (the openings), at least one, e.g. {"facing": "+z"} for an open box. QymCAD has no closed
    /// hollow shell. With `feature`, replaces the complete opening-face selection on that shell.
    #[schemars(transform = super::topology::with_sel_brief)]
    pub open_faces: SelArg,
    /// Wall thickness, mm (number or expression); required without `feature`, otherwise use `dimension_set`.
    #[serde(default)]
    pub thickness: Option<Num>,
    /// inward (default: the outside stays), outward (the body becomes the cavity), centred.
    #[serde(default)]
    pub side: Option<Side>,
    /// Existing Shell feature id/name to re-pick. With this set, `body`, `thickness`, `side` and `name` are refused.
    #[serde(default)]
    pub feature: Option<ObjRef>,
    /// Name for the new feature, usable as its id; numeric names are refused; not accepted with `feature`.
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PushFaceArgs {
    /// Body id or name. Default: the part's current body; not accepted with `feature`.
    #[serde(default)]
    pub body: Option<ObjRef>,
    /// One planar face, e.g. {"facing": "+z"}. With `feature`, replaces that node's selected face.
    #[schemars(transform = super::topology::with_sel_brief)]
    pub face: SelArg,
    /// Distance along the outward normal, mm (number or expression); negative pulls the face in; required without `feature`.
    #[serde(default)]
    pub dist: Option<Num>,
    /// Existing PushFace feature id/name to re-pick. With this set, `body`, `dist` and `name` are refused.
    #[serde(default)]
    pub feature: Option<ObjRef>,
    /// Name for the new feature, usable as its id; numeric names are refused; not accepted with `feature`.
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DraftArgs {
    /// Body id or name. Default: the part's current body; not accepted with `feature`.
    #[serde(default)]
    pub body: Option<ObjRef>,
    /// Faces to tilt, at least one, e.g. {"union": [{"facing": "+x"}, {"facing": "-x"}]}. Stored as the app's picks:
    /// a description is frozen to the face ids it matched. With `feature`, replaces the complete drafted-face selection.
    #[schemars(transform = super::topology::with_sel_brief)]
    pub faces: SelArg,
    /// Exactly one planar face of the same body (removed from `faces` if listed there), e.g. {"facing": "-z"} for the base. Its outward
    /// normal is the pull direction; the plane through its centroid stays fixed. Required without `feature`;
    /// with `feature`, optional: replaces the neutral face.
    #[serde(default)]
    pub neutral: Option<SelArg>,
    /// Degrees (number or expression), 0 < angle <= 60 (the app's range; QymCAD 0.2 takes no negative angle), also on
    /// later evaluated edits. The solid widens moving against the pull direction: on a part standing on its bottom face
    /// (neutral {"facing": "-z"}) a taper toward the top needs flip. Required without `feature`.
    #[serde(default)]
    pub angle: Option<Num>,
    /// The app's flip switch: reverses the pull direction (the other lean). Default false.
    #[serde(default)]
    pub flip: Option<bool>,
    /// Existing Draft feature id/name to re-pick. With this set, `body`, `angle`, `flip` and `name` are refused.
    #[serde(default)]
    pub feature: Option<ObjRef>,
    /// Name for the new feature, usable as its id; numeric names are refused; not accepted with `feature`.
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ThickenArgs {
    /// Body id or name. Default: the part's current body; not accepted with `feature`.
    #[serde(default)]
    pub body: Option<ObjRef>,
    /// Exactly one face, planar or curved, e.g. {"facing": "+z"}. Frozen to its persistent id (native Thicken stores
    /// an id, not a query). With `feature`, replaces that node's face.
    #[schemars(transform = super::topology::with_sel_brief)]
    pub face: SelArg,
    /// Plate thickness, mm (number or expression), > 0, outward along the face normal; also checked on later
    /// evaluated edits. A sheet takes either sign (negative: against the normal). Required without `feature`.
    #[serde(default)]
    pub thickness: Option<Num>,
    /// Existing Thicken feature id/name to re-pick. With this set, `body`, `thickness` and `name` are refused.
    #[serde(default)]
    pub feature: Option<ObjRef>,
    /// Name for the new feature, usable as its id; numeric names are refused; not accepted with `feature`.
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RemoveFaceArgs {
    /// Body id or name. Default: the part's current body. Face ids must belong to this body.
    #[serde(default)]
    pub body: Option<ObjRef>,
    /// Faces to remove, as topology ids or one of the existing face descriptions such as {"facing": "+z"}.
    pub faces: SelArg,
    /// Existing RemoveFace feature id/name to re-pick instead of creating a node. The whole face set is replaced.
    #[serde(default)]
    pub feature: Option<ObjRef>,
    /// Name for a new RemoveFace feature. Ignored when re-picking.
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FaceCopyArgs {
    /// Body id or name (a sheet too). Default: the part's last solid, a sheet only if it is the document's only body; not accepted with `feature`.
    #[serde(default)]
    pub body: Option<ObjRef>,
    /// Faces to copy, at least one, as topology ids or a description such as {"facing": "+z"}. Frozen to the matched ids. With `feature`, replaces them.
    #[schemars(transform = super::topology::with_sel_brief)]
    pub faces: SelArg,
    /// Existing Copy faces feature id/name to re-pick. With this set, `body` and `name` are refused.
    #[serde(default)]
    pub feature: Option<ObjRef>,
    /// Name for the new feature, usable as its id; numeric names are refused. Not accepted with `feature`.
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OffsetSurfaceArgs {
    /// Body id or name (a sheet too). Default: the part's last solid, a sheet only if it is the document's only body; not accepted with `feature`.
    #[serde(default)]
    pub body: Option<ObjRef>,
    /// Faces to offset, at least one, as topology ids or a description such as {"facing": "+z"}. Frozen to the matched ids. With `feature`, replaces them.
    #[schemars(transform = super::topology::with_sel_brief)]
    pub faces: SelArg,
    /// Distance along the face normals, mm (number or expression), -10000..10000, 0 = copy in place; outward of a solid is positive. Required without `feature`; later edits via `dimension_set` key `dist`.
    #[serde(default)]
    pub distance: Option<Num>,
    /// Existing Offset surface feature id/name to re-pick. With this set, `body`, `distance` and `name` are refused.
    #[serde(default)]
    pub feature: Option<ObjRef>,
    /// Name for the new feature, usable as its id; numeric names are refused. Not accepted with `feature`.
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SurfaceReplaceArgs {
    /// Solid body id or name whose faces are dropped (a sheet is refused). Default: the part's current solid; not accepted with `feature`.
    #[serde(default)]
    pub body: Option<ObjRef>,
    /// Faces of the solid to drop, at least one, as topology ids or a description such as {"facing": "+z"}. Frozen to the matched ids. Required without `feature`; with it, replaces them.
    #[serde(default)]
    pub faces: Option<SelArg>,
    /// Sheet body id or name (face_copy, offset_surface, a loft surface) that closes the opening. Required without `feature`; with it, replaces the sheet.
    #[serde(default)]
    pub surface: Option<ObjRef>,
    /// Existing Replace face feature id/name to re-pick: give `faces` and/or `surface`. With this set, `body` and `name` are refused.
    #[serde(default)]
    pub feature: Option<ObjRef>,
    /// Name for the new feature, usable as its id; numeric names are refused. Not accepted with `feature`.
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StitchArgs {
    /// Sheet body ids or names, at least two, in order (the first gives the result its lineage). A solid is refused. Required; with `feature`, replaces the sheets.
    #[serde(default)]
    pub parts: Option<Vec<ObjRef>>,
    /// Edge coincidence tolerance, mm (number or expression), 1e-6..10, default 0.01; later edits via `dimension_set` key `tol`. Not accepted with `feature`.
    #[serde(default)]
    pub tolerance: Option<Num>,
    /// Existing Stitch feature id/name to re-pick. With this set, `tolerance` and `name` are refused.
    #[serde(default)]
    pub feature: Option<ObjRef>,
    /// Name for the new feature, usable as its id; numeric names are refused. Not accepted with `feature`.
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrimArgs {
    /// Sheet to trim (a solid is refused; never the default). Required without `feature`; with it, a new sheet needs its own `keep`.
    #[serde(default)]
    pub body: Option<ObjRef>,
    /// Body that cuts, solid or sheet, same Part, not the sheet itself. Required without `feature`.
    #[serde(default)]
    pub tool: Option<ObjRef>,
    /// [x, y, z] mm, in the Part's own frame (as topology), not the world: the piece nearest to it stays. Required without `feature`.
    #[serde(default)]
    pub keep: Option<[f64; 3]>,
    /// Existing Trim feature id/name to re-pick `body`, `tool` and/or `keep`. `name` is refused with it.
    #[serde(default)]
    pub feature: Option<ObjRef>,
    /// Name for the new feature, usable as its id; numeric names are refused.
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Deserialize, JsonSchema, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
pub enum PatchMode {
    Flat,
    Tangent,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PatchArgs {
    /// Body whose edges bound the patch (solid or sheet). Default: the part's current solid; not with `feature`.
    #[serde(default)]
    pub body: Option<ObjRef>,
    /// Boundary edges: one closed chain meeting end to end, or one ring. Frozen to ids. Required unless `feature` re-picks `mode` only.
    #[serde(default)]
    pub edges: Option<SelArg>,
    /// "flat" (default) or "tangent" (meets the neighbouring faces smoothly). With `feature`, omitted keeps it.
    #[serde(default)]
    pub mode: Option<PatchMode>,
    /// Existing Patch feature to re-pick `edges` and/or `mode`; `body` and `name` are refused with it.
    #[serde(default)]
    pub feature: Option<ObjRef>,
    /// Name for the new feature, usable as its id; numeric names are refused. Not with `feature`.
    #[serde(default)]
    pub name: Option<String>,
}

fn zero() -> Num {
    Num::Value(0.0)
}

/// One direction of a linear array.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ArrayDirArg {
    /// Step between copies, mm (numbers or expressions; default 0).
    #[serde(default = "zero")]
    pub dx: Num,
    /// Step along Y between copies, mm (number or expression; default 0).
    #[serde(default = "zero")]
    pub dy: Num,
    /// Step along Z between copies, mm (number or expression; default 0).
    #[serde(default = "zero")]
    pub dz: Num,
    /// Number of copies including the original (number or expression). At most 1000 copies per array in total
    /// (all directions multiplied), also when a parameter edit changes it.
    pub count: Num,
}

impl From<ArrayDirArg> for ArrayDir {
    fn from(a: ArrayDirArg) -> Self {
        ArrayDir { dx: a.dx, dy: a.dy, dz: a.dz, count: a.count }
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LinearArrayArgs {
    /// Body id or name. Default: the part's current body.
    #[serde(default)]
    pub body: Option<BodyArg>,
    /// Step between copies, mm (numbers or expressions; default 0).
    #[serde(default = "zero")]
    pub dx: Num,
    /// Step along Y between copies, mm (number or expression; default 0).
    #[serde(default = "zero")]
    pub dy: Num,
    /// Step along Z between copies, mm (number or expression; default 0).
    #[serde(default = "zero")]
    pub dz: Num,
    /// Number of copies including the original (number or expression). At most 1000 copies per array in total
    /// (all directions multiplied), also when a parameter edit changes it.
    pub count: Num,
    /// A second direction, for a grid.
    #[serde(default)]
    pub second: Option<ArrayDirArg>,
    /// Name for the new feature, usable as its id; numeric names are refused.
    #[serde(default)]
    pub name: Option<String>,
}

fn full_turn() -> Num {
    Num::Value(360.0)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CircularArrayArgs {
    /// Body id or name. Default: the part's current body.
    #[serde(default)]
    pub body: Option<BodyArg>,
    /// Number of copies including the original (number or expression). At most 1000 copies per array in total
    /// (all directions multiplied), also when a parameter edit changes it.
    pub count: Num,
    /// Degrees, (0, 360] (default 360). 360 is a full turn: copies 360/count apart. A smaller angle is the span:
    /// copies angle/(count−1) apart, the last one at the angle (QymCAD's rule).
    #[serde(default = "full_turn")]
    pub angle: Num,
    /// Default: world Z through the origin.
    #[serde(default)]
    pub axis: Option<AxisArg>,
    /// Name for the new feature, usable as its id; numeric names are refused.
    #[serde(default)]
    pub name: Option<String>,
}

fn yes() -> bool {
    true
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MirrorArgs {
    /// Body id or name. Default: the part's current body.
    #[serde(default)]
    pub body: Option<BodyArg>,
    /// "XY", "XZ", "YZ", {"plane": <datum plane>} or {"body": <body>, "face": <planar face id>} of the mirrored body.
    pub plane: PlaneArg,
    /// Keep the original as well (default true): one body with both halves. false: only the image.
    #[serde(default = "yes")]
    pub keep: bool,
    /// Name for the new feature, usable as its id; numeric names are refused.
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum MoveAxis {
    X,
    Y,
    Z,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RotationArgs {
    /// Right-handed rotation axis in the source part's local frame: x, y or z.
    pub axis: MoveAxis,
    /// Finite literal angle in degrees. Formula strings are refused; native Move stores no angle driver.
    pub angle: f64,
    /// Finite literal point in the part's local frame. Default: current display mesh bbox centre, sampled once.
    #[serde(default)]
    pub pivot: Option<[f64; 3]>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MoveArgs {
    /// Body id or name. Default: the part's current body.
    #[serde(default)]
    pub body: Option<BodyArg>,
    /// Incremental translation along part X, mm (number or expression); omitted axes default to zero. Excludes rotation.
    #[serde(default)]
    pub dx: Option<Num>,
    /// Incremental translation along part Y, mm (number or expression); omitted axes default to zero. Excludes rotation.
    #[serde(default)]
    pub dy: Option<Num>,
    /// Incremental translation along part Z, mm (number or expression); omitted axes default to zero. Excludes rotation.
    #[serde(default)]
    pub dz: Option<Num>,
    /// One literal rotation; mutually exclusive with dx/dy/dz. Refused when accumulating onto a Move with translation formulas.
    #[serde(default)]
    pub rotation: Option<RotationArgs>,
    /// Name for the native Move node; renames a reused node when supplied. Numeric-id names are refused.
    #[serde(default)]
    pub name: Option<String>,
}

fn opt_body(s: &Session, b: &Option<ObjRef>) -> Result<Option<Id>, String> {
    b.as_ref().map(|b| b.resolve(s)).transpose()
}

/// A body by id or by name; a piece's name keeps its output slot.
fn opt_piece(s: &Session, b: &Option<ObjRef>) -> Result<Option<qymcad_engine::BodyId>, String> {
    b.as_ref().map(|b| b.resolve_body(s)).transpose()
}

fn body_arg(s: &Session, b: &Option<BodyArg>) -> Result<Option<qymcad_engine::BodyId>, String> {
    b.as_ref().map(|b| b.resolve(s)).transpose()
}

/// Contour ids given directly, or picked by points (`profiles_at`); not both.
fn picked_profiles(s: &Session, sketch: Id, ids: Option<Vec<Id>>, at: Option<Vec<[Num; 2]>>) -> Result<Option<Vec<Id>>, String> {
    match (ids, at) {
        (Some(_), Some(_)) => Err("give `profiles` or `profiles_at`, not both".into()),
        (None, Some(points)) => s.contours_at(sketch, &points).map(Some).map_err(err),
        (ids, None) => Ok(ids),
    }
}

fn feature_json(r: Result<(Id, qymcad_engine::Rebuild), qymcad_engine::Error>) -> Result<serde_json::Value, String> {
    let (id, r) = r.map_err(err)?;
    Ok(json!({ "body": id, "rebuild": rebuild_json(&r) }))
}

/// Appended to every feature description.
macro_rules! stale {
    () => {
        " Returns the new body id (now the part's current body); earlier face/edge ids are stale: call topology again."
    };
}

pub fn tools() -> Vec<Tool> {
    vec![
        tool(
            "move",
            "Translate or rotate a body using native Move. Give at least one of dx/dy/dz (parametric incremental mm; omitted axes are zero; total affine translation including rotation pivot correction), or rotation with literal degrees, axis and optional literal pivot, exclusively. Axes and pivot use the source part's local frame. Default pivot is the current display mesh bbox centre, sampled once. Repeated simple moves reuse the native node id and report reused; formulas retain full-precision translation accumulation. A formula reading a reference measurement updates in the engine; the app may need a second regeneration. Rotation onto a Move with translation formulas is refused; the first rotation and rotation of plain numeric Moves are supported. Returns body, source_body, reused, evaluated affine transform (row-major 3x4), and rebuild. Angle and pivot have no drivers. Persistent face/edge names pass through; Move creates no of_feature roles. Re-read topology on the returned body before selecting.",
            |st, a: MoveArgs| {
                let translation = match (a.dx, a.dy, a.dz) {
                    (None, None, None) => None,
                    (dx, dy, dz) => Some([dx.unwrap_or_else(zero), dy.unwrap_or_else(zero), dz.unwrap_or_else(zero)]),
                };
                let rotation = a.rotation.map(|r| Rotation {
                    angle: r.angle,
                    axis: match r.axis { MoveAxis::X => Axis::X, MoveAxis::Y => Axis::Y, MoveAxis::Z => Axis::Z },
                    pivot: r.pivot,
                });
                let s = st.doc()?;
                let request = Move { body: body_arg(s, &a.body)?, translation, rotation, name: a.name };
                let (result, rebuild) = s.move_body(&request).map_err(err)?;
                Ok(json!({ "body": result.body, "source_body": result.source_body, "reused": result.reused, "transform": result.transform, "rebuild": rebuild_json(&rebuild) }))
            },
        ),
        tool(
            "plane_offset",
            "Create a datum plane offset from a base or datum plane, with optional native Tilt X, Tilt Y and Turn angles (degrees, default 0). Distance must be within ±100000 mm and angles within ±360° when created and when set by dimension_set; values outside are refused (QymCAD 0.2 takes other values from parameter edits, as the app does). Formulas and named dimensions remain editable. A formula reading a reference measurement updates in the engine; the app may need a second regeneration. Order as in the app: offset first, then tilt about the offset origin. A base plane offsets toward +Z (XY), +Y (XZ, whose sketch normal is -Y) or +X (YZ); a datum base offsets along its current normal; this plane's own tilt never rotates its offset. Tilt X then Tilt Y use the reference plane's axes before its own Turn: a datum parent's Turn rotates only that parent's sketch axes and is not inherited; Turn is about the final normal. To offset along a tilted normal, make a tilted datum with dist 0 and offset a child from it. A sketch's world_frame.origin is the projection of world zero onto the plane, not the tilt pivot. Returns plane/rebuild; sketch on it with {\"plane\": id}.",
            |st, a: PlaneOffsetArgs| {
                let s = st.doc()?;
                let base = a.base.resolve(s)?;
                let (id, r) = s.plane_offset_tilt(&base, &a.dist, &a.tilt_x, &a.tilt_y, &a.turn, a.name.as_deref()).map_err(err)?;
                let mut out = json!({ "plane": id, "rebuild": rebuild_json(&r) });
                if matches!(base, qymcad_engine::PlaneRef::Face { .. }) { out["selection_storage"] = json!("picks"); }
                Ok(out)
            },
        ),
        tool(
            "extrude",
            concat!("Extrude sketch contours: add material (the first add creates the part's body), cut, intersect, or a new body. Atomic. Also returns the result bodies (volume, bbox). One-sided cuts extend the entry end 0.001 mm behind the sketch plane to break coplanarity. On an internal datum plane this removes an extra 0.001 mm of material; a cut entering from a stock face keeps its nominal pocket depth. For an exact pocket floor, sketch on the top face or a plane at the top and cut in reverse; the 0.001 mm entry clearance then lies outside the material. Optional down gives native Two sides with independent lengths: normal spans [-down, height], reverse [-height, down]. Both lengths stay parametric; down must be finite and greater than 1e-9 when created and cannot be combined with symmetric or through. QymCAD 0.2 keeps both lengths signed on later edits, as the app does: a negative height goes to the other side, a negative down lifts the body off the sketch plane. Recreate the feature to return to one side. Two-sided cuts use their exact ends without one-sided entry clearance. A formula reading a reference measurement updates in the engine; the app may need a second regeneration. Cuts ending at the far stock boundary also receive clearance to become through cuts; through=true goes to the end of the stock on the chosen side; with direction symmetric it spans both sides of the sketch plane.", stale!()),
            |st, a: ExtrudeArgs| {
                let s = st.doc()?;
                let sketch = a.sketch.resolve(s)?;
                let target = match &a.target {
                    Some(t) => Some(t.resolve(s)?),
                    None => None,
                };
                let height = match (a.height, a.through) {
                    (Some(h), _) => h,
                    (None, true) => Num::Value(1.0),
                    (None, false) => return Err("`height` is required unless `through` is set".into()),
                };
                let profiles = picked_profiles(s, sketch, a.profiles, a.profiles_at)?;
                let x = Extrude {
                    down: a.down,
                    sketch,
                    profiles,
                    profiles_at: None,
                    height,
                    op: a.op,
                    direction: a.direction,
                    through: a.through,
                    target: None,
                    name: a.name,
                };
                let (id, r) = s.extrude_body(&x, target).map_err(err)?;
                Ok(json!({ "body": id, "rebuild": rebuild_json(&r) }))
            },
        ),
        tool(
            "revolve",
            concat!("Revolve sketch contours about an axis in the sketch plane: add material (the first add creates the part's body), cut, intersect, or a new body. Atomic. A later chamfer of a cone mouth can fail on surface parameterization, including overlapping cones; orientation alone does not predict failure. If the distance fits, for a full turn draw the axis line toward the sketch's +y with the profile at larger x than the line, or reverse the construction-axis line endpoints. For a partial turn, reversing endpoints changes the sweep.", stale!()),
            |st, a: RevolveArgs| {
                let s = st.doc()?;
                let sketch = a.sketch.resolve(s)?;
                let x = Revolve {
                    sketch,
                    profiles: picked_profiles(s, sketch, a.profiles, a.profiles_at)?,
                    axis: a.axis.resolve(s)?,
                    angle: a.angle.unwrap_or(Num::Value(360.0)),
                    direction: a.direction,
                    op: a.op,
                    target: a.target.as_ref().map(|body| body.resolve(s)).transpose()?,
                    name: a.name,
                };
                let (id, rebuild, storage) = s.revolve_with_selection(&x).map_err(err)?;
                let mut out = json!({"body":id,"rebuild":rebuild_json(&rebuild)});
                if let Some(storage) = storage { out["selection_storage"] = json!(storage); }
                Ok(out)
            },
        ),
        tool(
            "sweep",
            concat!(
                "Sweep closed profile contours of a sketch along a path: a contour of another sketch, or a chain of \
                 body edges (kept by their persistent names, so the path follows the body). The profile stays where it \
                 is drawn when the path starts on its plane; otherwise it is carried to the path's start. add (the \
                 first add creates the part's body), cut, intersect or new_body. A sweep has no size of its own: the \
                 profile and path sketches carry the formulas. Atomic.",
                stale!()
            ),
            |st, a: SweepArgs| {
                let s = st.doc()?;
                let sketch = a.sketch.resolve(s)?;
                let path = match a.path {
                    PathArg::Sketch(p) => SweepPath::Sketch { sketch: p.sketch.resolve(s)?, profile: p.profile },
                    PathArg::Edges(p) => SweepPath::Edges { body: opt_body(s, &p.body)?, edges: p.edges.resolve(s)? },
                };
                let x = Sweep {
                    sketch,
                    profiles: picked_profiles(s, sketch, a.profiles, a.profiles_at)?,
                    path,
                    op: a.op,
                    target: opt_body(s, &a.target)?,
                    name: a.name,
                };
                feature_json(s.sweep(&x))
            },
        ),
        tool(
            "loft",
            concat!(
                "Loft a solid (or, with surface and op new_body, a sheet) through closed section contours in order, \
                 usually sketches on parallel datum planes from plane_offset. ruled gives straight faces; the default \
                 is smooth. add (the first add creates the part's body), cut, intersect or new_body. A loft has no size \
                 of its own: the sections and the planes they stand on carry the formulas. Atomic.",
                stale!()
            ),
            |st, a: LoftArgs| {
                let s = st.doc()?;
                let mut sections = Vec::new();
                for section in a.sections {
                    let sketch = section.sketch.resolve(s)?;
                    let profile = match (section.profile, section.profile_at) {
                        (Some(_), Some(_)) => return Err("give `profile` or `profile_at`, not both".into()),
                        (None, Some(at)) => Some(s.contours_at(sketch, &[at]).map_err(err)?[0]),
                        (profile, None) => profile,
                    };
                    sections.push(LoftSection { sketch, profile });
                }
                let x = Loft { sections, ruled: a.ruled, op: a.op, target: opt_body(s, &a.target)?, surface: a.surface, name: a.name };
                feature_json(s.loft(&x))
            },
        ),
        tool(
            "fillet",
            concat!("Round edges of a body. `edges` is a selection: ids from topology, or a description such as {\"edges_of\": {\"facing\": \"+z\"}} (top outline), {\"along\": \"z\"} (vertical edges), or {\"concave\": true} (inward corners, including boss/plate circles). For a named boss/plate junction use {\"between\": [{\"of_feature\": \"X\", \"role\": \"wall\"}, {\"of_feature\": \"Y\", \"role\": \"cap_end\"}]}. Concave/convex exclude seams and smooth junctions (faces meeting within about 1.5 degrees, judged at the edge middle); edges whose corner direction QymCAD cannot judge (every edge of a mesh body) are omitted. The 0.1.1 thresholds (cone rims tested from 3 degrees, 0.9 degrees omitted, 20–30 degrees for fallback facet normals) no longer apply. Give `feature` to replace the whole edge set of an existing fillet; with `feature`, only `edges` is accepted and use `dimension_set` for values. A description is stored as a native query that follows the model; ids and selections containing kind, along or edge extreme/largest are stored as persistent edge names (picks); the result reports selection_storage. A radius too big for the geometry is an error and nothing changes. Seam edges are dropped automatically and counted in rebuild.notes; a selection containing only seams is refused. During blending, the kernel extends a blend along edges tangent-continuous with a selected edge; preview with select shows only the selected edges, including seams.", stale!()),
            |st, a: FilletArgs| {
                let s = st.doc()?;
                let edges = a.edges.resolve(s)?;
                if let Some(feature) = a.feature {
                    if a.body.is_some() || a.radius.is_some() || a.name.is_some() {
                        return Err("with `feature`, `body`, `radius` and `name` are not accepted; change values with `dimension_set`".into());
                    }
                    let feature = feature.resolve(s)?;
                    let (body, selected, rebuild, storage) = s.replace_fillet_edges(feature, &edges).map_err(err)?;
                    Ok(json!({ "feature": feature, "body": body, "name": s.node_name(feature), "selected_edges": selected, "selection_storage": storage, "rebuild": rebuild_json(&rebuild) }))
                } else {
                    let radius = a.radius.ok_or("`radius` is required unless `feature` is given")?;
                    let body = a.body.as_ref().map(|body| body.resolve(s)).transpose()?;
                    let (id, rebuild, storage) = s.fillet_body(body, &edges, &radius, a.name.as_deref()).map_err(err)?;
                    Ok(json!({ "body": id, "selection_storage": storage, "rebuild": rebuild_json(&rebuild) }))
                }
            },
        ),
        tool(
            "chamfer",
            concat!("Bevel edges of a body: `dist` alone is symmetric; `d2` gives Two distances; `angle` gives Leg and angle, strictly between 0 and 90 degrees. d2 and angle exclude each other. Give `feature` to replace the whole edge set of an existing chamfer; with `feature`, only `edges` and optional `reference_face` are accepted and use `dimension_set` for values. The native d2 dimension is mm in Two distances and degrees in Leg and angle. A formula reading a reference measurement updates in the engine; the app may need a second regeneration. Optional reference_face selects exactly one persistent face adjacent to every picked non-seam edge; losing that adjacency after an edit refuses atomically. Without it, native automatic choice/flip applies. reference_face and true flip require an asymmetric mode. Returns body/rebuild plus chamfer {mode,reference_face,flip}. Seam edges are dropped automatically and counted in rebuild.notes; a selection containing only seams is refused. Refused on a sheet, as in the app. During blending, the kernel extends a blend along edges tangent-continuous with a selected edge; preview with select shows only the selected edges, including seams.", stale!()),
            |st, a: ChamferArgs| {
                let s = st.doc()?;
                let edges = a.edges.resolve(s)?;
                let reference_face = a.reference_face.as_ref().map(|face| face.resolve(s)).transpose()?;
                if let Some(feature) = a.feature {
                    if a.body.is_some() || a.dist.is_some() || a.d2.is_some() || a.angle.is_some() || a.flip || a.name.is_some() {
                        return Err("with `feature`, `body`, `dist`, `d2`, `angle`, `flip` and `name` are not accepted; change values with `dimension_set`".into());
                    }
                    let feature = feature.resolve(s)?;
                    let (body, selected, rebuild, storage) = s.repick_chamfer(feature, &edges, reference_face.as_ref()).map_err(err)?;
                    let chamfer = s.chamfer_info(feature).map_err(err)?;
                    Ok(json!({ "feature": feature, "body": body, "name": s.node_name(feature), "selected_edges": selected, "selection_storage": storage, "rebuild": rebuild_json(&rebuild), "chamfer": chamfer }))
                } else {
                    let dist = a.dist.ok_or("`dist` is required unless `feature` is given")?;
                    let (id, r, storage) = s.chamfer_with_selection(&Chamfer {
                        body: a.body.as_ref().map(|body| body.resolve(s)).transpose()?, edges, dist, d2: a.d2, angle: a.angle,
                        reference_face, flip: a.flip, name: a.name,
                    }).map_err(err)?;
                    let chamfer = s.chamfer_info(id).map_err(err)?;
                    Ok(json!({ "body": id, "selection_storage": storage, "rebuild": rebuild_json(&r), "chamfer": chamfer }))
                }
            },
        ),
        tool(
            "hole",
            concat!("Drill holes by planar `face` or `sketch` (exactly one): plain, counterbore or countersink; blind (`depth`) or `through`. `at`/`offset` are face-only; `points`/`flip` are sketch-only. The face may be described ({\"facing\": \"+z\"}, {\"of_feature\": \"plate\", \"role\": \"cap_end\"}): it is stored as the app's pick, frozen to the persistent face id it matched. `at` is a world point. A sketch hole uses every isolated point along the negative sketch normal (`flip` reverses); optional `points` must list ALL eligible ids exactly once, and every point must retain a nonzero bore face or the call refuses atomically, naming it. Sketch placement supports world/fixed datum frames and stock-lineage face hosts; parameterized/named datum, projected marker or independent face support is refused. The whole named-expression source graph must be free of reference (non-driving) measurements; the refusal names the measurement. Global parameters, driving dimensions and named driving Point coordinates stay allowed. Persisted sketch dependency metadata covers global and named edits; unnamed in-app sketch dimension edits leave holes stale: reopen and save through the engine to refresh. `through` stores a fixed 10000 mm depth; a span over 10000 mm is refused, and an explicit depth edit switches to blind. Later stock growth in the app can make a through hole blind. Sketch holes refuse off_u/off_v dimension edits. Refused on a sheet.", stale!()),
            |st, a: HoleArgs| {
                let s = st.doc()?;
                let depth = match (a.depth, a.through) {
                    (Some(_), true) => return Err("give `depth` or `through`, not both".into()),
                    (None, false) => return Err("give `depth` or `through: true`".into()),
                    (d, _) => d,
                };
                match (a.face, a.sketch) {
                    (Some(face), None) => {
                        if a.points.is_some() || a.flip.is_some() {
                            return Err("`points` and `flip` require sketch placement".into());
                        }
                        let h = Hole {
                            body: a.body.as_ref().map(|body| body.resolve(s)).transpose()?, face: face.resolve(s)?, at: a.at, offset: a.offset,
                            diameter: a.diameter, depth, kind: a.kind, dia2: a.dia2, depth2: a.depth2, name: a.name,
                        };
                        let (id, rebuild, storage) = s.hole_with_selection(&h).map_err(err)?;
                        Ok(json!({"body":id,"selection_storage":storage,"rebuild":rebuild_json(&rebuild)}))
                    }
                    (None, Some(sketch)) => {
                        if a.at.is_some() || a.offset.is_some() {
                            return Err("`at` and `offset` require face placement".into());
                        }
                        let h = HoleSketch {
                            body: a.body.as_ref().map(|body| body.resolve(s)).transpose()?, sketch: sketch.resolve(s)?, points: a.points, flip: a.flip.unwrap_or(false),
                            diameter: a.diameter, depth, kind: a.kind, dia2: a.dia2, depth2: a.depth2, name: a.name,
                        };
                        feature_json(s.hole_by_sketch(&h))
                    }
                    _ => Err("give exactly one of `face` or `sketch`".into()),
                }
            },
        ),
        tool(
            "shell",
            concat!(
                "Hollow a solid with walls of `thickness`, removing `open_faces` (a sheet is refused: QymCAD returns a cut-back sheet, not a wall; use thicken) (at least one; e.g. {\"facing\": \"+z\"} for an open box). Any selection is stored as the app's picks: a description is frozen to the persistent face ids it matched and does not rediscover later faces. Give `feature` to replace the complete face selection of an existing shell; its thickness/side formulas are unchanged and values remain editable with `dimension_set`.",
                stale!()
            ),
            |st, a: ShellArgs| {
                let s = st.doc()?;
                let faces = a.open_faces.resolve(s)?;
                if let Some(feature) = a.feature {
                    if a.body.is_some() || a.thickness.is_some() || a.side.is_some() || a.name.is_some() {
                        return Err("with `feature`, `body`, `thickness`, `side` and `name` are not accepted; change values with `dimension_set`".into());
                    }
                    let feature = feature.resolve(s)?;
                    let (body, selected_faces, rebuild, storage) = s.repick_shell(feature, &faces).map_err(err)?;
                    Ok(json!({ "feature": feature, "body": body, "name": s.node_name(feature), "selected_faces": selected_faces, "selection_storage": storage, "rebuild": rebuild_json(&rebuild) }))
                } else {
                    let body = a.body.as_ref().map(|body| body.resolve(s)).transpose()?;
                    let thickness = a.thickness.ok_or("`thickness` is required unless `feature` is given")?;
                    let (id, rebuild, storage) = s.shell_with_selection(body, &faces, &thickness, a.side.unwrap_or_default(), a.name.as_deref()).map_err(err)?;
                    Ok(json!({"body":id,"selection_storage":storage,"rebuild":rebuild_json(&rebuild)}))
                }
            },
        ),
        tool(
            "push_face",
            concat!("Move one planar face along its outward normal by `dist` (negative = into the body), e.g. {\"facing\": \"+z\"} for the top. Stored as the app's pick: a description is frozen to the persistent face id it matched and does not rediscover later faces. Give `feature` to replace the selected face of an existing push_face; its distance formula stays unchanged and remains editable with `dimension_set`.", stale!()),
            |st, a: PushFaceArgs| {
                let s = st.doc()?;
                let face = a.face.resolve(s)?;
                if let Some(feature) = a.feature {
                    if a.body.is_some() || a.dist.is_some() || a.name.is_some() {
                        return Err("with `feature`, `body`, `dist` and `name` are not accepted; change values with `dimension_set`".into());
                    }
                    let feature = feature.resolve(s)?;
                    let (body, selected_faces, rebuild) = s.repick_push_face(feature, &face).map_err(err)?;
                    Ok(json!({ "feature": feature, "body": body, "name": s.node_name(feature), "selected_faces": selected_faces, "rebuild": rebuild_json(&rebuild) }))
                } else {
                    let body = a.body.as_ref().map(|b| b.resolve_body(s)).transpose()?;
                    let dist = a.dist.ok_or("`dist` is required unless `feature` is given")?;
                    feature_json(s.push_face(body, &face, &dist, a.name.as_deref()))
                }
            },
        ),
        tool(
            "draft",
            concat!("Tilt faces by `angle` about a planar neutral face using native Draft, as the app's Draft command: e.g. faces {\"union\": [{\"facing\": \"+x\"}, {\"facing\": \"-x\"}, {\"facing\": \"+y\"}, {\"facing\": \"-y\"}]}, neutral {\"facing\": \"-z\"}, angle 3, flip true tapers a block toward its top. The pull direction is the neutral face's outward normal (reversed by `flip`); the solid widens moving against it. The app's range 0 < angle <= 60 holds on creation and on every later edit. A neutral listed among the faces is removed from them, as the app does (said in `rebuild.notes`; the remaining faces are then stored as picks). Refused: a curved neutral, faces that hold only the neutral, a drafted face parallel to the neutral, and a result that lost faces. Draft before filleting adjacent edges: tangent fillets along vertical edges are drafted with the walls, walls under horizontal fillets fail. Give `feature` to replace the faces (and the neutral if given) of an existing draft; the angle formula and flip stay, values via `dimension_set` key `angle`. Refused on a sheet.", stale!()),
            |st, a: DraftArgs| {
                let s = st.doc()?;
                let faces = a.faces.resolve(s)?;
                let neutral = a.neutral.map(|n| n.resolve(s)).transpose()?;
                if let Some(feature) = a.feature {
                    if a.body.is_some() || a.angle.is_some() || a.flip.is_some() || a.name.is_some() {
                        return Err("with `feature`, `body`, `angle`, `flip` and `name` are not accepted; change the angle with `dimension_set`".into());
                    }
                    let feature = feature.resolve(s)?;
                    let (body, selected_faces, neutral_face, rebuild) = s.repick_draft(feature, &faces, neutral.as_ref()).map_err(err)?;
                    Ok(json!({ "feature": feature, "body": body, "name": s.node_name(feature), "selected_faces": selected_faces, "neutral_face": neutral_face, "rebuild": rebuild_json(&rebuild) }))
                } else {
                    let body = a.body.as_ref().map(|b| b.resolve_body(s)).transpose()?;
                    let neutral = neutral.ok_or("`neutral` is required unless `feature` is given")?;
                    let angle = a.angle.ok_or("`angle` is required unless `feature` is given")?;
                    feature_json(s.draft(&Draft { body, faces, neutral, angle, flip: a.flip.unwrap_or(false), name: a.name }))
                }
            },
        ),
        tool(
            "thicken",
            concat!("Grow a plate of `thickness` on one face (planar or curved) outward along its normal using native Thicken, as the app's Thicken command; the plate is united with the part (one body). A planar face is extruded along its normal, a curved one offset (cylinder side +2 = radius +2). The face is frozen to its persistent id at creation. thickness must be > 0 on creation and on every later edit. A SHEET (sheet:true) is thickened whole into a solid welded onto its part's solid (alone if none); the sheet stays; either sign (+ along the face normal, - against; a loft sheet's normals follow its section order, see `normal` in topology; one face offsets the whole sheet; 0 and |t| > 1000 refused). A plate into a cavity is not clipped. Give `feature` to replace the face; its thickness formula stays (edit via `dimension_set` key `thickness`).", stale!()),
            |st, a: ThickenArgs| {
                let s = st.doc()?;
                let face = a.face.resolve(s)?;
                if let Some(feature) = a.feature {
                    if a.body.is_some() || a.thickness.is_some() || a.name.is_some() {
                        return Err("with `feature`, `body`, `thickness` and `name` are not accepted; change values with `dimension_set`".into());
                    }
                    let feature = feature.resolve(s)?;
                    let (body, selected, rebuild) = s.repick_thicken(feature, &face).map_err(err)?;
                    Ok(json!({ "feature": feature, "body": body, "name": s.node_name(feature), "selected_faces": [selected], "rebuild": rebuild_json(&rebuild) }))
                } else {
                    let body = a.body.as_ref().map(|b| b.resolve_body(s)).transpose()?;
                    let thickness = a.thickness.ok_or("`thickness` is required unless `feature` is given")?;
                    feature_json(s.thicken(body, &face, &thickness, a.name.as_deref()))
                }
            },
        ),
        tool(
            "remove_face",
            concat!("Remove a non-empty set of faces and heal the body using native RemoveFace. Select EVERY face of the detail (a blind hole: its wall and bottom; a boss: its sides and top; a hole wall can be split into two cylinder faces): a partial set is not refused and can rebuild a different shape (removing only a blind bottom makes a through hole), so check the returned volume and face count. A lost or ambiguous face is an error. Give `feature` to re-pick an existing RemoveFace node: the complete set is replaced, the node id remains unchanged and downstream features rebuild. Refused on a sheet.", stale!()),
            |st, a: RemoveFaceArgs| {
                let s = st.doc()?;
                let faces = a.faces.resolve(s)?;
                if let Some(feature) = a.feature {
                    let feature = feature.resolve(s)?;
                    let (body, selected, rebuild) = s.repick_remove_face(feature, &faces).map_err(err)?;
                    Ok(json!({ "feature": feature, "body": body, "name": s.node_name(feature), "selected_faces": selected, "rebuild": rebuild_json(&rebuild) }))
                } else {
                    let (feature, selected, rebuild) = s.remove_face(a.body.as_ref().map(|b| b.resolve_body(s)).transpose()?, &faces, a.name.as_deref()).map_err(err)?;
                    let body = feature;
                    Ok(json!({ "feature": feature, "body": body, "name": s.node_name(feature), "selected_faces": selected, "rebuild": rebuild_json(&rebuild) }))
                }
            },
        ),
        tool(
            "face_copy",
            "Copy faces of a body into a NEW SHEET body (an open surface, sheet:true, volume 0), as the app's Copy faces; several faces make one sheet. The source stays; the sheet follows later edits of it. Other tools default to a sheet only when it is the document's only body: else pass its id as `body`. Give `feature` to replace the faces. Returns `feature` (also the sheet's id), `selected_faces`, `rebuild`.",
            |st, a: FaceCopyArgs| {
                let s = st.doc()?;
                let faces = a.faces.resolve(s)?;
                if let Some(feature) = a.feature {
                    if a.body.is_some() || a.name.is_some() {
                        return Err("with `feature`, `body` and `name` are not accepted".into());
                    }
                    let feature = feature.resolve(s)?;
                    let (body, selected, rebuild) = s.repick_face_copy(feature, &faces).map_err(err)?;
                    Ok(json!({ "feature": feature, "body": body, "name": s.node_name(feature), "selected_faces": selected, "rebuild": rebuild_json(&rebuild) }))
                } else {
                    let body = opt_piece(s, &a.body)?;
                    let (feature, selected, rebuild) = s.face_copy(body, &faces, a.name.as_deref()).map_err(err)?;
                    Ok(json!({ "feature": feature, "body": feature, "name": s.node_name(feature), "selected_faces": selected, "rebuild": rebuild_json(&rebuild) }))
                }
            },
        ),
        tool(
            "offset_surface",
            "Move faces of a body (solid or sheet) along their normals into a NEW SHEET body, as the app's Offset surface: top lifted 5 gives a sheet 5 above it. Faces meeting smoothly move as one piece, faces at a sharp edge move apart. The source stays. A distance that turns a cylinder inside out fails natively. Same sheet rules as face_copy. Give `feature` to replace the faces; `distance` stays (edit via `dimension_set` key `dist`). Returns `feature` (also the sheet's id), `selected_faces`, `rebuild`.",
            |st, a: OffsetSurfaceArgs| {
                let s = st.doc()?;
                let faces = a.faces.resolve(s)?;
                if let Some(feature) = a.feature {
                    if a.body.is_some() || a.distance.is_some() || a.name.is_some() {
                        return Err("with `feature`, `body`, `distance` and `name` are not accepted; change the distance with `dimension_set`".into());
                    }
                    let feature = feature.resolve(s)?;
                    let (body, selected, rebuild) = s.repick_offset_surface(feature, &faces).map_err(err)?;
                    Ok(json!({ "feature": feature, "body": body, "name": s.node_name(feature), "selected_faces": selected, "rebuild": rebuild_json(&rebuild) }))
                } else {
                    let body = opt_piece(s, &a.body)?;
                    let distance = a.distance.ok_or("`distance` is required unless `feature` is given")?;
                    let (feature, selected, rebuild) = s.offset_surface(body, &faces, &distance, a.name.as_deref()).map_err(err)?;
                    Ok(json!({ "feature": feature, "body": feature, "name": s.node_name(feature), "selected_faces": selected, "rebuild": rebuild_json(&rebuild) }))
                }
            },
        ),
        tool(
            "surface_replace",
            "Replace faces of a solid with a sheet that closes them, as the app's Replace face: the top replaced by a copy of the top lifted 5 makes the block 5 taller. A new solid replaces both inputs (both consumed). The sheet must close exactly what the dropped faces leave open (else refused, free edges named); one face with a one-face sheet may also be reached by the sheet's extension. Give `feature` to re-pick faces and/or sheet. Returns `feature` (also the new solid's id), `selected_faces`, `rebuild`.",
            |st, a: SurfaceReplaceArgs| {
                let s = st.doc()?;
                let faces = a.faces.map(|f| f.resolve(s)).transpose()?;
                let surface = a.surface.map(|b| b.resolve_body(s)).transpose()?;
                if let Some(feature) = a.feature {
                    if a.body.is_some() || a.name.is_some() {
                        return Err("with `feature`, `body` and `name` are not accepted".into());
                    }
                    if faces.is_none() && surface.is_none() {
                        return Err("with `feature`, give `faces` and/or `surface` to re-pick".into());
                    }
                    let feature = feature.resolve(s)?;
                    let (body, selected, rebuild) = s.repick_surface_replace(feature, faces.as_ref(), surface).map_err(err)?;
                    Ok(json!({ "feature": feature, "body": body, "name": s.node_name(feature), "selected_faces": selected, "rebuild": rebuild_json(&rebuild) }))
                } else {
                    let faces = faces.ok_or("`faces` is required unless `feature` is given")?;
                    let surface = surface.ok_or("`surface` is required unless `feature` is given")?;
                    let body = opt_piece(s, &a.body)?;
                    let (feature, selected, rebuild) = s.surface_replace(body, &faces, surface, a.name.as_deref()).map_err(err)?;
                    Ok(json!({ "feature": feature, "body": feature, "name": s.node_name(feature), "selected_faces": selected, "rebuild": rebuild_json(&rebuild) }))
                }
            },
        ),
        tool(
            "stitch",
            "Join two or more sheet bodies into ONE body, as the app's Stitch. Every part is consumed. Sheets that close a shell give a SOLID (six face copies of a plate), otherwise a sheet (`sheet` in the result). Sheets sharing no edge within `tolerance` fail natively; a tolerance wider than the gap between edges would glue sheets that do not meet and is refused. Give `feature` to replace the parts; its tolerance stays. Returns `feature` (also the new body's id), `sheet`, `rebuild`.",
            |st, a: StitchArgs| {
                let s = st.doc()?;
                let parts = a.parts.ok_or("`parts` is required")?.iter().map(|p| p.resolve_body(s)).collect::<Result<Vec<_>, _>>()?;
                let (feature, rebuild) = if let Some(feature) = a.feature {
                    if a.tolerance.is_some() || a.name.is_some() {
                        return Err("with `feature`, `tolerance` and `name` are not accepted; change the tolerance with `dimension_set`".into());
                    }
                    s.repick_stitch(feature.resolve(s)?, &parts).map_err(err)?
                } else {
                    let tolerance = a.tolerance.unwrap_or(Num::Value(STITCH_TOLERANCE_DEFAULT));
                    s.stitch(&parts, &tolerance, a.name.as_deref()).map_err(err)?
                };
                let sheet = rebuild.bodies.iter().find(|b| b.id == feature).map(|b| b.sheet);
                Ok(json!({ "feature": feature, "body": feature, "name": s.node_name(feature), "sheet": sheet, "rebuild": rebuild_json(&rebuild) }))
            },
        ),
        tool(
            "trim",
            "Cut a SHEET by a body and keep one piece, as the app's Trim: the piece nearest `keep` stays as a NEW sheet; the sheet is consumed, `tool` is not. A tool that cuts nothing fails natively. Give `feature` to re-pick. Returns `feature` (= new sheet id), `sheet`, `rebuild`.",
            |st, a: TrimArgs| {
                let s = st.doc()?;
                let body = a.body.map(|b| b.resolve_body(s)).transpose()?;
                let tool = a.tool.map(|b| b.resolve_body(s)).transpose()?;
                let (feature, rebuild) = if let Some(feature) = a.feature {
                    if a.name.is_some() {
                        return Err("with `feature`, `name` is not accepted".into());
                    }
                    if body.is_none() && tool.is_none() && a.keep.is_none() {
                        return Err("with `feature`, give `body`, `tool` and/or `keep` to re-pick".into());
                    }
                    s.repick_trim(feature.resolve(s)?, body, tool, a.keep).map_err(err)?
                } else {
                    let body = body.ok_or("`body` (the sheet to trim) is required unless `feature` is given")?;
                    let tool = tool.ok_or("`tool` is required unless `feature` is given")?;
                    let keep = a.keep.ok_or("`keep` is required unless `feature` is given")?;
                    s.trim(body, tool, keep, a.name.as_deref()).map_err(err)?
                };
                let sheet = rebuild.bodies.iter().find(|b| b.id == feature).map(|b| b.sheet);
                Ok(json!({ "feature": feature, "body": feature, "name": s.node_name(feature), "sheet": sheet, "rebuild": rebuild_json(&rebuild) }))
            },
        ),
        tool(
            "patch",
            "Span a surface over boundary edges into a NEW one-face SHEET, as the app's Patch; the source stays. Edges must close (a chain meeting end to end, or one ring, else refused). A hole rim gives a disc; on a shelled opening pick the OUTER outline for the lid, the inner one for a smaller patch, never both (refused). `thicken` of the sheet (it stays) makes a lid. Give `feature` to re-pick. Returns `feature` (= sheet id), `selected_edges`, `sheet`, `rebuild`.",
            |st, a: PatchArgs| {
                let s = st.doc()?;
                let edges = a.edges.map(|e| e.resolve(s)).transpose()?;
                let tangent = a.mode.map(|m| m == PatchMode::Tangent);
                let (feature, selected, rebuild) = if let Some(feature) = a.feature {
                    if a.body.is_some() || a.name.is_some() {
                        return Err("with `feature`, `body` and `name` are not accepted".into());
                    }
                    if edges.is_none() && tangent.is_none() {
                        return Err("with `feature`, give `edges` and/or `mode` to re-pick".into());
                    }
                    s.repick_patch(feature.resolve(s)?, edges.as_ref(), tangent).map_err(err)?
                } else {
                    let edges = edges.ok_or("`edges` is required unless `feature` is given")?;
                    s.patch(opt_piece(s, &a.body)?, &edges, tangent.unwrap_or(false), a.name.as_deref()).map_err(err)?
                };
                let sheet = rebuild.bodies.iter().find(|b| b.id == feature).map(|b| b.sheet);
                Ok(json!({ "feature": feature, "body": feature, "name": s.node_name(feature), "selected_edges": selected, "sheet": sheet, "rebuild": rebuild_json(&rebuild) }))
            },
        ),
        tool(
            "linear_array",
            concat!(
                "Copy the WHOLE body `count` times along (dx, dy, dz), optionally also along a `second` direction (a \
             grid). The result is one body holding every copy, including all existing holes and cuts. QymCAD's feature \
             pattern is not exposed here. For repeated holes, add circles at expression-driven centres in one sketch, then extrude with op=cut and \
             through=true; this repeats the cut without copying the stock.",
                stale!()
            ),
            |st, a: LinearArrayArgs| {
                let s = st.doc()?;
                let body = body_arg(s, &a.body)?;
                let d1 = ArrayDir { dx: a.dx, dy: a.dy, dz: a.dz, count: a.count };
                let d2: Option<ArrayDir> = a.second.map(Into::into);
                feature_json(s.linear_array(body, &d1, d2.as_ref(), a.name.as_deref()))
            },
        ),
        tool(
            "circular_array",
            concat!(
                "Copy the WHOLE body `count` times about an axis (default world Z), including all existing holes and cuts. \
                 The result is one body. QymCAD's feature pattern is not exposed here. For repeated holes, add circles at \
                 expression-driven centres in one sketch, then extrude with op=cut and through=true; this repeats the cut \
                 without copying the stock.",
                stale!()
            ),
            |st, a: CircularArrayArgs| {
                let s = st.doc()?;
                let body = body_arg(s, &a.body)?;
                let axis = a.axis.as_ref().map(|x| x.resolve(s)).transpose()?;
                feature_json(s.circular_array(body, &a.count, &a.angle, axis.as_ref(), a.name.as_deref()))
            },
        ),
        tool(
            "mirror",
            concat!(
                "Mirror the whole body about a base plane, a datum plane or a planar face; `keep` (default true) keeps \
             the original too, as one body. Refused on a sheet (its face still works as the plane).",
                stale!()
            ),
            |st, a: MirrorArgs| {
                let s = st.doc()?;
                let body = body_arg(s, &a.body)?;
                let plane = a.plane.resolve(s)?;
                feature_json(s.mirror(body, &plane, a.keep, a.name.as_deref()))
            },
        ),
    ]
}
