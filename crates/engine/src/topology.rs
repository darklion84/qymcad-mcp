//! Topology of a built body (faces and edges with persistent ids) and selections: explicit ids or descriptive
//! queries that QymCAD re-evaluates on every rebuild (FINDINGS F-010).
//!
//! Ids are only valid after a rebuild and belong to one body: a feature creates a new body (F-009), so re-read
//! the topology of the current body after every feature.

use crate::error::Result;
use crate::session::Session;
use crate::{BodyId, Id};
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;

/// A persistent face, edge or vertex name. Decimal strings preserve all 64 bits in JSON clients.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TopoId(pub u64);

impl From<qymcad_doc::NameId> for TopoId {
    fn from(name: qymcad_doc::NameId) -> Self {
        Self(name.bits())
    }
}

impl std::fmt::Display for TopoId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl std::str::FromStr for TopoId {
    type Err = ();

    /// Only the canonical decimal form `topology` writes: no sign, spaces or leading zeros, at most `u64::MAX`.
    fn from_str(text: &str) -> std::result::Result<Self, ()> {
        let canonical = !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) && (text == "0" || !text.starts_with('0'));
        canonical.then(|| text.parse().ok().map(Self)).flatten().ok_or(())
    }
}

impl Serialize for TopoId {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for TopoId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        let text = value.as_str().ok_or_else(|| {
            serde::de::Error::custom("topology ids must be decimal strings: JSON numbers can lose precision for 64-bit ids")
        })?;
        text.parse().map_err(|_| serde::de::Error::custom(format!("expected a decimal u64 topology id, got {text:?}")))
    }
}

impl JsonSchema for TopoId {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "TopoId".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({"type": "string", "pattern": "^(0|[1-9][0-9]{0,19})$"})
    }
}

pub(crate) fn picked(id: TopoId) -> qymcad_doc::Picked {
    qymcad_doc::Picked { name: qymcad_doc::NameId::from_bits(id.0), seen: None }
}

pub(crate) fn one_pick(id: TopoId) -> qymcad_doc::TopoRef {
    qymcad_doc::TopoRef::one(picked(id))
}

/// The geometric kind of a face.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FaceKind {
    Plane,
    Cylinder,
    Cone,
    Sphere,
    Other,
}

/// The geometric kind of an edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EdgeKind {
    Line,
    /// A full circle (closed).
    Circle,
    /// Part of a circle.
    Arc,
    Other,
}

/// A geometric kind in a selection; `Other` applies to either faces or edges.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SelectionKind {
    Line,
    Circle,
    Arc,
    /// Noncircular curved edges: arcs and other curves; excludes full circles.
    Curve,
    Plane,
    Cylinder,
    Cone,
    Sphere,
    Other,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct FaceInfo {
    /// Persistent face id (valid for this body, after the latest rebuild).
    pub id: TopoId,
    /// More than one native face shares this persistent name; it cannot be selected unambiguously.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ambiguous_id: bool,
    /// Plane, cylinder, cone, sphere or other.
    pub kind: FaceKind,
    /// Area-weighted centre of the face, mm.
    pub centroid: [f64; 3],
    /// Outward unit normal; planes only (on curved faces an average normal is meaningless, F-011).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub normal: Option<[f64; 3]>,
    /// mm²; a plane's exact area, a curved face's from its display mesh (a cylinder's a little under the exact one, F-058).
    pub area: f64,
    /// Cylinder/cone axis: a point on it and the unit direction. For cylinders the point is the
    /// face centroid projected onto the axis, at the face's axial position (not on its curved surface).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub axis: Option<[[f64; 3]; 2]>,
    /// Cylinder or sphere radius, mm.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
    /// Sphere centre.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub center: Option<[f64; 3]>,
    /// Ids of the edges bounding the face (with `adjacency`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edges: Option<Vec<TopoId>>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct EdgeInfo {
    /// Persistent edge id (valid for this body, after the latest rebuild).
    pub id: TopoId,
    /// Line, full circle, arc or other (spline).
    pub kind: EdgeKind,
    /// Start and end points (equal for a full circle).
    pub a: [f64; 3],
    /// End point (equals `a` for a full circle).
    pub b: [f64; 3],
    /// Midpoint along the edge.
    pub mid: [f64; 3],
    /// mm
    #[serde(skip_serializing_if = "Option::is_none")]
    pub length: Option<f64>,
    /// Circle/arc centre, axis (unit normal of its plane) and radius.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub center: Option<[f64; 3]>,
    /// Circle/arc axis: the unit normal of its plane.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub axis: Option<[f64; 3]>,
    /// Circle/arc radius, mm.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
    /// The two faces meeting at the edge (with `adjacency`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub faces: Option<[TopoId; 2]>,
    /// A seam: the closing line of a round face, with that face on both sides. Fillet/chamfer selections
    /// drop these edges with a result note; select/topology previews retain them. Bodies with ambiguous
    /// face names cannot prove seams through the pinned bridge and do not set this flag.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub seam: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Topology {
    /// All positions, normals, axes and directional selection rules use the owning Part's local frame.
    pub coordinate_frame: &'static str,
    /// The body the ids belong to.
    pub body: BodyId,
    /// Localised native body label, independent of the producing feature's name.
    pub body_name: String,
    /// Its faces.
    pub faces: Vec<FaceInfo>,
    /// Its edges.
    pub edges: Vec<EdgeInfo>,
    /// Native naming problems; geometry remains available for inspection and export.
    pub warnings: Vec<String>,
}

/// Part-local axis, for `Sel::Extreme` and axis directions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum Axis {
    X,
    Y,
    Z,
}

/// The role a face plays in the feature that made it (QymCAD's structural name).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// The profile face of an extrude/revolve (at the sketch plane).
    CapStart,
    /// The far cap of an extrude (the translated profile), e.g. the top of a block extruded up from XY.
    CapEnd,
    /// A side face produced by a profile edge.
    Wall,
    /// A surface of revolution.
    Revolved,
    /// A hole's wall.
    Hole,
    /// A fillet or chamfer surface.
    Blend,
    /// The inner wall of a shell.
    ShellWall,
}

/// What a selection is evaluated against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Element {
    Faces,
    Edges,
}

/// A selection of faces or edges of a body: explicit persistent ids, or a description that QymCAD re-evaluates
/// on every rebuild (so it survives upstream edits — prefer it). Engine-only edge filters are lowered to ids
/// before mapping onto `qymcad_core::refs::Query`.
#[derive(Clone, Debug, PartialEq)]
pub enum Sel {
    /// These ids (from `topology`).
    Ids(Vec<TopoId>),
    /// Faces or edges with the same geometric kind reported by `topology`; resolved to ids for previews.
    Kind(SelectionKind),
    /// Faces made by a feature (node id), optionally only one role (e.g. `CapEnd`: the top of an extrude).
    OfFeature { feature: Id, role: Option<Role> },
    /// Faces whose outward normal is within `tol_deg` of `dir`.
    Facing { dir: [f64; 3], tol_deg: f64 },
    /// Edges running along `dir` (either sense) within `tol_deg`.
    Along { dir: [f64; 3], tol_deg: f64 },
    /// Inward corners between two distinct faces, including curved junctions; excludes seams and G1 junctions.
    Concave,
    /// Outward corners between two distinct faces, including curved junctions; excludes seams and G1 junctions.
    Convex,
    /// The elements whose centre (faces) or midpoint (edges) is extreme along a Part-local axis (all ties).
    Extreme { axis: Axis, max: bool },
    /// The largest face by area / the longest edge (all ties).
    Largest,
    /// The edges bounding the selected faces.
    EdgesOf(Box<Sel>),
    /// The edges continuing the seed edges tangentially (within `tol_deg`).
    TangentChain { seed: Box<Sel>, tol_deg: f64 },
    /// The edges where a face of the first set meets a face of the second.
    Between(Box<Sel>, Box<Sel>),
    /// Everything in any of the sets.
    Union(Vec<Sel>),
    /// The first set without the second.
    Minus(Box<Sel>, Box<Sel>),
    /// The elements of the first set that are also in the second.
    And(Box<Sel>, Box<Sel>),
}

impl Sel {
    /// Whether this composition includes inward or outward edge corner filters.
    pub fn corner_filters(&self) -> (bool, bool) {
        let combine = |a: (bool, bool), b: (bool, bool)| (a.0 || b.0, a.1 || b.1);
        match self {
            Self::Concave => (true, false),
            Self::Convex => (false, true),
            Self::Union(v) => v.iter().map(Self::corner_filters).fold((false, false), combine),
            Self::And(a, b) | Self::Minus(a, b) | Self::Between(a, b) => combine(a.corner_filters(), b.corner_filters()),
            Self::EdgesOf(s) | Self::TangentChain { seed: s, .. } => s.corner_filters(),
            _ => (false, false),
        }
    }

    /// An explicit pick list (`Ids`), as opposed to a description.
    pub fn is_ids(&self) -> bool {
        matches!(self, Sel::Ids(_))
    }
}

impl Session {
    pub fn select(&mut self, body: Option<Id>, el: Element, sel: &Sel) -> Result<(Id, Vec<TopoId>)> {
        let (body, ids, _) = self.select_body(body.map(BodyId::from), el, sel)?;
        Ok((
            match body {
                BodyId::Node(id) | BodyId::Piece { node: id, .. } => id,
            },
            ids,
        ))
    }

    pub fn topology(&mut self, body: Option<BodyId>, adjacency: bool) -> Result<Topology> {
        let key = self.body_or_current(body)?;
        self.read_topology(key, adjacency)
    }
}
