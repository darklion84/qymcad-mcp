//! `DocInfo`: a compact picture of the whole document for the agent.

use crate::params::ParamInfo;
use crate::session::BodyInfo;
use crate::session::NodeIssue;
use crate::session::Session;
use crate::sketch::SketchInfo;
use crate::Id;
use serde::Serialize;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct NodeInfo {
    pub id: Id,
    pub name: String,
    /// Native owning Part (assemblies can own datum/skeleton nodes in imported files). Omitted, like body
    /// placement fields, in documents without assembly structure.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner_part: Option<Id>,
    /// Feature kind; sketch extrusion booleans expose their operation (`extrude (cut/add/intersect)`).
    pub kind: String,
    pub suppressed: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ComponentInfo {
    pub id: Id,
    pub name: String,
    pub parent: Option<Id>,
    pub kind: &'static str,
    pub local_transform: [f64; 12],
    pub world_transform: [f64; 12],
    pub grounded: bool,
    /// Current body ids owned directly by this component.
    pub bodies: Vec<crate::BodyId>,
    /// The source Part this clone repeats (native PartInstance, ADR 0053).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instance_of: Option<Id>,
    /// The clone Parts that repeat this source Part.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub instances: Vec<Id>,
}

/// Datum points and axes with their resolved geometry, in the part frames they belong to.
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct DatumsInfo {
    pub points: Vec<crate::DatumPointInfo>,
    pub axes: Vec<crate::DatumAxisInfo>,
    /// Rebuild errors of datum nodes.
    pub errors: Vec<NodeIssue>,
}

impl DatumsInfo {
    fn is_empty(&self) -> bool {
        self.points.is_empty() && self.axes.is_empty() && self.errors.is_empty()
    }
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct DocInfo {
    pub qymcad_version: &'static str,
    pub path: Option<String>,
    pub components: Vec<ComponentInfo>,
    pub active_component: Option<Id>,
    /// Native mechanism and its diagnostics, separate from feature regeneration errors.
    pub assembly: serde_json::Value,
    pub params: Vec<ParamInfo>,
    /// Named native sketch, feature and sketch-item drivers with editable selectors and formulas.
    pub named_dimensions: Vec<crate::dimensions::DimensionInfo>,
    pub sketches: Vec<SketchInfo>,
    /// The timeline (the recipe), in build order.
    pub timeline: Vec<NodeInfo>,
    /// Datum points and axes (omitted when there are none).
    #[serde(skip_serializing_if = "DatumsInfo::is_empty")]
    pub datums: DatumsInfo,
    /// Persisted native active-prefix boundary; the inactive timeline remains in the recipe.
    pub rollback: Option<crate::RollbackInfo>,
    pub bodies: Vec<BodyInfo>,
    pub errors: Vec<NodeIssue>,
    pub warnings: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

use crate::error::{Error, Result};
use crate::session::words;
use qymcad_doc::{AnyId, Combine, ComponentKind, FeatureCode, FeatureKind, Grounding, Node, NodeState, Placements, PrimitiveShape};
use qymcad_math::Placement;
use std::collections::BTreeSet;

impl Session {
    /// Snapshot of the authored and derived state of the current document.
    pub fn info(&self) -> DocInfo {
        let read = self.native.read();
        let doc = read.doc();
        let placements = read.derived().assembly();
        let bodies = self.result_bodies();
        let timeline = self.timeline();
        let components = doc
            .components()
            .store()
            .iter()
            .map(|component| ComponentInfo {
                id: component.id.raw(),
                name: words().name(&qymcad_doc::display_name(&doc, AnyId::Component(component.id))),
                parent: component.parent.map(qymcad_doc::Id::raw),
                kind: match component.kind {
                    ComponentKind::Part => "part",
                    ComponentKind::Assembly => "assembly",
                },
                local_transform: placements.placement_of(component).rows().values,
                world_transform: qymcad_doc::component_world(&doc, component.id, placements).unwrap_or(Placement::IDENTITY).rows().values,
                grounded: component.grounding == Grounding::Grounded,
                bodies: bodies.iter().filter(|body| body.owner_part == Some(component.id.raw())).map(BodyInfo::body_id).collect(),
                instance_of: clone_source(&doc, component.id).map(qymcad_doc::Id::raw),
                instances: doc
                    .components()
                    .store()
                    .iter()
                    .filter(|other| clone_source(&doc, other.id) == Some(component.id))
                    .map(|other| other.id.raw())
                    .collect(),
            })
            .collect();
        let crate::Rebuild { errors, warnings, notes, .. } = self.diagnostics();
        let mut datums = DatumsInfo::default();
        for node in doc.timeline().in_order() {
            let id = node.id.raw();
            match node.kind {
                FeatureKind::Point(_) => datums.points.extend(self.datum_point_info(id).ok()),
                FeatureKind::Axis(_) => datums.axes.extend(self.datum_axis_info(id).ok()),
                _ => continue,
            }
            datums.errors.extend(errors.iter().filter(|issue| issue.node == id).cloned());
        }
        DocInfo {
            qymcad_version: crate::QYMCAD_VERSION,
            path: self.path().map(|path| path.display().to_string()),
            components,
            active_component: read.context().active().map(qymcad_doc::Id::raw),
            assembly: self.assembly_report(),
            named_dimensions: self.named_dimensions(),
            sketches: doc
                .timeline()
                .in_order()
                .filter(|node| matches!(node.kind, FeatureKind::Sketch(_)))
                .filter_map(|node| self.sketch_detail(node.id.raw()).ok().map(|detail| detail.summary))
                .collect(),
            datums,
            params: self.params(),
            // 0.2 has a marker per Part: the active Part's, with the Part named.
            rollback: self.rollback_info(),
            timeline,
            bodies,
            errors,
            warnings: warnings.iter().map(ToString::to_string).collect(),
            notes,
        }
    }

    pub fn has_assembly_structure(&self) -> bool {
        let read = self.native.read();
        let doc = read.doc();
        let mut components = doc.components().store().iter().filter(|component| component.id != doc.root());
        components.next().is_some_and(|component| {
            component.kind != ComponentKind::Part
                || qymcad_doc::component_world(&doc, component.id, read.derived().assembly()).ok() != Some(Placement::IDENTITY)
                || components.next().is_some()
        })
    }

    /// The timeline recipe in native build order, independent of body reporting.
    pub fn timeline(&self) -> Vec<NodeInfo> {
        let read = self.native.read();
        let doc = read.doc();
        let with_owner = self.has_assembly_structure();
        doc.timeline()
            .in_order()
            .map(|node| NodeInfo {
                id: node.id.raw(),
                name: self.native_node_name(node.id),
                owner_part: with_owner.then_some(node.part.raw()),
                kind: timeline_kind(&node.kind),
                suppressed: node.state == NodeState::Suppressed,
            })
            .collect()
    }

    pub fn timeline_len(&self) -> usize {
        self.native.read().doc().timeline().len()
    }

    pub fn warnings(&self) -> Vec<String> {
        self.diagnostics().warnings.iter().map(ToString::to_string).collect()
    }

    /// The shown name of a timeline node, or of a Part or a joint a tool made (their ids share the document's counter).
    pub fn node_name(&self, id: Id) -> String {
        let doc = self.native.read().doc();
        if let Some(node) = doc.timeline().nodes().ids().find(|node| node.raw() == id) {
            return self.native_node_name(node);
        }
        let record = doc
            .components()
            .store()
            .iter()
            .find(|c| c.id.raw() == id)
            .map(|c| AnyId::Component(c.id))
            .or_else(|| doc.joints().iter().find(|j| j.id.raw() == id).map(|j| AnyId::Joint(j.id)));
        record.map_or_else(String::new, |record| words().name(&qymcad_doc::display_name(&doc, record)))
    }

    pub(crate) fn native_node_name(&self, id: qymcad_doc::Id<Node>) -> String {
        words().name(&qymcad_doc::display_name(&self.native.read().doc(), AnyId::Node(id)))
    }

    /// Resolve native parameter and body ids and labels, then authored timeline names.
    pub fn resolve(&self, reference: &str) -> Result<Id> {
        let read = self.native.read();
        let doc = read.doc();
        let reference = reference.trim();
        if let Ok(id) = reference.parse::<Id>() {
            if doc.timeline().nodes().ids().any(|node| node.raw() == id)
                || doc.params().ids().any(|param| param.raw() == id)
                || self.find_pattern(id).is_some()
            {
                return Ok(id);
            }
            return Err(Error::NotFound(format!("no object with id {id}")));
        }
        let mut matches: BTreeSet<_> = read
            .derived()
            .bodies()
            .iter()
            .filter(|(key, body)| key.slot.index == 0 && body.consumed_by.is_none() && self.body_name(**key) == reference)
            .map(|(key, _)| key.node.raw())
            .collect();
        if matches.is_empty() {
            matches.extend(doc.timeline().in_order().filter(|node| self.native_node_name(node.id) == reference).map(|node| node.id.raw()));
        }
        matches.extend(
            doc.sketches()
                .iter()
                .filter(|sketch| words().name(&qymcad_doc::display_name(&doc, AnyId::Sketch(sketch.id))) == reference)
                .filter_map(|sketch| self.sketch_node(sketch.id).ok().map(qymcad_doc::Id::raw)),
        );
        matches.extend(self.param_id(reference).map(qymcad_doc::Id::raw));
        match matches.len() {
            0 => Err(Error::NotFound(format!("no object named `{reference}`"))),
            1 => Ok(*matches.first().expect("one matched id")),
            _ => Err(Error::Invalid(format!(
                "several objects are named `{reference}` ({:?}); use the id",
                matches.into_iter().collect::<Vec<_>>()
            ))),
        }
    }
}

/// The Part a clone repeats: its one node repeating another Part's body (`FeatureKind::Instance`,
/// `qymcad-ops/src/assembly/tree.rs:199`).
pub(crate) fn clone_source(
    doc: &qymcad_doc::DocView<'_>,
    part: qymcad_doc::Id<qymcad_doc::ComponentRec>,
) -> Option<qymcad_doc::Id<qymcad_doc::ComponentRec>> {
    match doc.timeline().instance_of(part).map(|node| &node.kind) {
        Some(FeatureKind::Instance(instance)) => Some(instance.source),
        _ => None,
    }
}

pub(crate) fn timeline_kind(kind: &FeatureKind) -> String {
    match kind {
        FeatureKind::Prism(prism) => match prism.combine {
            Combine::NewBody => "extrude",
            Combine::Add(_) => "extrude (add)",
            Combine::Cut(_) => "extrude (cut)",
            Combine::Intersect(_) => "extrude (intersect)",
        }
        .into(),
        FeatureKind::Primitive(primitive) => match primitive.shape {
            PrimitiveShape::Box { .. } => "box3",
            PrimitiveShape::Cylinder { .. } => "cylinder",
            PrimitiveShape::Sphere { .. } => "sphere",
            PrimitiveShape::Cone { .. } => "cone",
            PrimitiveShape::Torus { .. } => "torus",
            PrimitiveShape::Prism { .. } => "prism",
        }
        .into(),
        _ => match kind.code() {
            FeatureCode::Point => "datumpoint".into(),
            FeatureCode::Axis => "datumaxis".into(),
            FeatureCode::Instance => "partinstance".into(),
            FeatureCode::CompPattern => "componentpattern".into(),
            code => format!("{code:?}").to_ascii_lowercase(),
        },
    }
}
