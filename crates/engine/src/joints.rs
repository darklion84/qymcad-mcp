//! Joints through QymCAD 0.2's joint tool requests: a new joint on two connectors made for it with its limits and
//! drive (`qymcad-assembly/src/all/joint/change.rs:169`, `made`), a slot's drive set or let go and its limits set or
//! taken off as typed values (`ValueOp::SetValue`, `ValueOp::ClearValue`), a joint deleted with its connectors.
//! Positions, readings and limits reached are what the app's solve gives; nothing is solved here.

use crate::assembly::{AnchorPick, AssemblyJointKind, JointAnchor, JointCreate, JointMode, JointRef, JointSlot, LimitEdit};
use crate::error::{Error, Result};
use crate::mechanism::{free_slots, joint_key, kind_name, slot_name, wire};
use crate::session::Session;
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
    as_built_hold, slot_frees, slot_motion, AnchorAsk, AssemblyOp, ConnectorPick, DerivedFacts, NewConnector, NewJoint, OpRequest,
    SetValue, ValueOp, WorldFrames,
};
use qymcad_rebuild::BodyKey;
use serde_json::{json, Value};

/// A resolved anchor: the Part it stands in, what it stands on, and its frame in the world as last built.
struct Anchored {
    owner: NativeId<ComponentRec>,
    anchor: ConnectorAnchor,
    frame: Frame3,
}

impl Anchored {
    fn pick(&self) -> ConnectorPick {
        ConnectorPick::New(NewConnector {
            owner: self.owner,
            anchor: self.anchor.clone(),
            point: AttachPoint::Middle,
            facing: ConnectorFacing::AsAnchor,
            secondary: SecondaryAxis::Derived,
            life: ConnectorLife::OfJoint,
        })
    }
}

/// The F-158 rule of the 0.1.1 server, kept: a turn reads in (-180, 180], so a drive or a bound outside never matches
/// its reading.
fn angle_in_range(joint: &str, what: &str, value: f64) -> Result<()> {
    if value > -180.0 && value <= 180.0 {
        return Ok(());
    }
    Err(Error::Assembly(format!(
        "{joint} angle {what} {value} is outside (-180, 180] degrees: the reading of a turn lies in (-180, 180], so it would disagree (F-158); nothing was changed"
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
        let b = self.anchored(&o.b, o.kind)?;
        if a.owner == b.owner {
            return Err(Error::Assembly(format!(
                "joint_create requires anchors in two different parts; both bodies belong to part {}",
                a.owner.raw()
            )));
        }
        let slide = match o.axis {
            Some(base) => self.slide_axis(&a, base)?,
            None => qymcad_doc::slide_default(),
        };
        let hold = match o.mode {
            JointMode::Align => JointHold::Align,
            JointMode::AsBuilt => {
                if kind == JointKind::Revolute {
                    collinear(&a.frame, &b.frame)?;
                }
                as_built_hold(WorldFrames { first: a.frame.placement(), second: b.frame.placement() })
                    .ok_or_else(|| Error::Assembly("the anchors' arrangement is not finite; nothing was changed".into()))?
            }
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
            if let Some(Num::Value(v)) = &o.angle {
                angle_in_range("joint", "drive", *v)?;
            }
            for bound in o.limits.iter().flat_map(|l| [&l.min, &l.max]).flatten() {
                angle_in_range("joint", "limit", self.eval_num(bound)?)?;
            }
        }
        Ok(())
    }

    /// The anchor of one end: a planar face (Rigid, Slider) or a straight edge (Revolute) of a current body.
    fn anchored(&mut self, anchor: &JointAnchor, kind: AssemblyJointKind) -> Result<Anchored> {
        let key = self.body_key(anchor.body)?;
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
        let (mut reference, ids, _) = self.selection(key, element, sel)?;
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
        Ok(Anchored { owner, anchor, frame })
    }

    /// The axis of A's connector frame a slider travels along: the one along the base-plane normal of A's Part
    /// (XY +Z, XZ -Y, YZ +X). QymCAD 0.2 slides along an axis of the connector frame (`JointRec::slide`); its sign is
    /// that axis's, reported as `signed_world_axis`.
    fn slide_axis(&self, a: &Anchored, base: BaseName) -> Result<Axis3> {
        let local = match base {
            BaseName::XY => Vec3 { x: 0.0, y: 0.0, z: 1.0 },
            BaseName::XZ => Vec3 { x: 0.0, y: -1.0, z: 0.0 },
            BaseName::YZ => Vec3 { x: 1.0, y: 0.0, z: 0.0 },
        };
        let read = self.native.read();
        let doc = read.doc();
        let world = qymcad_doc::component_world(&doc, a.owner, read.derived().assembly()).unwrap_or(qymcad_math::Placement::IDENTITY);
        let want = world.direction(local);
        [Axis3::Z, Axis3::X, Axis3::Y]
            .into_iter()
            .find(|axis| (axis_of(&a.frame, *axis).dot(want).abs() - 1.0).abs() < 1e-9)
            .ok_or_else(|| {
                Error::Assembly(format!(
                    "slider travel along the {base:?} normal is not an axis of anchor A's connector frame; QymCAD 0.2 slides along the face normal or an in-face axis of the connector; nothing was changed"
                ))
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
                None => {
                    s.keep_reached_pose(&record)?;
                    s.clear_joint_value(id, native, SlotRole::Drive)?;
                }
            }
            Ok(result(s, true))
        })
    }

    /// The pose a drive reached written as the moving Part's placement before the drive goes, as the app writes the
    /// poses a drag reached (`AssemblyOp::Pull`): with no drive the solve starts from the stored placement, so the Part
    /// would go back to where it was placed.
    fn keep_reached_pose(&mut self, joint: &JointRec) -> Result<()> {
        let (part, placement) = {
            let read = self.native.read();
            let doc = read.doc();
            let Some(part) = doc.connector(joint.second).map(|c| c.owner) else { return Ok(()) };
            let Some(record) = doc.components().get(part) else { return Ok(()) };
            if record.grounding == qymcad_doc::Grounding::Grounded {
                return Ok(());
            }
            let reached = qymcad_doc::Placements::placement_of(read.derived().assembly(), record);
            if reached.same_as(record.placement, qymcad_math::Length::mm(1e-9)) {
                return Ok(());
            }
            (part, reached)
        };
        self.assembly_run(&OpRequest::Assembly(AssemblyOp::Place(qymcad_ops::PlaceComponent { component: part, placement }))).map(drop)
    }

    /// The Limits section of the joint box: each bound kept, taken off (value and formula, `ValueOp::ClearValue`), or
    /// set as a number or a formula. A limit narrowed under the drive holds the joint at the limit, reported as clamped.
    pub fn joint_limits(&mut self, joint: &JointRef, slot: Option<JointSlot>, min: &LimitEdit, max: &LimitEdit) -> Result<Value> {
        let record = self.joint_record(joint)?;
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

    /// The joint deleted with the connectors made for it (`AssemblyOp::DeleteJoint`); Parts keep where they stand.
    pub fn joint_delete(&mut self, joint: &JointRef) -> Result<Value> {
        let record = self.joint_record(joint)?;
        let connectors = |s: &Session| -> Vec<u64> { s.native.read().doc().connectors().iter().map(|c| c.id.raw()).collect() };
        let before = connectors(self);
        self.edit_group("joint_delete", json!({"joint": record.id.raw()}), |s| {
            s.assembly_run(&OpRequest::Assembly(AssemblyOp::DeleteJoint(record.id)))?;
            let after = connectors(s);
            let removed: Vec<_> = before.iter().filter(|c| !after.contains(c)).collect();
            Ok(json!({"removed_joint": record.id.raw(), "removed_connectors": removed, "placements": s.placements(),
                "diagnostics": s.mechanism_health(), "changed": true}))
        })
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
