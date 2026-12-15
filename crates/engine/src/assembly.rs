//! Native root-child Parts: made, entered, placed and grounded through QymCAD 0.2's assembly requests.

use crate::error::Error;
use crate::error::Result;
use crate::session::{words, Session};
use crate::sketch::BaseName;
use crate::topology::Sel;
use crate::value::Num;
use crate::Id;
use qymcad_doc::{AnyId, ComponentRec, Grounding, Id as NativeId, ItemRef, Name};
use qymcad_math::{Angle, Length, Placement, Rotation3, Vec3};
use qymcad_ops::{AssemblyOp, ContextPath, NewComponent, OpRequest, PlaceComponent, SetGrounding};
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;
use serde_json::{json, Value};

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
    pub body: crate::BodyId,
    pub pick: AnchorPick,
}

impl JointAnchor {
    pub fn face(body: crate::BodyId, sel: Sel) -> Self {
        Self { body, pick: AnchorPick::Face(sel) }
    }

    pub fn edge(body: crate::BodyId, sel: Sel) -> Self {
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

impl Session {
    /// The app's New Part (`qymcad-assembly/src/acts.rs:57`, `AfterMade::Entered`): a Part at the origin of the root,
    /// entered at once, then named through the app's rename door (`qymcad_ops::rename_item_request`).
    pub fn part_new(&mut self, name: &str) -> Result<Value> {
        let name = part_name(name)?;
        self.edit_group("part_new", json!({"name": name}), |s| {
            let root = s.native.read().doc().root();
            let made = s.run(&OpRequest::Assembly(AssemblyOp::NewPart(NewComponent { parent: root, placement: Placement::IDENTITY })))?;
            let part = made_component(&made)?;
            s.name_component(part, name)?;
            s.work_in(&ContextPath::through(vec![part]));
            Ok(json!({"part": s.part_head(part), "active_component": part.raw(), "changed": true}))
        })
    }

    /// The Part worked in, or the root: QymCAD 0.2 keeps it in the session, so a selection is never an undo step
    /// (`qymcad-session/src/session/context.rs:72`).
    pub fn part_select(&mut self, part: &PartRef) -> Result<Value> {
        let id = self.component(self.resolve_part(part)?)?;
        let (previous, path, kind) = {
            let read = self.native.read();
            let doc = read.doc();
            let root = id == doc.root();
            let path = if root { ContextPath::root() } else { ContextPath::to_component(doc, id) };
            (read.context().active().map(NativeId::raw), path, if root { "assembly" } else { "part" })
        };
        let changed = self.native.read().context() != &path;
        if changed {
            self.work_in(&path);
        }
        let active = self.native.read().context().active().map(NativeId::raw);
        Ok(json!({"previous_component": previous, "active_component": active, "context_kind": kind, "changed": changed}))
    }

    /// The app's typed placement of a component in its parent (`AssemblyOp::Place`).
    pub fn part_place(&mut self, part: &PartRef, translation_mm: [f64; 3], rotation: Option<&PartRotation>) -> Result<Value> {
        let id = self.root_child(part)?;
        let record = self.component_record(id)?;
        if record.grounding == Grounding::Grounded || self.part_jointed(id) {
            return Err(Error::Assembly(format!(
                "part_place requires a free, ungrounded part; part {} is grounded or constrained; use joint_set",
                id.raw()
            )));
        }
        if self.native.read().doc().comp_patterns().iter().any(|pattern| pattern.copies.contains(&id)) {
            return Err(Error::Assembly(format!(
                "part {} is a copy a pattern of components lays: QymCAD 0.2 places it from the pattern and ignores a placement of its own; part_place refused, the document is unchanged; move the pattern's source or change the pattern in the app",
                id.raw()
            )));
        }
        let placement = placement_of(translation_mm, rotation)?;
        if record.placement.same_as(placement, Length::mm(1e-12)) {
            return Ok(self.part_result(id, false));
        }
        let args = json!({"part": part, "translation_mm": translation_mm, "rotation": rotation});
        let waiting = self.projections_of_part_elsewhere(id);
        self.edit_group("part_place", args, |s| {
            s.assembly_run(&OpRequest::Assembly(AssemblyOp::Place(PlaceComponent { component: id, placement })))?;
            s.check_placed(id, placement)?;
            let mut result = s.part_result(id, true);
            if !waiting.is_empty() {
                // F-109: QymCAD 0.2 carries a projection through the Parts' placements when its source rebuilds, not
                // when the source Part is only placed again.
                let name = s.part_head(id)["name"].as_str().unwrap_or_default().to_owned();
                result["warnings"] = json!([format!(
                    "the projected curves of {} keep the place they had until Part {name} rebuilds (QymCAD 0.2 carries a projection from another Part through the placements when its source rebuilds, not when the source Part is placed again); an edit of a parameter or feature of Part {name} lays them again",
                    waiting.join(", ")
                )]);
            }
            Ok(result)
        })
    }

    /// R5-11: the pose the solve reached is the one asked; a Part some other record places (a pattern of components in
    /// a file made in the app) keeps the pose it lays, and the call is refused rather than reported as a move.
    fn check_placed(&self, id: NativeId<ComponentRec>, placement: Placement) -> Result<()> {
        let read = self.native.read();
        let doc = read.doc();
        use qymcad_doc::Placements;
        let reached = doc.components().get(id).map(|c| read.derived().assembly().placement_of(c));
        if reached.is_some_and(|reached| reached.same_as(placement, Length::mm(1e-9))) {
            return Ok(());
        }
        Err(Error::Assembly(format!(
            "part {} did not reach the placement asked: QymCAD 0.2 lays it from another record (a pattern of components or the like); part_place refused, the document is unchanged",
            id.raw()
        )))
    }

    /// The sketches of other Parts with an associative projection from a body of Part `id`: "name (sketch id)".
    fn projections_of_part_elsewhere(&self, id: NativeId<ComponentRec>) -> Vec<String> {
        let read = self.native.read();
        let doc = read.doc();
        doc.timeline()
            .in_order()
            .filter(|node| node.part != id)
            .filter_map(|node| match node.kind {
                qymcad_doc::FeatureKind::Sketch(sketch) => Some((node, doc.sketch(sketch)?)),
                _ => None,
            })
            .filter(|(_, sketch)| {
                sketch.projections.iter().any(|projection| {
                    let body = match projection.source {
                        qymcad_doc::ProjectionSource::Edge { body, .. } | qymcad_doc::ProjectionSource::Face { body, .. } => body,
                    };
                    projection.follow == qymcad_doc::ProjectionFollow::Associative
                        && doc.node(body.node).is_some_and(|source| source.part == id)
                })
            })
            .map(|(node, _)| format!("{} ({})", self.native_node_name(node.id), node.id.raw()))
            .collect()
    }

    /// The app's ground switch (`AssemblyOp::Ground`): any Part may be fixed or freed (`qymcad-ops/src/assembly/tree.rs:390`).
    pub fn ground(&mut self, part: &PartRef, grounded: bool) -> Result<Value> {
        let id = self.root_child(part)?;
        let grounding = if grounded { Grounding::Grounded } else { Grounding::Free };
        if self.component_record(id)?.grounding == grounding {
            return Ok(self.part_result(id, false));
        }
        self.edit_group("ground", json!({"part": part, "grounded": grounded}), |s| {
            s.assembly_run(&OpRequest::Assembly(AssemblyOp::Ground(SetGrounding { component: id, grounding })))?;
            Ok(s.part_result(id, true))
        })
    }

    /// A component of the document by raw id.
    pub(crate) fn component(&self, raw: Id) -> Result<NativeId<ComponentRec>> {
        let read = self.native.read();
        let doc = read.doc();
        let found = doc.components().store().iter().find(|c| c.id.raw() == raw).map(|c| c.id);
        found.ok_or_else(|| Error::Assembly(format!("no part with id {raw}")))
    }

    pub(crate) fn component_record(&self, id: NativeId<ComponentRec>) -> Result<ComponentRec> {
        let read = self.native.read();
        let doc = read.doc();
        let found = doc.components().get(id).cloned();
        found.ok_or_else(|| Error::Assembly(format!("no part with id {}", id.raw())))
    }

    /// A Part standing directly in the root, as every Part this server makes does.
    pub(crate) fn root_child(&self, part: &PartRef) -> Result<NativeId<ComponentRec>> {
        let id = self.component(self.resolve_part(part)?)?;
        let read = self.native.read();
        let doc = read.doc();
        if id == doc.root() {
            return Err(Error::Assembly("the root assembly is not a Part; name a root-child Part".into()));
        }
        if doc.components().get(id).and_then(|c| c.parent) != Some(doc.root()) {
            return Err(Error::Assembly(format!("part {} is nested; only root-child Parts are supported", id.raw())));
        }
        Ok(id)
    }

    /// Whether a joint holds the Part at one of its ends.
    pub(crate) fn part_jointed(&self, part: NativeId<ComponentRec>) -> bool {
        let read = self.native.read();
        let doc = read.doc();
        let owner = |c| doc.connector(c).map(|c: &qymcad_doc::ConnectorRec| c.owner);
        doc.joints().iter().any(|j| owner(j.first) == Some(part) || owner(j.second) == Some(part))
    }

    /// A component named through the app's rename door, which refuses a name a sibling shows.
    pub(crate) fn name_component(&mut self, id: NativeId<ComponentRec>, name: &str) -> Result<()> {
        let request = {
            let read = self.native.read();
            let item = ItemRef::Record(AnyId::Component(id));
            qymcad_ops::rename_item_request(read.doc(), item, Name::Given(name.into()), &|shown| words().name(shown))
                .ok_or_else(|| Error::Internal("QymCAD offers no rename of a Part".into()))?
        };
        self.run(&request).map(drop)
    }

    /// An assembly request run at the root, where QymCAD 0.2 makes, changes and deletes joints
    /// (`qymcad-ops/src/assembly/joints.rs:11`); the Part worked in is entered again after it.
    pub(crate) fn assembly_run(&mut self, request: &OpRequest) -> Result<Vec<AnyId>> {
        let context = self.native.read().context().clone();
        self.work_in(&ContextPath::root());
        let result = self.run(request);
        self.work_in(&context);
        result
    }

    /// `{id, name, parent}` of a component.
    pub(crate) fn part_head(&self, id: NativeId<ComponentRec>) -> Value {
        let read = self.native.read();
        let doc = read.doc();
        let parent = doc.components().get(id).and_then(|c| c.parent).map(NativeId::raw);
        json!({"id": id.raw(), "name": words().name(&qymcad_doc::display_name(&doc, AnyId::Component(id))), "parent": parent})
    }

    /// A joint by id, or by its unique stored or shown name.
    pub fn resolve_joint(&self, joint: &JointRef) -> Result<Id> {
        let read = self.native.read();
        let doc = read.doc();
        match joint {
            JointRef::Id(id) => doc
                .joints()
                .iter()
                .any(|j| j.id.raw() == *id)
                .then_some(*id)
                .ok_or_else(|| Error::Assembly(format!("no joint with id {id}"))),
            JointRef::Name(name) => {
                if let Ok(id) = name.trim().parse::<Id>() {
                    return self.resolve_joint(&JointRef::Id(id));
                }
                let shown = |j: &qymcad_doc::JointRec| {
                    crate::session::words().name(&qymcad_doc::display_name(&doc, qymcad_doc::AnyId::Joint(j.id)))
                };
                let mut ids: Vec<Id> = doc.joints().iter().filter(|j| shown(j) == name.trim()).map(|j| j.id.raw()).collect();
                ids.sort_unstable();
                match ids.as_slice() {
                    [id] => Ok(*id),
                    [] => Err(Error::Assembly(format!("no joint named '{name}'"))),
                    _ => Err(Error::Assembly(format!("several joints are named '{name}' ({ids:?}); use the joint id"))),
                }
            }
        }
    }

    /// A Part by id, by its unique shown name, or the root.
    pub fn resolve_part(&self, part: &PartRef) -> Result<Id> {
        let read = self.native.read();
        let doc = read.doc();
        let components = doc.components();
        let id = match part {
            PartRef::Root { root: true } => return Ok(components.root().raw()),
            PartRef::Root { root: false } => return Err(Error::Assembly("part root selector must be true".into())),
            PartRef::Id(id) => *id,
            PartRef::Name(name) => {
                if let Ok(id) = name.trim().parse::<Id>() {
                    return self.resolve_part(&PartRef::Id(id));
                }
                let shown = |c: &qymcad_doc::ComponentRec| {
                    crate::session::words().name(&qymcad_doc::display_name(&doc, qymcad_doc::AnyId::Component(c.id)))
                };
                let mut found: Vec<Id> = components
                    .store()
                    .iter()
                    .filter(|c| c.kind == qymcad_doc::ComponentKind::Part && shown(c) == name.trim())
                    .map(|c| c.id.raw())
                    .collect();
                found.sort_unstable();
                match found.as_slice() {
                    [id] => *id,
                    [] => return Err(Error::Assembly(format!("no part named '{name}'"))),
                    _ => return Err(Error::Assembly(format!("several parts are named '{name}' ({found:?}); use the part id"))),
                }
            }
        };
        let component =
            components.store().iter().find(|c| c.id.raw() == id).ok_or_else(|| Error::Assembly(format!("no part with id {id}")))?;
        if component.kind != qymcad_doc::ComponentKind::Part {
            return Err(Error::Assembly(format!(
                "component {id} is a nested assembly; nested assembly editing is not supported in package A"
            )));
        }
        Ok(id)
    }
}

/// A Part name as the rename tool takes it.
pub(crate) fn part_name(raw: &str) -> Result<&str> {
    let name = raw.trim();
    if name.is_empty() || raw.chars().any(crate::rename::refused_in_name) {
        return Err(Error::Invalid("part name must be nonempty without control characters or characters that reorder or hide text".into()));
    }
    if name.parse::<Id>().is_ok() {
        return Err(Error::Invalid(format!("part name `{name}` is interpreted as an id; choose a nonnumeric name")));
    }
    Ok(name)
}

/// The component a request made.
pub(crate) fn made_component(made: &[AnyId]) -> Result<NativeId<ComponentRec>> {
    made.iter()
        .find_map(|id| if let AnyId::Component(c) = id { Some(*c) } else { None })
        .ok_or_else(|| Error::Internal("QymCAD made no component".into()))
}

/// The parent-local placement of a translation and an optional axis-angle rotation.
pub(crate) fn placement_of(translation_mm: [f64; 3], rotation: Option<&PartRotation>) -> Result<Placement> {
    if !translation_mm.iter().all(|v| v.is_finite()) {
        return Err(Error::Assembly("part_place translation must be finite".into()));
    }
    let [x, y, z] = translation_mm;
    let rotation = match rotation {
        None => Rotation3::IDENTITY,
        Some(r) => {
            let [ax, ay, az] = r.axis;
            let axis = Vec3 { x: ax, y: ay, z: az }.unit().filter(|_| r.angle_deg.is_finite() && r.axis.iter().all(|v| v.is_finite()));
            let axis = axis.ok_or_else(|| Error::Assembly("part_place rotation axis must be finite and nonzero".into()))?;
            Rotation3::about(axis, Angle::degrees(r.angle_deg))
        }
    };
    Ok(Placement { rotation, shift: Vec3 { x, y, z } })
}
