//! Native root-child Parts and planar Rigid/Slider joints (ADR 0051).

use crate::error::Error;
use crate::error::Result;
use crate::session::Session;
use crate::sketch::BaseName;
use crate::topology::Sel;
use crate::value::Num;
use crate::Id;
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum PartRef {
    Id(Id),
    Name(String),
    Root {
        /// Select the root navigation context; must be true.
        root: bool,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum JointRef {
    Id(Id),
    Name(String),
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AssemblyJointKind {
    Rigid,
    Slider,
    Revolute,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum JointMode {
    Align,
    AsBuilt,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PartRotation {
    /// Finite nonzero parent-local rotation axis.
    pub axis: [f64; 3],
    /// Finite right-handed rotation in degrees.
    pub angle_deg: f64,
}

/// What is picked on the anchor body: a planar face (Rigid, Slider) or a straight edge (Revolute hinge axis).
#[derive(Clone, Debug)]
pub enum AnchorPick {
    Face(Sel),
    Edge(Sel),
}

#[derive(Clone, Debug)]
pub struct JointAnchor {
    pub body: Id,
    pub pick: AnchorPick,
}

impl JointAnchor {
    pub fn face(body: Id, sel: Sel) -> Self {
        Self { body, pick: AnchorPick::Face(sel) }
    }

    pub fn edge(body: Id, sel: Sel) -> Self {
        Self { body, pick: AnchorPick::Edge(sel) }
    }
}

/// A joint's free slot, as the app names it: Revolute turns `angle` (degrees), Slider travels `offset` (mm).
#[derive(Clone, Copy, Debug, Deserialize, Serialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum JointSlot {
    Angle,
    Offset,
}

/// One bound of the app's Limits section: keep it, tick it off (value and formula), or set a number or formula.
#[derive(Clone, Debug)]
pub enum LimitEdit {
    Keep,
    Clear,
    Set(Num),
}

/// Limits given at joint creation, applied before the first drive.
#[derive(Clone, Debug, Default)]
pub struct JointLimits {
    pub min: Option<Num>,
    pub max: Option<Num>,
}

#[derive(Clone, Debug)]
pub struct JointCreate {
    pub name: Option<String>,
    pub kind: AssemblyJointKind,
    pub a: JointAnchor,
    pub b: JointAnchor,
    pub mode: JointMode,
    pub axis: Option<BaseName>,
    pub offset: Option<Num>,
    /// Revolute angle in degrees: number or native formula.
    pub angle: Option<Num>,
    pub limits: Option<JointLimits>,
}

/// The limit fields' range in the app's joint box (`popup.rs:113-118`).
/// The text of the F-166 note.
pub const EDGE_ANCHOR_NOTE: &str = "QymCAD.app reports this joint's anchor as lost after opening the file until Edit → Rebuild all (F-166)";

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    pub fn assembly_info(&self) -> Value {
        Value::Null
    }

    // PORT-STUB
    /// The note a result carries while the document holds a joint on an edge or a vertex (F-166): QymCAD.app itself loses such
    /// an anchor on opening a saved file, and a workaround in the file is not ours to make.
    pub fn edge_anchor_note(&self) -> Option<&'static str> {
        None
    }

    // PORT-STUB
    pub fn ground(&mut self, part: &PartRef, grounded: bool) -> Result<Value> {
        Err(Error::NotPorted("ground"))
    }

    // PORT-STUB
    pub fn joint_create(&mut self, o: &JointCreate) -> Result<Value> {
        Err(Error::NotPorted("joint_create"))
    }

    // PORT-STUB
    pub fn joint_delete(&mut self, joint: &JointRef) -> Result<Value> {
        Err(Error::NotPorted("joint_delete"))
    }

    // PORT-STUB
    /// The app's Limits section of the joint box for the joint's free slot. A bound that excludes the current value
    /// clamps it, as natively; the clamp is reported, never silent.
    pub fn joint_limits(&mut self, joint: &JointRef, slot: Option<JointSlot>, min: &LimitEdit, max: &LimitEdit) -> Result<Value> {
        Err(Error::NotPorted("joint_limits"))
    }

    // PORT-STUB
    pub fn joint_set(&mut self, joint: &JointRef, offset: Option<&Num>, release: Option<&str>) -> Result<Value> {
        Err(Error::NotPorted("joint_set"))
    }

    // PORT-STUB
    /// The app's value field of a joint's free slot (Slider offset in mm, Revolute angle in degrees), or its
    /// release. A value outside the limits is clamped natively and reported.
    pub fn joint_set_slot(&mut self, joint: &JointRef, slot: JointSlot, value: Option<&Num>, release: bool) -> Result<Value> {
        Err(Error::NotPorted("joint_set_slot"))
    }

    // PORT-STUB
    pub fn part_new(&mut self, name: &str) -> Result<Value> {
        Err(Error::NotPorted("part_new"))
    }

    // PORT-STUB
    pub fn part_place(&mut self, part: &PartRef, translation_mm: [f64; 3], rotation: Option<&PartRotation>) -> Result<Value> {
        Err(Error::NotPorted("part_place"))
    }

    // PORT-STUB
    pub fn part_select(&mut self, part: &PartRef) -> Result<Value> {
        Err(Error::NotPorted("part_select"))
    }

    // PORT-STUB
    pub fn resolve_joint(&self, joint: &JointRef) -> Result<Id> {
        Err(Error::NotPorted("resolve_joint"))
    }

    // PORT-STUB
    pub fn resolve_part(&self, part: &PartRef) -> Result<Id> {
        Err(Error::NotPorted("resolve_part"))
    }
}
