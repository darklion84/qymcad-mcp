//! Headless modelling engine facade for qymcad-mcp.
//!
//! Every tool is a request to the QymCAD 0.2 session (`qymcad_session::Session`), checked at the call boundary
//! (`history.rs`, `report.rs`). The 0.1.1 engine is kept for reference in `legacy/engine-0.1.1`.

mod appearance;
mod assembly;
mod body_boolean;
mod body_id;
mod copies_keys;
pub use body_id::BodyId;
mod datum_axis;
mod datum_point;
mod dimensions;
mod error;
mod export;
mod export_meshes;
mod face_edits;
mod features;
mod files;
mod history;
mod hole_sketch;
mod import_files;
mod import_tool;
mod info;
mod instances;
mod joints;
mod measure;
mod mechanism;
mod mesh_import;
mod mesh_recognise;
mod modifiers;
mod move_body;
mod native_features;
mod native_finish;
mod native_hole;
mod output_bodies;
mod params;
mod part_delete;
mod patterns;
mod primitive;
mod profile_rebind;
mod rename;
mod render;
mod reorder;
mod report;
mod result_checks;
mod revolve;
mod rollback;
#[cfg(test)]
mod round_d1_tests;
mod selection;
mod session;
mod sheet_joins;
mod sketch;
mod sketch_import;
mod split;
mod split_face;
mod suppress;
mod surfaces;
mod svg_guard;
mod sweep;
#[cfg(test)]
mod test_scratch;
mod thread;
mod topology;
mod topology_read;
mod value;

pub use appearance::{AppearanceBody, AppearanceResult, AppearanceScope};
pub use assembly::{
    AnchorPick, AssemblyJointKind, JointAnchor, JointCreate, JointLimits, JointMode, JointRef, JointSlot, LimitEdit, PartRef, PartRotation,
};
pub use body_boolean::{BodyBooleanOptions, BodyBooleanResult, BooleanOp};
pub use datum_axis::{AxisSpec, DatumAxisInfo};
pub use datum_point::{DatumPointInfo, PointSpec, VertexEnd, VertexInfo};
pub use dimensions::{DimensionEdit, DimensionInfo, DimensionTarget};
pub use error::{Error, Result};
pub use export::{ExportFormat, ExportReport, ExportedBody, Quality};
pub use features::{Direction, Extrude, Op};
pub use files::MAX_DOCUMENT_BYTES;
pub use history::{
    LostBodyMetadata, RollbackInfo, RollbackResult, Snapshot, SuppressResult, SuppressedFeature, ToolCall, Undone, UNDO_LIMIT,
};
pub use hole_sketch::HoleSketch;
pub use import_tool::{ImportResult, ImportedBody};
pub use info::{ComponentInfo, DatumsInfo, DocInfo, NodeInfo};
pub use measure::{MeasureAt, MeasureOperand, MeasureResult, ResolvedMeasure};
pub use mesh_import::{MeshFormat, MeshImportResult, MeshPieceResult, MeshUnit};
pub use mesh_recognise::{MeshRecogniseMode, MeshRecogniseResult};
pub use modifiers::{Chamfer, ChamferInfo, Draft, Hole, HoleKind, Side};
pub use move_body::{Move, MoveResult, Rotation};
pub use params::ParamInfo;
pub use patterns::{ArrayDir, AxisRef};
pub use primitive::{Joined, Placement, PrimitiveInfo, PrimitiveSpec};
pub use rename::{refused_in_name, RenameResult, RenameTarget, RenamedTarget};
pub use render::{render_background, Rendered, View, RENDER_MAX_SIDE, RENDER_MIN_SIDE};
pub use reorder::{RehostedSketch, ReorderResult, RewiredFeature};
pub use revolve::Revolve;
pub use session::{bound_kernel_heaps, BodyInfo, NodeIssue, Rebuild, Session};
pub use sketch::{
    Added, AddedPoint, ArcSpec, BaseName, BreakSpec, ConstrainSpec, Constrained, ConstraintInfo, ConstraintKind, ConstructionEdit,
    ConstructionState, ContourInfo, CornerSize, CornerSpec, CurvePickSpec, CurveQuery, DistAxis, EditedSketch, EllipseArcSpec, EllipseSpec,
    EntityInfo, EntityRef, ExtendSpec, FrameRef, IsolatedPointInfo, LineSpec, MirrorPointSpec, OriginRef, PlaneRef, PointInfo, PointRole,
    PointRoleSel, PointSel, PolygonSpec, PolylineSpec, ProjectionResult, RectAnchor, RectSpec, RotateSpec, SketchCurveKind, SketchCurveSel,
    SketchDetail, SketchInfo, SketchOffsetSpec, SketchPatternKind, SketchPatternResult, SketchRef, SketchWorldFrame, SlotSpec, SplineSpec,
    TangentCircleSpec, TextFont, TextInfo, TextSpec, TransformSpec, Xy,
};
pub use sketch::{ProjSource, SketchProjection};
pub use sketch_import::{SketchImportFormat, SketchImportResult};
pub use split::{SplitOptions, SplitResult};
pub use split_face::{FaceCounts, SplitFaceOptions, SplitFaceResult};
pub use surfaces::STITCH_TOLERANCE_DEFAULT;
pub use sweep::{Loft, LoftSection, Sweep, SweepPath};
pub use thread::{ThreadOptions, ThreadResult};
pub use topology::{Axis, EdgeInfo, EdgeKind, Element, FaceInfo, FaceKind, Role, Sel, SelectionKind, TopoId, Topology};
pub use value::Num;

/// A persistent id of a document node (feature, body, sketch, entity, point, ...). Was `qymcad_core::model::Id`.
pub type Id = u64;

/// The QymCAD release this engine is built against. Must match the version of the workspace Cargo.toml.
pub const QYMCAD_VERSION: &str = "0.2.0-dev.20261211";

#[cfg(test)]
mod version_tests {
    /// The server is numbered after the QymCAD release it is built for; a server fix adds `.N` (ADR 0003).
    #[test]
    fn the_server_version_is_the_qymcad_release() {
        let ours = env!("CARGO_PKG_VERSION");
        let fix = ours.strip_prefix(super::QYMCAD_VERSION).and_then(|rest| rest.strip_prefix('.'));
        assert!(
            ours == super::QYMCAD_VERSION || fix.is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())),
            "workspace version {ours} must be QymCAD {} or {}.N",
            super::QYMCAD_VERSION,
            super::QYMCAD_VERSION
        );
    }
}

#[cfg(test)]
mod stage1b_tests;

#[cfg(test)]
mod stage2_tests;

#[cfg(test)]
mod review_tests;

#[cfg(test)]
mod review2_tests;

#[cfg(test)]
mod round_b_tests;
