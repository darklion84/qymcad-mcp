//! Native body visibility and lineage colour: metadata only, like rename (ADR 0042/0044).

use crate::error::Error;
use crate::error::Result;
use crate::session::Session;
use crate::Id;
use serde::Serialize;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct AppearanceBody {
    pub id: Id,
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
    pub lineage_root: Id,
    pub visible: bool,
    pub color_rgb: [u8; 3],
    pub color_source: &'static str,
    pub scope: AppearanceScope,
    pub changed: bool,
}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// Edit one current body's appearance without dirtying or rebuilding geometry.
    /// `color`: None leaves it unchanged, Some(None) resets, Some(Some(rgb)) sets manual RGB.
    pub fn appearance(&mut self, body: Id, visible: Option<bool>, color: Option<Option<[u8; 3]>>) -> Result<AppearanceResult> {
        Err(Error::NotPorted("appearance"))
    }
}
