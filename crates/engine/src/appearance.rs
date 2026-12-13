//! Body visibility and colour through the app's own doors: the body tick of the tree (`visibility_request`, a body
//! mark) and the colour box of the properties panel (`SetBodyLook`). QymCAD 0.2 keeps colour per Part
//! (`Colours::parts`): every body of the Part shows and exports it.

use crate::error::Error;
use crate::error::Result;
use crate::session::Session;
use crate::{BodyId, Id};
use qymcad_doc::{BodyRef, Visibility};
use qymcad_math::Rgb;
use qymcad_ops::{BodyLook, FeatureOp, LookColour, OpRequest, VisibilityTarget};
use serde::Serialize;
use serde_json::json;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct AppearanceBody {
    pub id: BodyId,
    pub name: String,
    pub body_name: String,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct AppearanceScope {
    pub visibility: &'static str,
    pub color: &'static str,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct AppearanceResult {
    pub body: AppearanceBody,
    /// The Part whose colour this is (QymCAD 0.2 colours Parts, not bodies).
    pub lineage_root: Id,
    pub visible: bool,
    pub color_rgb: [u8; 3],
    pub color_source: &'static str,
    pub scope: AppearanceScope,
    pub changed: bool,
}

impl Session {
    /// Edit one current body's visibility and its Part's colour without rebuilding geometry.
    /// `color`: None leaves it unchanged, Some(None) resets to the palette, Some(Some(rgb)) sets manual RGB.
    pub fn appearance(&mut self, body: BodyId, visible: Option<bool>, color: Option<Option<[u8; 3]>>) -> Result<AppearanceResult> {
        if visible.is_none() && color.is_none() {
            return Err(Error::Invalid("appearance needs `visible` or `color`".into()));
        }
        let key = self.require_current_body(body)?;
        let part = self.body_owner(key);
        let body_ref = BodyRef::from(key);
        let requests = {
            let read = self.native.read();
            let doc = read.doc();
            let mut requests = Vec::new();
            if let Some(visible) = visible {
                let visibility = if visible { Visibility::Shown } else { Visibility::Hidden };
                requests.extend(qymcad_ops::visibility_request(doc, &[VisibilityTarget::Body(body_ref)], visibility));
            }
            let kept = doc.colours().parts.get(&part).copied();
            let colour = match color {
                Some(None) if kept.is_some() => Some(LookColour::Palette),
                Some(Some([r, g, b])) if kept != Some(Rgb { r, g, b }) => Some(LookColour::Set(Rgb { r, g, b })),
                _ => None,
            };
            if let Some(colour) = colour {
                requests.push(OpRequest::Feature(FeatureOp::SetBodyLook(BodyLook { body: body_ref, colour, visibility: None })));
            }
            requests
        };
        let changed = !requests.is_empty();
        if changed {
            self.edit_group("appearance", json!({"body": body, "visible": visible, "color": color}), |s| {
                for request in &requests {
                    s.edit(request, "appearance", json!(null))?;
                }
                s.refresh_volumes();
                Ok(())
            })?;
        }
        let row = self
            .result_bodies()
            .into_iter()
            .find(|row| row.body_id() == BodyId::from(key))
            .ok_or_else(|| Error::Internal("the body is no longer current".into()))?;
        Ok(AppearanceResult {
            body: AppearanceBody { id: row.body_id(), name: row.name, body_name: row.body_name },
            lineage_root: part.raw(),
            visible: row.visible,
            color_rgb: row.color_rgb,
            color_source: row.color_source,
            scope: AppearanceScope { visibility: "body", color: "part" },
            changed,
        })
    }
}
