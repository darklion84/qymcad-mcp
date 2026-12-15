//! Output tools: export to exchange files, render a picture.

use super::common::{checked_path, err, round, BodyArg};
use super::{tool, tool_content, Tool};
use qymcad_engine::{BodyId, ExportFormat, Quality, Session, View};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportArgs {
    /// step (exact B-rep, mm), stl (binary, mm), 3mf (mm), glb (metres, +Y up), obj (mm).
    pub format: ExportFormat,
    /// Output file; its extension must match the format (.step/.stp, .stl, .3mf, .glb, .obj). Overwritten if it exists.
    pub path: String,
    /// Mesh detail for stl/3mf/glb/obj (chordal deflection): draft 0.2 mm, standard 0.05 mm (default), high 0.02 mm,
    /// max 0.005 mm. Ignored for step. A finer preset can cost more than its triangles: on a curved face QymCAD's
    /// mesher slows nearly with the square of the face's triangles, and the call cannot be stopped. Measured: a sphere
    /// of radius 160 mm took the mesher 0.8 s at high and 8 s at max; exporting one of 500 mm at max took minutes
    /// and gigabytes.
    #[serde(default)]
    pub quality: Quality,
    /// Bodies to write (ids, `{"node","slot"}`, native piece names or feature names), at most 1000. Default: every shown current result body. A list writes only those (the others are hidden for the write, then shown).
    #[serde(default)]
    pub bodies: Option<Vec<BodyArg>>,
    /// Skip hidden current bodies and list them in skipped_hidden. Default false: QymCAD 0.2 cannot write hidden bodies, so export is refused while any current body is hidden.
    #[serde(default)]
    pub visible_only: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RenderArgs {
    /// iso (default; from front-right-top), top, bottom, front (from −Y), back, left (from −X), right (from +X).
    #[serde(default)]
    pub view: View,
    /// Image width in pixels, 64..=2048. Default 512.
    #[serde(default = "default_width")]
    #[schemars(range(min = 64, max = 2048))]
    pub width: u32,
    /// Image height in pixels, 64..=2048. Default 384.
    #[serde(default = "default_height")]
    #[schemars(range(min = 64, max = 2048))]
    pub height: u32,
    /// Bodies to draw (ids or names), at most 1000. Default: every current result body.
    #[serde(default)]
    pub bodies: Option<Vec<BodyArg>>,
    /// Skip hidden current bodies (default false: refused while any is hidden). Omitted bodies selects all visible results and reports skipped_hidden; a listed hidden body is refused.
    #[serde(default)]
    pub visible_only: bool,
}

fn default_width() -> u32 {
    512
}

fn default_height() -> u32 {
    384
}

fn resolve_bodies(s: &Session, bodies: &Option<Vec<BodyArg>>) -> Result<Option<Vec<BodyId>>, String> {
    bodies.as_ref().map(|v| v.iter().map(|b| b.resolve(s)).collect()).transpose()
}

pub fn tools() -> Vec<Tool> {
    vec![
        tool(
            "export",
            "Write the result bodies to a STEP (exact) or mesh file (STL/3MF/GLB/OBJ) for printing, CAM or other CAD. Each body \
             is placed where it stands in the document; one object per body (STEP/3MF/GLB nest them by Part). STEP/3MF/GLB carry Part override colours \
             and imported exact face colours; STL/OBJ are colourless. visible_only defaults false, which refuses \
             export while any current body is hidden (QymCAD 0.2 writes shown bodies only); true skips hidden bodies and lists them \
             in skipped_hidden. A bodies list writes only those; a hidden body named in it is refused, also with visible_only. STEP leaves out bodies without an exact shape and \
             lists them in left_out. Returns colors, triangle count, warnings, skipped_hidden, left_out and per body color_rgb/color_source, sheet, area_mm2, mesh_volume_mm3 \
             (mm³; compare with doc_info volume_mm3). In STEP/3MF/GLB color_rgb reports the written Part override (null and color_source=none if absent). Imported face colours are written independently of the Part override. A clone written beside its source uses the source's override (and name in 3MF), with a warning if it loses its own. For STL/OBJ color_rgb reports the document display colour. A sheet is written as an open surface: no mesh_volume_mm3, a `note` says it is not printable. Refuses export if \
             any timeline node has a regeneration error, even when the selected bodies are clean.",
            |st, a: ExportArgs| {
                let path = checked_path(&a.path, a.format.extensions())?;
                let s = st.doc()?;
                super::common::listed("bodies", a.bodies.as_ref().map_or(0, Vec::len))?;
                let ids = resolve_bodies(s, &a.bodies)?;
                let r = s.export_bodies(a.format, &path, a.quality, ids.as_deref(), a.visible_only).map_err(err)?;
                let mut v = serde_json::to_value(&r).unwrap_or(Value::Null);
                v["warnings"] = json!(r.warnings.iter().cloned().chain(s.warnings()).collect::<Vec<_>>());
                if let Some(bodies) = v["bodies"].as_array_mut() {
                    for b in bodies {
                        if let Some(mv) = b["mesh_volume_mm3"].as_f64() {
                            b["mesh_volume_mm3"] = json!(round(mv, 3));
                        }
                    }
                }
                Ok(v)
            },
        ),
        tool_content(
            "render",
            "Look at the model: a shaded orthographic PNG of the result bodies with dark edges on a light background, fitted \
             to the frame (not to scale between calls). The caption's bbox is doc_info's bbox_world of the drawn bodies (display mesh), rounded to 0.01 mm. \
             visible_only defaults false, which refuses while any current body is hidden (QymCAD 0.2 draws shown bodies \
             only); true skips them. The caption lists skipped_hidden. Returns current document warnings with the image. A sheet seen from behind is not drawn (back faces are culled). Refuses rendering if \
             any timeline node has a regeneration error, even when the selected bodies are clean.",
            |st, a: RenderArgs| {
                let s = st.doc()?;
                super::common::listed("bodies", a.bodies.as_ref().map_or(0, Vec::len))?;
                let ids = resolve_bodies(s, &a.bodies)?;
                let r = s.render_visible(a.view, a.width, a.height, ids.as_deref(), a.visible_only).map_err(err)?;
                // adding +0.0 turns a negative zero into zero: the caption never reads "-0"
                let b = r.bbox.map(|v| round(v, 2) + 0.0);
                let mut text = format!(
                    "{} view, {}: bodies [{}], bbox x {}..{} y {}..{} z {}..{} mm",
                    format!("{:?}", a.view).to_lowercase(),
                    a.view.describe(),
                    listed(&r.bodies),
                    b[0],
                    b[3],
                    b[1],
                    b[4],
                    b[2],
                    b[5]
                );
                text.push_str(&format!("\nskipped_hidden: [{}]", listed(&r.skipped_hidden)));
                for warning in s.warnings() {
                    text.push_str(&format!("\nWarning: {warning}"));
                }
                Ok(vec![
                    json!({ "type": "image", "data": base64(&r.png), "mimeType": "image/png" }),
                    json!({ "type": "text", "text": text }),
                ])
            },
        ),
    ]
}

/// Body ids as on the wire, comma-separated: `5, {"node":5,"slot":1}`.
fn listed(bodies: &[BodyId]) -> String {
    bodies.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")
}

/// Standard base64 with padding (RFC 4648 §4).
pub fn base64(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            if k <= c.len() {
                out.push(A[(n >> (18 - 6 * k) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::base64;

    #[test]
    fn base64_rfc4648_vectors() {
        for (inp, want) in
            [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg=="), ("fooba", "Zm9vYmE="), ("foobar", "Zm9vYmFy")]
        {
            assert_eq!(base64(inp.as_bytes()), want, "{inp:?}");
        }
        assert_eq!(base64(&[0xFF, 0xFE, 0xFD]), "//79");
    }
}
