//! Document tools: new, open, save, info.

use super::common::{checked_path, err, rebuild_json};
use super::{tool, Tool};
use qymcad_engine::Session;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoArgs {}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenArgs {
    /// Path to a `.qcad` file.
    pub path: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SaveArgs {
    /// Where to write the `.qcad`. Default: the file the document came from or was last saved to.
    #[serde(default)]
    pub path: Option<String>,
    /// Permit an empty document to overwrite an existing .qcad containing bodies. Default false.
    #[serde(default)]
    pub allow_empty: bool,
    /// Permit a pathless save to replace the last file after the saved model's first solid feature was removed or replaced. Default false; give an explicit path instead to choose the destination.
    #[serde(default)]
    pub overwrite: bool,
}

pub fn tools() -> Vec<Tool> {
    vec![
        tool(
            "doc_new",
            "Start a new document with one empty part (replaces the open document; save it first if needed).",
            |st, _: NoArgs| {
                st.session = Some(Session::new_part().map_err(err)?);
                Ok(json!({ "ok": true, "qymcad_version": qymcad_engine::QYMCAD_VERSION }))
            },
        ),
        tool(
            "doc_open",
            "Open a .qcad file written by QymCAD of the same release (or by this server); at most 1 GiB, read once (the app opens the bytes checked). Rebuilds what has no stored geometry. Both doc.bodies and rebuild.bodies report the geometry after opening and rebuilding. doc.assembly and rebuild.assembly report mechanism health separately from feature errors: joint faults, solve errors, violations, conflict, clamped (drives a limit held while opening) and limit_faults (limits the app accepts and the server will not build on; edits that do not touch the joint still go on). Existing unsupported records are preserved and reported. Stored projections open as in the QymCAD 0.2 app; sketch_info marks entities projected from another Part cross_part:true.",
            |st, a: OpenArgs| {
                let path = checked_path(&a.path, &["qcad"])?;
                let (s, r) = Session::open(&path).map_err(err)?;
                let info = serde_json::to_value(s.info()).unwrap_or(Value::Null);
                st.session = Some(s);
                Ok(json!({ "rebuild": rebuild_json(&r), "doc": info }))
            },
        ),
        tool(
            "doc_save",
            "Save the document as .qcad; the directory must exist. An explicit path permits replacing an existing model; the result reports replaced=true when the target existed before saving (false for a fresh path). A pathless save requires the first solid feature of the last loaded/saved model to remain; after undo/delete replaces that model, give a path or overwrite=true. Normal edits keep the association. An in-place upgrade of a legacy file is refused if its contents changed since opening or its .pre-0.2.bak holds a different original. If the original was moved away, the file is saved without a migration backup. doc_new needs an explicit path. Refuses to overwrite a file containing bodies when this document has no bodies, unless allow_empty=true; that explicit empty replacement also resets the association. Open it in the QymCAD app with File > Open; double-click does not work on macOS.",
            |st, a: SaveArgs| {
                let s = st.doc()?;
                let target = match &a.path {
                    Some(p) => Some(checked_path(p, &["qcad"])?),
                    None => None,
                };
                let replaced = target.as_deref().or_else(|| s.path()).map(|p| p.try_exists()).transpose()
                    .map_err(|e| format!("cannot inspect save target: {e}"))?.unwrap_or(false);
                let path = s.save_with_overwrite(target.as_deref(), a.allow_empty, a.overwrite).map_err(err)?;
                let mut out = json!({ "saved": path.display().to_string(), "replaced": replaced });
                if let Some(note) = s.save_note() {
                    out["note"] = json!(note);
                }
                Ok(out)
            },
        ),
        tool(
            "doc_info",
            "The whole document: components, active_component, assembly health, parameters, sketches (owner_part, world_frame, contours, degrees of freedom), the timeline (owner_part), rollback{position,after,next_feature,active_nodes,total_nodes}, result bodies (volume_mm3 at native floating-point precision, sheet (an open surface: volume_mm3 is 0) and area_mm2 (by the display mesh), bbox, saved visible flag, color_rgb and manual/palette color_source; once there are several Parts or a placed Part, also owner_part, world_transform, bbox_local, bbox_world and bbox_frame, as in 0.1.1), errors and warnings. bbox is bbox_local, in the Part's frame. assembly reports joint faults, solve errors, violations and conflict separately from feature errors. Body name retains the existing feature/piece/component label; body_name is the localised native body label and can be renamed independently. JSON bbox and sketch world_frame coordinates/directions use 4 decimal places for presentation (internal geometry, parameters, and input-ready dimensions retain full precision), rounded half away from zero; negative zero is normalized to zero. bbox/bbox_local is the kernel's exact B-rep box, the same after doc_open and rebuild (a mesh's, or a body the kernel did not measure: its display mesh bounds, a fallback); bbox_world is the display mesh's vertices placed in the world, so it may slightly under-bound curves; the 4-decimal rounding may over-bound by up to 0.00005 mm. Use volume_mm3 for size checks and topology face positions for placement.",
            |st, _: NoArgs| Ok(serde_json::to_value(st.doc()?.info()).unwrap_or(Value::Null)),
        ),
    ]
}
