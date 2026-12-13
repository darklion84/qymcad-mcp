//! What the server reads of a QymCAD 0.2 mechanism: Parts and their placements, joints with their drives, readings and
//! limits, and the health the last solve left. Nothing here solves: placements and readings are the app's derived
//! assembly (`qymcad_rebuild::AssemblyDerived`), the state of a joint is `DerivedFacts::rule_state`
//! (`qymcad-rebuild/src/holding.rs:84`), a limit reached is `qymcad_ops::limits_reached`.

use crate::session::{words, Session};
use crate::topology::TopoId;
use crate::BodyId;
use qymcad_doc::{
    AnyId, Axis3, ComponentKind, ComponentRec, ConnectorAnchor, ConnectorRec, Id as NativeId, JointHold, JointKind, JointRec,
    JointSlot as NativeSlot, JointValue, Placements, RelationMotion, RelationSlot, SideFacing, SideRoll, SlotRole, ValueInput, ValueKey,
};
use qymcad_math::{Placement, Vec3};
use qymcad_ops::{
    limits_reached, reading_in_units, side_in_effect, slot_axis, slot_frees, slot_holds, slot_motion, DerivedFacts, JointEnd, RuleState,
};
use qymcad_phrase::Said;
use qymcad_rebuild::BodyKey;
use serde_json::{json, Value};

/// Readings and drives on the wire: the solver's residual is far below a micrometre.
pub(crate) fn wire(value: f64) -> f64 {
    let rounded = (value * 1e6).round() / 1e6;
    if rounded == 0.0 {
        0.0
    } else {
        rounded
    }
}

/// The 0.1.1 wire places of a joint's slots, kept on 0.2: `[angle, offset, offset2]` - a turn at 0, travels at 1
/// and 2. A kind with more turns than one (outside this server's kinds) keeps the 0.2 slot order.
pub(crate) fn wire_slots(kind: JointKind) -> [Option<NativeSlot>; 3] {
    let mut out = [None; 3];
    let held: Vec<_> = NativeSlot::ALL.into_iter().filter(|slot| slot_holds(kind, *slot)).collect();
    for slot in &held {
        let place = match slot_motion(kind, *slot) {
            Some(RelationMotion::Turn) if out[0].is_none() => 0,
            Some(RelationMotion::Travel) if out[1].is_none() => 1,
            Some(RelationMotion::Travel) if out[2].is_none() => 2,
            _ => return NativeSlot::ALL.map(|s| held.contains(&s).then_some(s)),
        };
        out[place] = Some(*slot);
    }
    out
}

/// The name of a joint's free slot on the wire: `angle` for a turn, `offset` for a travel.
pub(crate) fn slot_name(kind: JointKind, slot: NativeSlot) -> &'static str {
    match slot_motion(kind, slot) {
        Some(RelationMotion::Turn) => "angle",
        _ => "offset",
    }
}

pub(crate) fn kind_name(kind: JointKind) -> &'static str {
    match kind {
        JointKind::Rigid => "rigid",
        JointKind::Revolute => "revolute",
        JointKind::Slider => "slider",
        JointKind::Cylindrical => "cylindrical",
        JointKind::Planar => "planar",
        JointKind::Ball => "ball",
        JointKind::PinSlot => "pin_slot",
        JointKind::Parallel => "parallel",
    }
}

pub(crate) fn joint_key(joint: NativeId<JointRec>, slot: NativeSlot, role: SlotRole) -> ValueKey {
    ValueKey::Joint(JointValue { joint, slot, role })
}

/// The free slots of a joint: what a drive moves and a limit bounds.
pub(crate) fn free_slots(kind: JointKind) -> Vec<NativeSlot> {
    NativeSlot::ALL.into_iter().filter(|slot| slot_frees(kind, *slot)).collect()
}

/// The world direction a slot moves the second end along or turns it about for a rising value: the axis of the frame
/// the solve measures the slot in. That is the first end's frame laid by the joint's side for an aligned joint (the
/// app's drag handle, `qymcad-ops/src/assembly/dragged.rs:237-258`), and the first frame carried by the arrangement
/// held for a joint held as built (`qymcad-rebuild/src/assembly.rs:585`), which the handle does not apply.
fn slot_direction(facts: &dyn DerivedFacts, joint: &JointRec, slot: NativeSlot) -> Option<Vec3> {
    let found = slot_axis(joint.kind, joint.slide, slot)?;
    let unit = match found.axis {
        Axis3::X => Vec3 { x: 1.0, y: 0.0, z: 0.0 },
        Axis3::Y => Vec3 { x: 0.0, y: 1.0, z: 0.0 },
        Axis3::Z => Vec3 { x: 0.0, y: 0.0, z: 1.0 },
    };
    if found.of == JointEnd::Second {
        return Some(facts.connector_frame(joint.second)?.placement().direction(unit));
    }
    let first = facts.connector_frame(joint.first)?.placement();
    if let JointHold::AsBuilt { relative } = joint.hold {
        return Some(relative.then(first).direction(unit));
    }
    let side = side_in_effect(joint, facts);
    let facing = side.facing == SideFacing::Turned;
    let roll = side.roll == SideRoll::HalfTurn;
    let sign = match found.axis {
        Axis3::X => {
            if roll {
                -1.0
            } else {
                1.0
            }
        }
        Axis3::Y => {
            if facing == roll {
                1.0
            } else {
                -1.0
            }
        }
        Axis3::Z => {
            if facing {
                -1.0
            } else {
                1.0
            }
        }
    };
    Some(first.direction(unit) * sign)
}

impl Session {
    /// Every component's parent-local and world placement as the last solve left them.
    pub(crate) fn placements(&self) -> Vec<Value> {
        let read = self.native.read();
        let doc = read.doc();
        let poses = read.derived().assembly();
        doc.components()
            .store()
            .iter()
            .map(|c| {
                let world = qymcad_doc::component_world(&doc, c.id, poses).unwrap_or(Placement::IDENTITY);
                json!({"id": c.id.raw(), "local_transform": poses.placement_of(c).rows().values, "world_transform": world.rows().values})
            })
            .collect()
    }

    /// A Part with its placement, grounding and the bodies it owns.
    pub(crate) fn part_result(&self, id: NativeId<ComponentRec>, changed: bool) -> Value {
        let (local, world, grounded) = {
            let read = self.native.read();
            let doc = read.doc();
            let poses = read.derived().assembly();
            let record = doc.components().get(id);
            let local = record.map_or(Placement::IDENTITY, |c| poses.placement_of(c));
            let world = qymcad_doc::component_world(&doc, id, poses).unwrap_or(Placement::IDENTITY);
            (local, world, record.is_some_and(|c| c.grounding == qymcad_doc::Grounding::Grounded))
        };
        let bodies: Vec<_> = self.result_bodies().into_iter().filter(|b| b.owner_part == Some(id.raw())).collect();
        let metrics: Vec<_> = bodies
            .iter()
            .map(|b| json!({"body": b.body_id(), "volume_mm3": b.volume, "sheet": b.sheet, "area_mm2": b.area, "bbox_local": b.bbox_local}))
            .collect();
        json!({
            "part": self.part_head(id), "grounded": grounded,
            "local_transform": local.rows().values, "world_transform": world.rows().values,
            "local_metrics": metrics, "affected_bodies": bodies.iter().map(crate::BodyInfo::body_id).collect::<Vec<_>>(),
            "placements": self.placements(), "diagnostics": self.mechanism_health(), "changed": changed,
        })
    }

    /// The mechanism report of rebuild results: `null` for a document without joints, mates or relations.
    pub(crate) fn assembly_report(&self) -> Value {
        let read = self.native.read();
        let doc = read.doc();
        if doc.joints().is_empty() && doc.mates().is_empty() && doc.relations().is_empty() {
            return Value::Null;
        }
        self.mechanism_health()
    }

    /// Faults, conflicts, limits reached and drives a limit holds, for every joint; nothing refused here.
    pub(crate) fn mechanism_health(&self) -> Value {
        let read = self.native.read();
        let doc = read.doc();
        let facts = read.facts();
        let evaluation = &read.head().evaluation;
        let (mut faults, mut faulty, mut violated, mut limit_faults, mut at_limit, mut clamped) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for joint in doc.joints().iter() {
            let id = joint.id.raw();
            match facts.rule_state(AnyId::Joint(joint.id)) {
                RuleState::Fault(refusal) => {
                    faulty.push(id);
                    faults.push(json!({"joint": id, "message": words().say(&refusal.phrase())}));
                }
                RuleState::Conflict => violated.push(id),
                RuleState::Holds | RuleState::NotDerived => {}
            }
            if evaluation.faults().keys().any(|key| matches!(key, ValueKey::Joint(v) if v.joint == joint.id)) {
                limit_faults.push(id);
            }
            at_limit.extend(self.at_limit(joint));
            clamped.extend(self.clamp_of(joint));
        }
        let others: Vec<_> = read
            .derived()
            .assembly()
            .faults
            .iter()
            .filter(|f| !matches!(f.at, AnyId::Joint(_)) && doc.holds(f.at))
            .map(|f| json!({"at": qymcad_doc::raw_of(f.at), "message": words().say(&f.refusal.phrase())}))
            .collect();
        let healthy = faulty.is_empty() && violated.is_empty() && limit_faults.is_empty() && others.is_empty();
        json!({
            "healthy": healthy, "joint_faults": faults, "faulty_joints": faulty, "violated_joints": violated,
            "conflict": !violated.is_empty(), "solve_errors": others, "limit_faults": limit_faults,
            "at_limit": at_limit, "clamped": clamped,
        })
    }

    /// `{joint, slot}` for every free slot of the joint standing at one of its limits.
    fn at_limit(&self, joint: &JointRec) -> Vec<Value> {
        let read = self.native.read();
        let facts = read.facts();
        let mut slots: Vec<_> = limits_reached(&read.head().evaluation, &facts, joint).into_iter().map(|r| r.slot).collect();
        slots.dedup();
        slots.into_iter().map(|slot| json!({"joint": joint.id.raw(), "slot": slot_name(joint.kind, slot)})).collect()
    }

    /// A drive a limit holds: the number the drive asks against the reading the solve reached on the limit. A plain
    /// number past a limit is refused by QymCAD 0.2 (`qymcad-ops/src/value_ops.rs:184`); a formula, or a limit
    /// narrowed under a drive, is held there.
    pub(crate) fn clamp_of(&self, joint: &JointRec) -> Option<Value> {
        let read = self.native.read();
        let facts = read.facts();
        let evaluation = &read.head().evaluation;
        let reached = limits_reached(evaluation, &facts, joint);
        let slots = wire_slots(joint.kind);
        reached.iter().find_map(|r| {
            joint.slots.get(r.slot).drive.as_ref()?;
            let requested = evaluation.number(&joint_key(joint.id, r.slot, SlotRole::Drive)).ok()?;
            let applied = reading_in_units(&facts, joint.kind, RelationSlot { joint: joint.id, slot: r.slot })?;
            let place = slots.iter().position(|s| *s == Some(r.slot))?;
            ((requested - applied).abs() > 1e-6)
                .then(|| json!({"joint": joint.id.raw(), "slot": place, "requested": wire(requested), "applied": wire(applied)}))
        })
    }

    /// The joint as `assembly_info` lists it.
    pub(crate) fn joint_info(&self, id: NativeId<JointRec>) -> Value {
        let read = self.native.read();
        let doc = read.doc();
        let Some(joint) = doc.joint(id).cloned() else { return Value::Null };
        let facts = read.facts();
        let evaluation = &read.head().evaluation;
        let slots = wire_slots(joint.kind);
        let number = |slot: Option<NativeSlot>, role| {
            let slot = slot?;
            let rec = joint.slots.get(slot);
            let given = match role {
                SlotRole::Drive => rec.drive.as_ref(),
                SlotRole::LimitMin => rec.limits.min.as_ref(),
                SlotRole::LimitMax => rec.limits.max.as_ref(),
            };
            given?;
            evaluation.number(&joint_key(id, slot, role)).ok().map(wire)
        };
        let formula = |slot: NativeSlot, role| {
            let rec = joint.slots.get(slot);
            let given = match role {
                SlotRole::Drive => rec.drive.as_ref(),
                SlotRole::LimitMin => rec.limits.min.as_ref(),
                SlotRole::LimitMax => rec.limits.max.as_ref(),
            }?;
            match given.input() {
                ValueInput::Formula(f) if f.as_literal().is_none() => Some(f.text().to_string()),
                _ => None,
            }
        };
        let free = free_slots(joint.kind);
        let mut expressions = serde_json::Map::new();
        let mut limit_formulas = serde_json::Map::new();
        for slot in slots.iter().flatten() {
            if let Some(text) = formula(*slot, SlotRole::Drive) {
                expressions.insert(slot_name(joint.kind, *slot).into(), json!(text));
            }
        }
        if let Some(slot) = free.first() {
            for (key, role) in [("min", SlotRole::LimitMin), ("max", SlotRole::LimitMax)] {
                if let Some(text) = formula(*slot, role) {
                    limit_formulas.insert(key.into(), json!(text));
                }
            }
        }
        let read_of = |slot: Option<NativeSlot>| {
            slot.and_then(|slot| reading_in_units(&facts, joint.kind, RelationSlot { joint: id, slot })).map(wire)
        };
        let state = match facts.rule_state(AnyId::Joint(id)) {
            RuleState::Holds => "holds".to_string(),
            RuleState::Conflict => "conflict".to_string(),
            RuleState::NotDerived => "not_derived".to_string(),
            RuleState::Fault(refusal) => format!("fault: {}", words().say(&refusal.phrase())),
        };
        let axis = free.first().and_then(|slot| slot_direction(&facts, &joint, *slot)).map(|v| [v.x, v.y, v.z].map(wire));
        json!({
            "id": id.raw(),
            "name": words().name(&qymcad_doc::display_name(&doc, AnyId::Joint(id))),
            "kind": kind_name(joint.kind),
            "free_slots": free.iter().map(|s| slot_name(joint.kind, *s)).collect::<Vec<_>>(),
            "a": self.connector_info(joint.first), "b": self.connector_info(joint.second),
            "mode": if matches!(joint.hold, JointHold::Align) { "align" } else { "as_built" },
            "drive": slots.map(|s| number(s, SlotRole::Drive)),
            "read": slots.map(read_of),
            "expressions": expressions,
            "limit_min": slots.map(|s| s.filter(|s| free.contains(s)).and_then(|s| number(Some(s), SlotRole::LimitMin))),
            "limit_max": slots.map(|s| s.filter(|s| free.contains(s)).and_then(|s| number(Some(s), SlotRole::LimitMax))),
            "limit_formulas": limit_formulas,
            "dormant_limit_formulas": {},
            "at_limit": self.at_limit(&joint),
            "signed_world_axis": axis,
            "state": state,
        })
    }

    /// A connector: its Part, what it stands on and the face or edge it resolves to now.
    fn connector_info(&self, id: NativeId<ConnectorRec>) -> Value {
        let read = self.native.read();
        let doc = read.doc();
        let Some(c) = doc.connector(id) else { return Value::Null };
        let (anchor, body, element) = match &c.anchor {
            ConnectorAnchor::FaceCentre { body, face } => ("face", Some(*body), Some(("face", face))),
            ConnectorAnchor::EdgeMiddle { body, edge } => ("edge", Some(*body), Some(("edge", edge))),
            ConnectorAnchor::Vertex { body, edge, .. } => ("vertex", Some(*body), Some(("edge", edge))),
            ConnectorAnchor::Origin => ("origin", None, None),
            ConnectorAnchor::BasePlane(_) => ("base_plane", None, None),
        };
        let mut out = json!({"connector": id.raw(), "owner_part": c.owner.raw(), "anchor": anchor,
            "body": body.map(|b| BodyId::from(BodyKey::from(b)))});
        if let (Some(body), Some((key, topo))) = (body, element) {
            let ids = read.derived().resolve(topo, BodyKey::from(body)).ok().unwrap_or_default();
            out[key] = json!(ids.into_iter().map(TopoId::from).collect::<Vec<_>>());
        }
        out
    }

    /// The root tree, the Part worked in, Parts with clone links, connectors and joints, and the mechanism's health.
    pub fn assembly_info(&self) -> Value {
        let info = self.info();
        let read = self.native.read();
        let doc = read.doc();
        let connectors: Vec<_> = doc.connectors().iter().map(|c| c.id).collect();
        let joints: Vec<_> = doc.joints().iter().map(|j| j.id).collect();
        let root = doc.root().raw();
        let unsupported = json!({
            "mates": doc.mates().iter().map(|m| m.id.raw()).collect::<Vec<_>>(),
            "relations": doc.relations().iter().map(|r| r.id.raw()).collect::<Vec<_>>(),
            "nested_assemblies": doc.components().store().iter()
                .filter(|c| c.kind == ComponentKind::Assembly && c.parent.is_some()).map(|c| c.id.raw()).collect::<Vec<_>>(),
        });
        let diagnostics = self.mechanism_health();
        let mut out = json!({
            "root": root,
            "active_component": info.active_component,
            "components": info.components,
            "parts": info.components.iter().filter(|c| c.kind == "part").collect::<Vec<_>>(),
            "connectors": connectors.into_iter().map(|c| self.connector_info(c)).collect::<Vec<_>>(),
            "joints": joints.into_iter().map(|j| self.joint_info(j)).collect::<Vec<_>>(),
            "unsupported": unsupported,
            "placements": self.placements(),
            "healthy": diagnostics["healthy"],
        });
        for key in ["joint_faults", "faulty_joints", "violated_joints", "conflict", "solve_errors", "limit_faults", "clamped"] {
            out[key] = diagnostics[key].clone();
        }
        out["diagnostics"] = diagnostics;
        out
    }
}
