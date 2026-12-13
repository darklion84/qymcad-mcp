//! Joints through QymCAD 0.2's joint tool requests: a new joint on two connectors made for it with its limits and
//! drive (`qymcad-assembly/src/all/joint/change.rs:169`, `made`), a slot's drive set or let go and its limits set or
//! taken off as typed values (`ValueOp::SetValue`, `ValueOp::ClearValue`), a joint deleted with its connectors.
//! Positions, readings and limits reached are what the app's solve gives; nothing is solved here.

use crate::assembly::{AnchorPick, AssemblyJointKind, JointAnchor, JointCreate, JointMode, JointRef, JointSlot, LimitEdit};
use crate::error::{Error, Result};
use crate::mechanism::{free_slots, joint_key, kind_name, slot_name, wire};
use crate::session::{words, Session};
use crate::sketch::BaseName;
use crate::topology::{EdgeKind, Element, FaceKind};
use crate::value::Num;
use crate::BodyId;
use qymcad_doc::{
    AnyId, AttachPoint, Axis3, BodyRef, ComponentRec, ConnectorAnchor, ConnectorFacing, ConnectorLife, Id as NativeId, JointHold,
    JointKind, JointRec, JointScope, RelationMotion, SecondaryAxis, SlotRole, ValueInput,
};
use qymcad_math::{Frame3, Vec3};
use qymcad_ops::{
    as_built_hold, slot_frees, slot_motion, AnchorAsk, AssemblyOp, Batch, BatchStep, ConnectorPick, DerivedFacts, NewConnector, NewJoint,
    OpRequest, PullMechanism, SetValue, StepDoes, ValueOp, WorldFrames,
};
use qymcad_rebuild::BodyKey;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Angle drives and limits outside (-180, 180] with their values, by joint, slot and role.
pub(crate) type OutOfTurn = BTreeMap<(NativeId<JointRec>, qymcad_doc::JointSlot, SlotRole), f64>;

/// A resolved anchor: the Part it stands in, what it stands on, and its frame in the world as last built.
struct Anchored {
    owner: NativeId<ComponentRec>,
    anchor: ConnectorAnchor,
    frame: Frame3,
    facing: ConnectorFacing,
}

impl Anchored {
    fn pick(&self) -> ConnectorPick {
        ConnectorPick::New(NewConnector {
            owner: self.owner,
            anchor: self.anchor.clone(),
            point: AttachPoint::Middle,
            facing: self.facing,
            secondary: SecondaryAxis::Derived,
            life: ConnectorLife::OfJoint,
        })
    }

    /// The connector's normal reversed, as the app's facing switch turns it: half a turn about its X
    /// (`qymcad-rebuild/src/anchors.rs:179`), so its Y and Z point the other way.
    fn reversed(self) -> Self {
        let frame = Frame3 { origin: self.frame.origin, x: self.frame.x, y: self.frame.y.reversed() };
        Self { frame, facing: ConnectorFacing::Reversed, ..self }
    }
}

/// The F-158 rule of the 0.1.1 server, kept: a turn reads in (-180, 180], so a drive or a bound outside never matches
/// its reading.
fn angle_in_range(joint: &str, what: &str, value: f64) -> Result<()> {
    if in_turn(value) {
        return Ok(());
    }
    Err(Error::Assembly(format!("{}; nothing was changed", out_of_turn(&format!("{joint} angle"), what, value))))
}

fn in_turn(value: f64) -> bool {
    value > -180.0 && value <= 180.0
}

fn out_of_turn(angle: &str, what: &str, value: f64) -> String {
    format!(
        "{angle} {what} {} is outside (-180, 180] degrees: the reading of a turn lies in (-180, 180], so it would disagree (F-158)",
        wire(value)
    )
}

/// The kinds the server makes are the kinds it edits: a joint of another kind (a file from the app) has slots
/// joint_set and joint_limits do not name, and a result read from another slot would misreport the edit.
fn editable_kind(joint: &JointRec) -> Result<()> {
    if matches!(joint.kind, JointKind::Rigid | JointKind::Slider | JointKind::Revolute) {
        return Ok(());
    }
    Err(Error::Assembly(format!(
        "joint {} is a {} joint: joint_set and joint_limits edit only a slider's offset and a revolute's angle; nothing was changed; edit this joint in the QymCAD app",
        joint.id.raw(),
        kind_name(joint.kind)
    )))
}

fn axis_of(frame: &Frame3, axis: Axis3) -> Vec3 {
    match axis {
        Axis3::X => frame.x.get(),
        Axis3::Y => frame.y.get(),
        Axis3::Z => frame.normal().get(),
    }
}

impl Session {
    /// The app's Joint tool with two anchors picked: Rigid or Slider on planar faces, Revolute on straight edges.
    pub fn joint_create(&mut self, o: &JointCreate) -> Result<Value> {
        if o.name.is_some() {
            return Err(Error::Assembly(
                "naming a joint is not available in QymCAD 0.2: the app names it by its kind and number (\"Slider 1\"); omit name and use the returned id or name".into(),
            ));
        }
        let kind = match o.kind {
            AssemblyJointKind::Rigid => JointKind::Rigid,
            AssemblyJointKind::Slider => JointKind::Slider,
            AssemblyJointKind::Revolute => JointKind::Revolute,
        };
        self.check_create_arguments(o)?;
        let a = self.anchored(&o.a, o.kind)?;
        let mut b = self.anchored(&o.b, o.kind)?;
        if a.owner == b.owner {
            return Err(Error::Assembly(format!(
                "joint_create requires anchors in two different parts; both bodies belong to part {}",
                a.owner.raw()
            )));
        }
        let hold_of = |b: &Anchored| match o.mode {
            JointMode::Align => Ok(JointHold::Align),
            JointMode::AsBuilt => {
                if kind == JointKind::Revolute {
                    collinear(&a.frame, &b.frame)?;
                }
                as_built_hold(WorldFrames { first: a.frame.placement(), second: b.frame.placement() })
                    .ok_or_else(|| Error::Assembly("the anchors' arrangement is not finite; nothing was changed".into()))
            }
        };
        let mut hold = hold_of(&b)?;
        let slide = match o.axis {
            Some(base) => {
                let (axis, reverse) = self.slide_axis(&a, &hold, base)?;
                if reverse {
                    b = b.reversed();
                    hold = hold_of(&b)?;
                }
                axis
            }
            None => qymcad_doc::slide_default(),
        };
        let drive = match o.kind {
            AssemblyJointKind::Slider => o.offset.as_ref(),
            AssemblyJointKind::Revolute => o.angle.as_ref(),
            AssemblyJointKind::Rigid => None,
        };
        let args = json!({"kind": o.kind, "mode": o.mode});
        self.edit_group("joint_create", args, |s| {
            let new = NewJoint { kind, first: a.pick(), second: b.pick(), hold, scope: JointScope::Local, slide };
            let made = s.assembly_run(&OpRequest::Assembly(AssemblyOp::AddJoint(Box::new(new))))?;
            let id = made
                .iter()
                .find_map(|id| if let AnyId::Joint(j) = id { Some(*j) } else { None })
                .ok_or_else(|| Error::Internal("QymCAD made no joint".into()))?;
            let slot = free_slots(kind).first().copied();
            if let (Some(slot), Some(limits)) = (slot, &o.limits) {
                // the limits before the drive, as the app's tool sets them (`change.rs:196`)
                for (role, bound) in [(SlotRole::LimitMin, &limits.min), (SlotRole::LimitMax, &limits.max)] {
                    if let Some(bound) = bound {
                        s.set_joint_value(id, slot, role, bound)?;
                    }
                }
            }
            if let (Some(slot), Some(drive)) = (slot, drive) {
                s.set_joint_value(id, slot, SlotRole::Drive, drive)?;
            }
            Ok(s.joint_result(id, true))
        })
    }

    /// The input checks the 0.1.1 server made and QymCAD 0.2 does not make itself.
    fn check_create_arguments(&self, o: &JointCreate) -> Result<()> {
        let refuse = |text: &str| Err(Error::Assembly(text.into()));
        match o.kind {
            AssemblyJointKind::Revolute => {
                if o.axis.is_some() {
                    return refuse("revolute joint_create does not accept axis: the hinge axis is the anchor edges");
                }
                if o.offset.is_some() {
                    return refuse("revolute joint_create does not accept offset; use angle");
                }
            }
            AssemblyJointKind::Slider | AssemblyJointKind::Rigid if o.angle.is_some() => {
                return refuse("angle is for revolute joints; use offset for a slider");
            }
            AssemblyJointKind::Slider if o.axis.is_none() => return refuse("slider joint_create requires axis.base_plane (XY, XZ or YZ)"),
            AssemblyJointKind::Rigid if o.axis.is_some() => return refuse("rigid joint_create does not accept axis"),
            AssemblyJointKind::Rigid if o.offset.is_some() => return refuse("rigid joint_create does not accept offset"),
            AssemblyJointKind::Rigid if o.limits.is_some() => return refuse("rigid joint_create does not accept limits"),
            _ => {}
        }
        if o.kind == AssemblyJointKind::Revolute {
            if let Some(angle) = &o.angle {
                angle_in_range("joint", "drive", self.eval_num(angle)?)?;
            }
            for bound in o.limits.iter().flat_map(|l| [&l.min, &l.max]).flatten() {
                angle_in_range("joint", "limit", self.eval_num(bound)?)?;
            }
        }
        Ok(())
    }

    /// The anchor of one end: a planar face (Rigid, Slider) or a straight edge (Revolute) of a current body, kept as
    /// the persistent pick of the element a description resolves to now, as the app keeps a picked element: a later
    /// edit cannot move the anchor to another element the description would match then.
    fn anchored(&mut self, anchor: &JointAnchor, kind: AssemblyJointKind) -> Result<Anchored> {
        let key = self.require_current_body(anchor.body)?;
        let wants_edge = kind == AssemblyJointKind::Revolute;
        let (element, sel) = match (&anchor.pick, wants_edge) {
            (AnchorPick::Face(sel), false) => (Element::Faces, sel),
            (AnchorPick::Edge(sel), true) => (Element::Edges, sel),
            (AnchorPick::Face(_), true) => {
                return Err(Error::Assembly(
                    "revolute joint_create needs a straight edge anchor on each part: a planar face would turn the part about the face normal; nothing was changed".into(),
                ))
            }
            (AnchorPick::Edge(_), false) => {
                let name = if kind == AssemblyJointKind::Rigid { "rigid" } else { "slider" };
                return Err(Error::Assembly(format!("{name} joint_create needs planar face anchors; edge anchors are for revolute")));
            }
        };
        let (mut reference, ids, _) = self.frozen_selection(key, element, sel)?;
        let [id] = ids.as_slice() else {
            return Err(Error::Invalid(format!(
                "the anchor must match exactly one element of body {}, it matched {ids:?}",
                BodyId::from(key)
            )));
        };
        reference.expect = qymcad_doc::Cardinality::One;
        let topology = self.read_topology(key, false)?;
        let body = BodyRef::from(key);
        let anchor = if wants_edge {
            let edge = topology.edges.iter().find(|e| e.id == *id);
            if edge.map(|e| e.kind) != Some(EdgeKind::Line) {
                return Err(Error::Assembly(format!(
                    "revolute joint_create needs a straight edge anchor; body {} edge {id} is {:?}",
                    BodyId::from(key),
                    edge.map(|e| e.kind)
                )));
            }
            ConnectorAnchor::EdgeMiddle { body, edge: reference }
        } else {
            let face = topology.faces.iter().find(|f| f.id == *id);
            if face.map(|f| f.kind) != Some(FaceKind::Plane) {
                return Err(Error::Assembly(format!(
                    "joint_create supports planar face anchors; body {} face {id} is {:?}",
                    BodyId::from(key),
                    face.map(|f| f.kind)
                )));
            }
            ConnectorAnchor::FaceCentre { body, face: reference }
        };
        self.anchored_on(key, anchor)
    }

    fn anchored_on(&self, key: BodyKey, anchor: ConnectorAnchor) -> Result<Anchored> {
        let owner = self.body_owner(key);
        let read = self.native.read();
        let doc = read.doc();
        if doc.components().get(owner).and_then(|c| c.parent) != Some(doc.root()) {
            return Err(Error::Assembly(format!("part {} is nested; joints join root-child Parts only", owner.raw())));
        }
        let ask = AnchorAsk { owner, anchor: &anchor, point: AttachPoint::Middle, secondary: &SecondaryAxis::Derived };
        let frame = read
            .facts()
            .anchor_frame(ask)
            .ok_or_else(|| Error::Assembly(format!("the anchor on body {} has no frame on the body as built", BodyId::from(key))))?;
        Ok(Anchored { owner, anchor, frame, facing: ConnectorFacing::AsAnchor })
    }

    /// The axis of the slot's frame a slider travels along: the one along the base-plane normal of A's Part (XY +Z,
    /// XZ -Y, YZ +X). QymCAD 0.2 slides along an axis of the frame it measures the slot in (`JointRec::slide`): A's
    /// connector frame for an aligned joint, and for a joint held as built A's frame carried by the arrangement held
    /// (`qymcad-rebuild/src/assembly.rs:585`), which at creation is B's connector frame. Held as built, that axis must
    /// point the promised way, or a positive offset would travel against it: a Y or Z axis that points against it
    /// asks for B's connector reversed (`true`), as the app's facing switch makes it; reported as `signed_world_axis`.
    fn slide_axis(&self, a: &Anchored, hold: &JointHold, base: BaseName) -> Result<(Axis3, bool)> {
        let local = match base {
            BaseName::XY => Vec3 { x: 0.0, y: 0.0, z: 1.0 },
            BaseName::XZ => Vec3 { x: 0.0, y: -1.0, z: 0.0 },
            BaseName::YZ => Vec3 { x: 1.0, y: 0.0, z: 0.0 },
        };
        let read = self.native.read();
        let doc = read.doc();
        let world = qymcad_doc::component_world(&doc, a.owner, read.derived().assembly()).unwrap_or(qymcad_math::Placement::IDENTITY);
        let want = world.direction(local);
        let unit = |axis| match axis {
            Axis3::X => Vec3 { x: 1.0, y: 0.0, z: 0.0 },
            Axis3::Y => Vec3 { x: 0.0, y: 1.0, z: 0.0 },
            Axis3::Z => Vec3 { x: 0.0, y: 0.0, z: 1.0 },
        };
        let axes = [Axis3::Z, Axis3::X, Axis3::Y];
        let found = match hold {
            JointHold::AsBuilt { relative } => {
                let slot = relative.then(a.frame.placement());
                let along = |sense: f64| move |axis: &Axis3| (slot.direction(unit(*axis)).dot(want) - sense).abs() < 1e-9;
                let ahead = axes.into_iter().find(along(1.0)).map(|axis| (axis, false));
                ahead.or_else(|| [Axis3::Z, Axis3::Y].into_iter().find(along(-1.0)).map(|axis| (axis, true)))
            }
            JointHold::Align => {
                axes.into_iter().find(|axis| (axis_of(&a.frame, *axis).dot(want).abs() - 1.0).abs() < 1e-9).map(|axis| (axis, false))
            }
        };
        found.ok_or_else(|| {
            Error::Assembly(if matches!(hold, JointHold::Align) {
                format!(
                    "slider travel along the {base:?} normal is not an axis of anchor A's connector frame; QymCAD 0.2 slides along the face normal or an in-face axis of the connector; nothing was changed"
                )
            } else {
                format!(
                    "slider travel along the {base:?} normal of A's part is, held as built, not an axis of anchor B's connector frame pointing that way (QymCAD 0.2 measures the slot in B's frame; its normal and in-face Y can be reversed, its in-face X cannot), so a positive offset would travel another way; nothing was changed; pick another B face, mode align, or another base_plane"
                )
            })
        })
    }

    /// A joint's value as typed: a number or a formula, refused by QymCAD 0.2's value door with its own words.
    pub(crate) fn set_joint_value(
        &mut self,
        joint: NativeId<JointRec>,
        slot: qymcad_doc::JointSlot,
        role: SlotRole,
        value: &Num,
    ) -> Result<()> {
        let input = value.input()?;
        let request = OpRequest::Value(ValueOp::SetValue(SetValue { key: joint_key(joint, slot, role), input }));
        self.assembly_run(&request).map(drop)
    }

    fn clear_joint_value(&mut self, joint: NativeId<JointRec>, slot: qymcad_doc::JointSlot, role: SlotRole) -> Result<()> {
        self.assembly_run(&OpRequest::Value(ValueOp::ClearValue(joint_key(joint, slot, role)))).map(drop)
    }

    pub(crate) fn joint_record(&self, joint: &JointRef) -> Result<JointRec> {
        let raw = self.resolve_joint(joint)?;
        let read = self.native.read();
        let doc = read.doc();
        let found = doc.joints().iter().find(|j| j.id.raw() == raw).cloned();
        found.ok_or_else(|| Error::Assembly(format!("no joint with id {raw}")))
    }

    /// The free slot of a joint the wire's slot name asks for.
    fn named_slot(joint: &JointRec, slot: JointSlot) -> Option<qymcad_doc::JointSlot> {
        let motion = match slot {
            JointSlot::Angle => RelationMotion::Turn,
            JointSlot::Offset => RelationMotion::Travel,
        };
        qymcad_doc::JointSlot::ALL.into_iter().find(|s| slot_frees(joint.kind, *s) && slot_motion(joint.kind, *s) == Some(motion))
    }

    pub fn joint_set(&mut self, joint: &JointRef, offset: Option<&Num>, release: Option<&str>) -> Result<Value> {
        match (offset, release) {
            (Some(_), Some(_)) | (None, None) => Err(Error::Assembly("joint_set requires exactly one of offset or release".into())),
            (_, Some(slot)) if slot != "offset" => Err(Error::Assembly("joint_set requires exactly one of offset or release".into())),
            _ => self.joint_set_slot(joint, JointSlot::Offset, offset, release.is_some()),
        }
    }

    /// The value field of a joint's free slot (Slider offset in mm, Revolute angle in degrees), or its release. A plain
    /// number past a limit is refused by QymCAD 0.2; a formula past it is held at the limit and reported as clamped.
    pub fn joint_set_slot(&mut self, joint: &JointRef, slot: JointSlot, value: Option<&Num>, release: bool) -> Result<Value> {
        let record = self.joint_record(joint)?;
        editable_kind(&record)?;
        let name = if slot == JointSlot::Angle { "angle" } else { "offset" };
        let id = record.id;
        let native = Self::named_slot(&record, slot).ok_or_else(|| {
            Error::Assembly(format!("joint {} has no editable {name} slot for kind {}", id.raw(), kind_name(record.kind)))
        })?;
        if value.is_some() == release {
            return Err(Error::Assembly(format!("joint_set requires exactly one of {name} or release")));
        }
        let key = joint_key(id, native, SlotRole::Drive);
        let previous = self.native.read().head().evaluation.number(&key).ok().filter(|_| record.slots.get(native).drive.is_some());
        let stored = record.slots.get(native).drive.as_ref().map(|v| v.input().clone());
        let args = json!({"joint": id.raw(), name: value, "release": release.then_some(name)});
        let (requested, input) = match value {
            Some(value) => {
                let requested = self.eval_num(value)?;
                if slot == JointSlot::Angle {
                    angle_in_range(&format!("joint {}", id.raw()), "drive", requested)?;
                }
                (Some(requested), Some(value.input()?))
            }
            None => (None, None),
        };
        let changed = input != stored;
        let result = |s: &Session, changed: bool| {
            let mut out = s.joint_result(id, changed);
            out["previous"] = json!(previous.map(wire));
            out["requested"] = json!(requested.map(wire));
            out["evaluated"] = json!(requested.map(wire));
            out
        };
        if !changed {
            return Ok(result(self, false));
        }
        self.edit_group("joint_set", args, |s| {
            match value {
                Some(value) => s.set_joint_value(id, native, SlotRole::Drive, value)?,
                None => s.release_drive(id, native)?,
            }
            Ok(result(s, true))
        })
    }

    /// A drive let go as the app's joint card lets its lock go (`qymcad-assembly/src/joint_card.rs:46-66`): the drive
    /// cleared and every Part written where the last solve left it (`stay_where_solved`, `AssemblyOp::Pull`) in one
    /// step; with no drive the solve starts from the stored placements, so a Part not written would go back there.
    fn release_drive(&mut self, joint: NativeId<JointRec>, slot: qymcad_doc::JointSlot) -> Result<()> {
        let request = {
            let read = self.native.read();
            let clear = OpRequest::Value(ValueOp::ClearValue(joint_key(joint, slot, SlotRole::Drive)));
            match qymcad_ops::stay_where_solved(read.doc(), &read.facts()) {
                Some(pull) => OpRequest::Batch(Batch {
                    steps: vec![
                        BatchStep { at: None, does: StepDoes::Request(clear) },
                        BatchStep { at: None, does: StepDoes::Request(OpRequest::Assembly(AssemblyOp::Pull(pull))) },
                    ],
                }),
                None => clear,
            }
        };
        self.assembly_run(&request).map(drop)
    }

    /// The Limits section of the joint box: each bound kept, taken off (value and formula, `ValueOp::ClearValue`), or
    /// set as a number or a formula. A limit narrowed under the drive holds the joint at the limit, reported as clamped.
    pub fn joint_limits(&mut self, joint: &JointRef, slot: Option<JointSlot>, min: &LimitEdit, max: &LimitEdit) -> Result<Value> {
        let record = self.joint_record(joint)?;
        editable_kind(&record)?;
        let id = record.id;
        let free = free_slots(record.kind);
        let Some(&native) = free.first() else {
            return Err(Error::Assembly(format!("joint {} of kind {} has no free slot to limit", id.raw(), kind_name(record.kind))));
        };
        if let Some(slot) = slot {
            if Self::named_slot(&record, slot) != Some(native) {
                let name = if slot == JointSlot::Angle { "angle" } else { "offset" };
                return Err(Error::Assembly(format!("joint {} has no editable {name} slot for kind {}", id.raw(), kind_name(record.kind))));
            }
        }
        if matches!((min, max), (LimitEdit::Keep, LimitEdit::Keep)) {
            return Err(Error::Assembly("joint_limits requires min or max".into()));
        }
        let turn = slot_motion(record.kind, native) == Some(RelationMotion::Turn);
        let limits = &record.slots.get(native).limits;
        let mut edits = Vec::new();
        for (role, edit, stored) in [(SlotRole::LimitMin, min, &limits.min), (SlotRole::LimitMax, max, &limits.max)] {
            let stored = stored.as_ref().map(|v| v.input().clone());
            match edit {
                LimitEdit::Keep => {}
                LimitEdit::Clear if stored.is_some() => edits.push((role, None)),
                LimitEdit::Clear => {}
                LimitEdit::Set(value) => {
                    if turn {
                        angle_in_range(&format!("joint {}", id.raw()), "limit", self.eval_num(value)?)?;
                    }
                    if Some(value.input()?) != stored {
                        edits.push((role, Some(value.clone())));
                    }
                }
            }
        }
        if edits.is_empty() {
            return Ok(self.joint_result(id, false));
        }
        // QymCAD 0.2 checks each bound against the other as it stands: a new minimum above the maximum now in force
        // is written after the maximum, so a range moved past the old one up or down is never crossed on the way.
        if let [(SlotRole::LimitMin, Some(new_min)), (SlotRole::LimitMax, _)] = edits.as_slice() {
            let max_now = limits
                .max
                .as_ref()
                .and_then(|_| self.native.read().head().evaluation.number(&joint_key(id, native, SlotRole::LimitMax)).ok());
            if max_now.is_some_and(|max| self.eval_num(new_min).is_ok_and(|min| min > max)) {
                edits.reverse();
            }
        }
        let name = slot_name(record.kind, native);
        let args = json!({"joint": id.raw(), "slot": name});
        self.edit_group("joint_limits", args, |s| {
            for (role, value) in &edits {
                match value {
                    Some(value) => s.set_joint_value(id, native, *role, value)?,
                    None => s.clear_joint_value(id, native, *role)?,
                }
            }
            Ok(s.joint_result(id, true))
        })
    }

    /// The joint deleted with the connectors made for it (`AssemblyOp::DeleteJoint`); Parts keep where they stand: the
    /// solve returns a freedom nothing drives to its stored placement, so the poses it reached are written in the call.
    pub fn joint_delete(&mut self, joint: &JointRef) -> Result<Value> {
        let record = self.joint_record(joint)?;
        let connectors = |s: &Session| -> Vec<u64> { s.native.read().doc().connectors().iter().map(|c| c.id.raw()).collect() };
        let before = connectors(self);
        self.edit_group("joint_delete", json!({"joint": record.id.raw()}), |s| {
            let reached = s.solved_poses();
            s.assembly_run(&OpRequest::Assembly(AssemblyOp::DeleteJoint(record.id)))?;
            s.keep_solved_poses(reached)?;
            let after = connectors(s);
            let removed: Vec<_> = before.iter().filter(|c| !after.contains(c)).collect();
            Ok(json!({"removed_joint": record.id.raw(), "removed_connectors": removed, "placements": s.placements(),
                "diagnostics": s.mechanism_health(), "changed": true}))
        })
    }

    /// Every component the last solve stands elsewhere than its stored placement, as the app collects them before it
    /// lets a drive or a relation go (`qymcad_ops::stay_where_solved`, `qymcad-ops/src/assembly/mod.rs:256`).
    pub(crate) fn solved_poses(&self) -> Option<PullMechanism> {
        let read = self.native.read();
        qymcad_ops::stay_where_solved(read.doc(), &read.facts())
    }

    /// The poses [`Self::solved_poses`] took before a deletion written as the placements of the components still in the
    /// document (`AssemblyOp::Pull`), as the app's DeleteRelation keeps the Parts a relation drove: without it a Part a
    /// deleted joint held goes back to its stored placement. Called inside the deleting call: one undo step.
    pub(crate) fn keep_solved_poses(&mut self, reached: Option<PullMechanism>) -> Result<()> {
        let Some(mut pull) = reached else { return Ok(()) };
        {
            let read = self.native.read();
            let doc = read.doc();
            pull.poses.retain(|pose| doc.holds(AnyId::Component(pose.component)));
        }
        if pull.poses.is_empty() {
            return Ok(());
        }
        self.assembly_run(&OpRequest::Assembly(AssemblyOp::Pull(pull))).map(drop)
    }

    /// The angle drives and limits of every turning slot whose value now lies outside (-180, 180] (F-158), with the
    /// value: QymCAD 0.2 stores such a value and reads the turn wrapped, so a formula a parameter edit takes out of the
    /// range would disagree with its reading. The call boundary refuses one that a call makes ([`Self::angle_problems`]).
    pub(crate) fn angles_out_of_turn(&self) -> OutOfTurn {
        let read = self.native.read();
        let evaluation = &read.head().evaluation;
        let mut out = BTreeMap::new();
        for joint in read.doc().joints().iter() {
            for slot in free_slots(joint.kind).into_iter().filter(|slot| slot_motion(joint.kind, *slot) == Some(RelationMotion::Turn)) {
                let rec = joint.slots.get(slot);
                let given = [(SlotRole::Drive, &rec.drive), (SlotRole::LimitMin, &rec.limits.min), (SlotRole::LimitMax, &rec.limits.max)];
                for role in given.into_iter().filter_map(|(role, given)| given.as_ref().map(|_| role)) {
                    let Ok(value) = evaluation.number(&joint_key(joint.id, slot, role)) else { continue };
                    if !in_turn(value) {
                        out.insert((joint.id, slot, role), value);
                    }
                }
            }
        }
        out
    }

    /// The refusals of the angles out of the turn a call made: those not out of it before.
    pub(crate) fn angle_problems(&self, before: &OutOfTurn, now: &OutOfTurn) -> Vec<String> {
        let read = self.native.read();
        let doc = read.doc();
        now.iter()
            .filter(|(key, _)| !before.contains_key(key))
            .map(|((joint, _, role), value)| {
                let name = words().name(&qymcad_doc::display_name(&doc, AnyId::Joint(*joint)));
                let what = if *role == SlotRole::Drive { "drive" } else { "limit" };
                format!(
                    "{name} ({}): {}; keep the parameters its formula reads so that it stays within (-180, 180]",
                    joint.raw(),
                    out_of_turn("angle", what, *value)
                )
            })
            .collect()
    }

    /// A joint with its state, the clamp a limit makes of its drive, placements and health.
    pub(crate) fn joint_result(&self, id: NativeId<JointRec>, changed: bool) -> Value {
        let mut out = self.joint_info(id);
        let record = self.native.read().doc().joint(id).cloned();
        let Some(record) = record else { return out };
        let free = free_slots(record.kind).first().copied();
        let place = free.map_or(1, |slot| if slot_motion(record.kind, slot) == Some(RelationMotion::Turn) { 0 } else { 1 });
        let name = out["name"].clone();
        out["joint"] = json!({"id": id.raw(), "name": name, "kind": kind_name(record.kind)});
        out["connector_ids"] = json!([record.first.raw(), record.second.raw()]);
        out["read"] = out["read"][place].clone();
        out["unit"] = json!(if place == 0 { "deg" } else { "mm" });
        let drive = free.and_then(|slot| record.slots.get(slot).drive.as_ref().map(|v| v.input().clone()));
        out["driven"] = json!(drive.is_some());
        out["expression"] = match &drive {
            Some(ValueInput::Formula(f)) if f.as_literal().is_none() => json!(f.text()),
            _ => Value::Null,
        };
        out["state"] = json!(match &drive {
            Some(ValueInput::Formula(f)) if f.as_literal().is_none() => "formula",
            Some(_) => "numeric",
            None => "free",
        });
        out["clamped"] = self.clamp_of(&record).unwrap_or(Value::Null);
        out["placements"] = json!(self.placements());
        out["diagnostics"] = self.mechanism_health();
        out["changed"] = json!(changed);
        out
    }
}

/// The 0.1.1 rule for a Revolute held as built, kept: the two hinge edges on one line, or the Part would turn about
/// A's edge while standing off it.
fn collinear(a: &Frame3, b: &Frame3) -> Result<()> {
    let (da, db) = (a.normal().get(), b.normal().get());
    let cross = da.cross(db);
    let angle = cross.length().atan2(da.dot(db).abs()).to_degrees();
    let off = b.origin - a.origin;
    let distance = (off - da * off.dot(da)).length();
    if angle <= 1e-6 && distance <= 1e-4 {
        return Ok(());
    }
    Err(Error::Assembly(format!(
        "revolute hinge axes are not collinear (distance {} mm, angle {}°): place the part on the hinge first or use mode align; nothing was changed",
        wire(distance),
        wire(angle)
    )))
}
