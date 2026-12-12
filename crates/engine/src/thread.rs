//! Native helical thread creation, formula validation and basic geometry reporting.

use crate::error::Error;
use crate::error::Result;
use crate::session::Rebuild;
use crate::session::Session;
use crate::topology::Sel;
use crate::value::Num;
use crate::Id;
use serde::Serialize;

/// Thread creation arguments. Numeric defaults follow the application's command, not ThreadSpec::default.
#[derive(Clone, Debug)]
pub struct ThreadOptions {
    /// Exclusive designation alias: M8, M8x1.25 or Tr16x4.
    pub size: Option<String>,
    /// Profile family; defaults to metric_iso.
    pub standard: Option<String>,
    /// Nominal major diameter in mm; required without size.
    pub nominal: Option<Num>,
    /// Pitch in mm; zero selects the standard coarse pitch.
    pub pitch: Option<Num>,
    /// Required thread span in mm.
    pub length: Num,
    /// Side assertion: auto, external or internal.
    pub kind: String,
    /// Radial modelling clearance per side; default 0.2 mm is lowered when it would bury the groove.
    pub fit: Option<Num>,
    /// Entry runout, default 1.5 mm.
    pub lead_in: Option<Num>,
    /// Exit runout, default 1.5 mm.
    pub lead_out: Option<Num>,
    /// Crest radius; zero takes the standard value.
    pub crest_r: Option<Num>,
    /// Root radius; zero takes the standard value.
    pub root_r: Option<Num>,
    /// Custom profile included angle, strictly greater than 1 and less than 180 degrees; default 60.
    pub angle: Option<Num>,
    /// Custom profile depth; zero takes the native default.
    pub depth: Option<Num>,
    /// Integral start count 1..=64, default 1.
    pub starts: Option<Num>,
    /// Left handed helix.
    pub left: bool,
    /// Timeline feature name.
    pub name: Option<String>,
}

impl Default for ThreadOptions {
    fn default() -> Self {
        Self {
            size: None,
            standard: None,
            nominal: None,
            pitch: None,
            length: Num::Value(0.0),
            kind: "auto".into(),
            fit: None,
            lead_in: None,
            lead_out: None,
            crest_r: None,
            root_r: None,
            angle: None,
            depth: None,
            starts: None,
            left: false,
            name: None,
        }
    }
}

/// Created thread and basic standard geometry. Diameters are basic values, not measured tolerances.
#[derive(Debug, Serialize)]
pub struct ThreadResult {
    /// Created body and feature id.
    pub body: Id,
    /// Feature name.
    pub name: String,
    /// Consumed stock body.
    pub source: Id,
    /// Exactly one saved persistent circular edge id.
    pub edge: crate::TopoId,
    /// Detected material side.
    pub kind: String,
    /// Profile family.
    pub standard: String,
    /// Evaluated nominal diameter, mm.
    pub nominal: f64,
    /// Effective pitch, mm.
    pub pitch: f64,
    /// Lead per turn, mm.
    pub lead: f64,
    /// Basic major diameter (internal root reference), mm.
    pub basic_major_diameter: f64,
    /// Basic pitch diameter, mm.
    pub basic_pitch_diameter: f64,
    /// Basic minor diameter (internal crest reference), mm.
    pub basic_minor_diameter: f64,
    /// Modelling clearance per side, mm; no ISO tolerance class is implied.
    pub fit: f64,
    /// Why the explicit fit or adjusted app default was used.
    pub fit_reason: String,
    /// Additional radial relief from capped axial widening, mm.
    pub radial_relief: f64,
    /// Evaluated requested span, mm.
    pub length: f64,
    /// Available cylindrical span, when measurable, mm.
    pub available_length: Option<f64>,
    /// Normal rebuild bodies and diagnostics.
    pub rebuild: Rebuild,
}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// Cut a native thread on exactly one circular stock rim. Side assertions are checked before creation.
    /// Precondition: the caller must not hold the kernel gate.
    pub fn thread(&mut self, body: Option<Id>, edge: &Sel, options: &ThreadOptions) -> Result<ThreadResult> {
        Err(Error::NotPorted("thread"))
    }
}
