//! Document parameters (`name = expression`), the global drivers of a parametric part.

use crate::error::Error;
use crate::error::Result;
use crate::session::Rebuild;
use crate::session::Session;
use crate::value::Num;
use serde::Serialize;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ParamInfo {
    pub name: String,
    pub expr: String,
    pub value: f64,
}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// Delete a parameter. Refused while an expression still uses it.
    pub fn param_delete(&mut self, name: &str) -> Result<()> {
        Err(Error::NotPorted("param_delete"))
    }

    // PORT-STUB
    /// Create or change a parameter and rebuild everything that depends on it. Names are case-sensitive, as in
    /// QymCAD 0.1.1; a new name that differs from an existing one only by case is refused (ADR 0021). The change
    /// is rolled back if the model no longer rebuilds.
    pub fn param_set(&mut self, name: &str, value: &Num) -> Result<Rebuild> {
        Err(Error::NotPorted("param_set"))
    }

    // PORT-STUB
    pub fn params(&self) -> Vec<ParamInfo> {
        Vec::new()
    }
}
