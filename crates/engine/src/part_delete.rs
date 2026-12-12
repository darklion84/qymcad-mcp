//! The app's tree Delete of a Part (ADR 0054 §1): `execute_delete` on a component runs `set_context_to(root)` when
//! the Part is on the active path, then `Project::delete_component`, then a dirty-only resync. One undo step.

use crate::assembly::PartRef;
use crate::error::Error;
use crate::error::Result;
use crate::session::Session;
use serde_json::Value;

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// The app's tree Delete of a root-child Part with everything it holds. Joints touching it go with it, as
    /// natively; the surviving connector and the deleted joints' formulas stay, as natively (F-155), and are
    /// reported. Refused: the root, a nested Part, a cloned source (F-154), an active rollback (F-156) and
    /// unsupported derived/constraint records (ADR 0051).
    pub fn part_delete(&mut self, part: &PartRef) -> Result<Value> {
        Err(Error::NotPorted("part_delete"))
    }
}
