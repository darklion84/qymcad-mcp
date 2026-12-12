//! `DocInfo`: a compact picture of the whole document for the agent.

use crate::history::RollbackInfo;
use crate::params::ParamInfo;
use crate::session::BodyInfo;
use crate::session::NodeIssue;
use crate::session::Session;
use crate::sketch::SketchInfo;
use crate::Id;
use serde::Serialize;
use serde_json::Value;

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
    pub bodies: Vec<Id>,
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
    pub rollback: crate::RollbackInfo,
    pub bodies: Vec<BodyInfo>,
    pub errors: Vec<NodeIssue>,
    pub warnings: Vec<String>,
}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// Snapshot the current document for reporting.
    /// Precondition: the current thread must not hold `qymcad_kernel::kernel_gate()`;
    /// result-body bbox reporting acquires that non-reentrant mutex.
    pub fn info(&self) -> DocInfo {
        DocInfo {
            qymcad_version: crate::QYMCAD_VERSION,
            path: None,
            components: Vec::new(),
            active_component: None,
            assembly: Value::Null,
            params: Vec::new(),
            named_dimensions: Vec::new(),
            sketches: Vec::new(),
            timeline: Vec::new(),
            datums: DatumsInfo::default(),
            rollback: RollbackInfo { position: "end", after: None, next_feature: None, active_nodes: 0, total_nodes: 0 },
            bodies: Vec::new(),
            errors: Vec::new(),
            warnings: Vec::new(),
        }
    }

    // PORT-STUB
    /// The timeline (the recipe) in build order, as `info()` reports it, without the body report.
    pub fn timeline(&self) -> Vec<NodeInfo> {
        Vec::new()
    }

    // PORT-STUB
    /// The document warnings `info()` reports, without the body report (no tessellation).
    pub fn warnings(&self) -> Vec<String> {
        Vec::new()
    }
}
