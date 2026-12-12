//! Solid features. Each call is atomic: if the new feature does not build, the document is left unchanged and
//! the error is returned (see `Session::atomic`).

use crate::error::Error;
use crate::error::Result;
use crate::session::Rebuild;
use crate::session::Session;
use crate::sketch::PlaneRef;
use crate::value::Num;
use crate::Id;
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;

/// What a sketch-based feature does to the part.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    /// Add material to the part's body (creates the first body if there is none).
    #[default]
    Add,
    /// Remove material from the part's body.
    Cut,
    /// Keep only the common volume.
    Intersect,
    /// Create a separate body.
    NewBody,
}

/// Which way from the sketch plane, relative to its normal (XY: +Z, XZ: −Y, YZ: +X, a face: outward).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// Along the normal.
    #[default]
    Normal,
    /// Against the normal (e.g. a pocket cut down from a top plane or face).
    Reverse,
    /// Half to each side.
    Symmetric,
}

/// Arguments of `extrude`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Extrude {
    /// The sketch to extrude.
    pub sketch: Id,
    /// Contour ids (from `sketch_info`). Default: every top-level contour, each minus the contours inside it
    /// (a rectangle with circles inside gives a plate with holes; circles alone give discs).
    #[serde(default)]
    pub profiles: Option<Vec<Id>>,
    /// Points in sketch coordinates selecting contours as native profile clicks.
    #[serde(default)]
    pub profiles_at: Option<Vec<[Num; 2]>>,
    /// Distance, mm (number or expression). Ignored when `through` is set.
    pub height: Num,
    /// Second-side length, mm: normal spans [-down, height], reverse spans [-height, down].
    /// Must evaluate finite and greater than 1e-9; incompatible with symmetric direction or through.
    #[serde(default)]
    pub down: Option<Num>,
    /// What the extrude does to the part: add (creates the first body), cut, intersect, or a new body.
    #[serde(default)]
    pub op: Op,
    /// Which way from the sketch plane, relative to its normal.
    #[serde(default)]
    pub direction: Direction,
    /// Cut/add through the whole body (only for `cut`, `add` onto an existing body, `intersect`).
    #[serde(default)]
    pub through: bool,
    /// Body to modify; must be a current (unconsumed) body. Default: the current body of the part. Not allowed
    /// with `Op::NewBody`.
    #[serde(default)]
    pub target: Option<Id>,
    /// Name for the feature, usable instead of its id later.
    #[serde(default)]
    pub name: Option<String>,
}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// Extrude sketch profiles into a solid, or cut/add/intersect with the part's body. Returns the new body id.
    pub fn extrude(&mut self, a: &Extrude) -> Result<(Id, Rebuild)> {
        Err(Error::NotPorted("extrude"))
    }

    // PORT-STUB
    /// Datum offset with the native Tilt X, Tilt Y and Turn fields, in degrees.
    pub fn plane_offset_tilt(
        &mut self,
        base: &PlaneRef,
        dist: &Num,
        tilt_x: &Num,
        tilt_y: &Num,
        turn: &Num,
        name: Option<&str>,
    ) -> Result<(Id, Rebuild)> {
        Err(Error::NotPorted("plane_offset_tilt"))
    }
}
