//! Native helical thread creation, formula validation and basic geometry reporting.

use crate::error::Error;
use crate::error::Result;
use crate::session::Rebuild;
use crate::session::Session;
use crate::topology::Sel;
use crate::value::Num;
use crate::{BodyId, Element, Id, TopoId};
use qymcad_curve2::thread::{CustomProfile, Hand, Pitch, ThreadSide, ThreadSpec, ThreadStandard};
use qymcad_doc::{ByStandard, FeatureKind, HelixRun, ThreadFeature, ThreadPitch, ThreadSize, Value};
use qymcad_math::{Angle, Length};
use qymcad_ops::{DerivedFacts, FaceAxis};
use serde::Serialize;
use serde_json::json;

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
    /// Fit clearance per side; default 0.2 mm (the app's). QymCAD 0.2 moves the groove radially by what the pitch has no room for.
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
    pub source: BodyId,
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
    /// Whether the fit is the app default or given.
    pub fit_reason: String,
    /// How far QymCAD 0.2 moves the groove radially for the clearance the pitch has no room for, mm.
    pub radial_relief: f64,
    /// Evaluated requested span, mm.
    pub length: f64,
    /// Available cylindrical span, when measurable, mm.
    pub available_length: Option<f64>,
    /// Normal rebuild bodies and diagnostics.
    pub rebuild: Rebuild,
}

impl ThreadOptions {
    /// The standard and every number as given or the app's default (`qymcad-part/src/dress/thread.rs` `fresh`), by key.
    fn numbers(&self) -> Result<(ThreadStandard, Vec<(&'static str, Num)>)> {
        let (standard, nominal, pitch) = if let Some(size) = &self.size {
            if self.standard.is_some() || self.nominal.is_some() || self.pitch.is_some() {
                return Err(Error::Invalid("thread size is exclusive with standard, nominal and pitch".into()));
            }
            let (standard, rest) = if let Some(s) = size.strip_prefix("Tr") {
                (ThreadStandard::TrapezoidalTr, s)
            } else if let Some(s) = size.strip_prefix('M') {
                (ThreadStandard::MetricIso, s)
            } else {
                return Err(Error::Invalid("thread size must be M8, M8x1.25 or Tr16x4 (length is separate)".into()));
            };
            let (d, p) = rest.split_once('x').unwrap_or((rest, "0"));
            let parse = |s: &str| s.parse::<f64>().map(Num::Value).map_err(|_| Error::Invalid(format!("invalid thread size `{size}`")));
            (standard, parse(d)?, parse(p)?)
        } else {
            let standard = match self.standard.as_deref().unwrap_or("metric_iso") {
                "metric_iso" => ThreadStandard::MetricIso,
                "trapezoidal_tr" => ThreadStandard::TrapezoidalTr,
                "acme" => ThreadStandard::Acme,
                "round_rd" => ThreadStandard::RoundRd,
                "buttress" => ThreadStandard::Buttress,
                "custom" => ThreadStandard::Custom,
                s => return Err(Error::Invalid(format!("unknown thread standard `{s}`"))),
            };
            (
                standard,
                self.nominal.clone().ok_or_else(|| Error::Invalid("thread needs nominal or size".into()))?,
                self.pitch.clone().unwrap_or(0.0.into()),
            )
        };
        let n = |v: &Option<Num>, d: f64| v.clone().unwrap_or(Num::Value(d));
        Ok((
            standard,
            vec![
                ("nominal", nominal),
                ("pitch", pitch),
                ("length", self.length.clone()),
                ("fit", n(&self.fit, 0.2)),
                ("lead_in", n(&self.lead_in, 1.5)),
                ("lead_out", n(&self.lead_out, 1.5)),
                ("crest_r", n(&self.crest_r, 0.0)),
                ("root_r", n(&self.root_r, 0.0)),
                ("angle", n(&self.angle, 60.0)),
                ("depth", n(&self.depth, 0.0)),
                ("starts", n(&self.starts, 1.0)),
            ],
        ))
    }
}

/// The old server's rule for a thread number, the same on creation and on every later edit.
pub(crate) fn validate(key: &str, v: f64) -> Result<()> {
    let valid = match key {
        "starts" => v.fract() == 0.0 && (1.0..=64.0).contains(&v),
        "nominal" | "length" => v > 0.0,
        "angle" => v > 0.0 && v < 180.0,
        _ => v >= 0.0,
    };
    if !v.is_finite() || !valid {
        let rule = match key {
            "starts" => "an integer in 1..=64",
            "angle" => "strictly between 0 and 180 degrees",
            "nominal" | "length" => "positive",
            _ => "nonnegative",
        };
        return Err(Error::Invalid(format!("thread {key} must be {rule}, got {v}")));
    }
    Ok(())
}

/// The keys of a thread node and the fields that hold them.
pub(crate) const THREAD_KEYS: [(&str, qymcad_doc::FeatureField); 11] = {
    use qymcad_doc::FeatureField::*;
    [
        ("nominal", Nominal),
        ("pitch", Pitch),
        ("length", Length),
        ("fit", Fit),
        ("lead_in", LeadIn),
        ("lead_out", LeadOut),
        ("crest_r", CrestRadius),
        ("root_r", RootRadius),
        ("angle", ProfileAngle),
        ("depth", ThreadDepth),
        ("starts", Starts),
    ]
};

/// The stored numbers of a thread node by the old keys (`ByStandard::Standard` and a standard pitch hold none).
pub(crate) fn thread_values(spec: &ThreadFeature) -> Vec<(&'static str, &Value)> {
    let size = &spec.size;
    let mut out = vec![("nominal", &size.nominal), ("fit", &size.fit), ("angle", &size.profile_angle), ("starts", &size.starts)];
    out.extend([("length", &spec.run.length), ("lead_in", &spec.run.lead_in), ("lead_out", &spec.run.lead_out)]);
    if let ThreadPitch::Given(value) = &size.pitch {
        out.push(("pitch", value));
    }
    for (key, by) in [("crest_r", &size.crest_radius), ("root_r", &size.root_radius), ("depth", &size.depth)] {
        if let ByStandard::Given(value) = by {
            out.push((key, value));
        }
    }
    out
}

/// Inputs QymCAD 0.2 ignores, each refused rather than stored (`qymcad-curve2/src/thread.rs`: the angle and depth are
/// read only for a custom profile; buttress is built as a symmetric 52 degree profile).
fn check_profile_inputs(standard: ThreadStandard, values: &std::collections::HashMap<&str, f64>) -> Result<()> {
    if standard == ThreadStandard::Buttress {
        return Err(Error::Invalid(
            "thread standard buttress is refused: native builds a symmetric 52 degree profile, not the 7/45 degree buttress".into(),
        ));
    }
    if standard != ThreadStandard::Custom && (values["angle"] != 60.0 || values["depth"] != 0.0) {
        return Err(Error::Invalid(format!(
            "thread angle and depth apply only to standard custom; native ignores angle {} and depth {} for this standard",
            values["angle"], values["depth"]
        )));
    }
    Ok(())
}

// Standard design/reference diameters, separate from the cutter's allowances (F-105).
fn basic_diameters(spec: &ThreadSpec, major: f64, pitch_d: f64, minor: f64, p: f64) -> [f64; 3] {
    let d = spec.nominal.mm;
    let internal = spec.side == ThreadSide::Internal;
    match spec.standard {
        ThreadStandard::TrapezoidalTr if internal => {
            // ISO 2904: D4 = d + 2ac; D1 = d - P.
            let ac = if p <= 1.5 {
                0.15
            } else if p <= 5.0 {
                0.25
            } else if p <= 12.0 {
                0.5
            } else {
                1.0
            };
            [d + 2.0 * ac, d - p / 2.0, d - p]
        }
        ThreadStandard::Acme => [d, d - p / 2.0, d - p],
        // DIN 405: internal major/minor include .1P diametric crest/root clearance.
        ThreadStandard::RoundRd if internal => [d + 0.1 * p, d - p / 2.0, d - 0.9 * p],
        _ => [major, pitch_d, minor],
    }
}

fn standard_name(standard: ThreadStandard) -> &'static str {
    match standard {
        ThreadStandard::MetricIso => "metric_iso",
        ThreadStandard::TrapezoidalTr => "trapezoidal_tr",
        ThreadStandard::Acme => "acme",
        ThreadStandard::RoundRd => "round_rd",
        ThreadStandard::Buttress => "buttress",
        ThreadStandard::Custom => "custom",
    }
}

/// A plain 0 stands for the standard's number, as the app's fields read it.
fn by_standard(n: &Num) -> Result<ByStandard> {
    let input = n.input()?;
    Ok(if input.plain_number() == Some(0.0) { ByStandard::Standard } else { ByStandard::Given(Value::typed(input)) })
}

impl Session {
    /// The cylinder a circular rim bounds, as the app finds it (`cylinder_beside`, `qymcad-part/src/dress/rim.rs:130`):
    /// of the two faces the edge's name was made between, the one that is a cylinder; its side and its span.
    fn rim_cylinder(&self, source: qymcad_rebuild::BodyKey, edge: TopoId) -> Option<qymcad_ops::RoundFace> {
        let read = self.native.read();
        let facts = read.facts();
        let pair = facts.names().edge_name(qymcad_doc::NameId::from_bits(edge.0))?.faces;
        [pair.low(), pair.high()].into_iter().find_map(|face| {
            let found = facts.face_facts(source.into(), &crate::topology::one_pick(face.into()))?;
            match (found.surface, found.axis) {
                (qymcad_kernel_port::SurfaceKind::Cylinder, FaceAxis::Round(round)) => Some(round),
                _ => None,
            }
        })
    }

    /// Cut a native thread on exactly one circular stock rim (the app's Thread record). Side assertions are checked
    /// before creation.
    pub fn thread(&mut self, body: Option<Id>, edge: &Sel, options: &ThreadOptions) -> Result<ThreadResult> {
        let source = self.modifier_source(body.map(BodyId::from))?;
        let (standard, numbers) = options.numbers()?;
        let mut values = std::collections::HashMap::new();
        for (key, n) in &numbers {
            let v = self.eval_num(n)?;
            validate(key, v)?;
            values.insert(*key, v);
        }
        check_profile_inputs(standard, &values)?;
        let (_, ids, _) = self.selection(source, Element::Edges, edge)?;
        let [id] = ids.as_slice() else {
            return Err(Error::Invalid(format!(
                "thread edge must select exactly one circular rim of body {}, matched {}",
                BodyId::from(source),
                ids.len()
            )));
        };
        let topo = self.topology(Some(source.into()), false)?;
        let rim = topo.edges.iter().find(|e| e.id == *id && e.kind == crate::EdgeKind::Circle);
        let Some(radius) = rim.and_then(|rim| rim.radius) else {
            return Err(Error::Invalid(format!("thread edge {id} is not a circular rim of source body {}", BodyId::from(source))));
        };
        let cylinder = self.rim_cylinder(source, *id);
        // The material side the app reads off the cylinder's own triangles (`RoundFace::side`).
        let detected = cylinder.as_ref().and_then(|c| c.side).map(|side| format!("{side:?}") == "Hole");
        let internal = match (options.kind.as_str(), detected) {
            ("auto", Some(internal)) => internal,
            ("auto", None) => return Err(Error::Invalid("cannot detect the material side of this thread rim".into())),
            ("external", Some(true)) | ("internal", Some(false)) => {
                return Err(Error::Invalid(format!(
                    "thread kind {} disagrees with detected {} material side",
                    options.kind,
                    if detected == Some(true) { "internal" } else { "external" }
                )))
            }
            ("external", _) => false,
            ("internal", _) => true,
            _ => return Err(Error::Invalid("thread kind must be auto, external or internal".into())),
        };
        let side = if internal { ThreadSide::Internal } else { ThreadSide::External };
        let hand = if options.left { Hand::Left } else { Hand::Right };
        let get = |key: &str| numbers.iter().find(|(k, _)| *k == key).map(|(_, n)| n).expect("every key");
        let typed = |key: &str| get(key).input().map(Value::typed);
        let pitch = match by_standard(get("pitch"))? {
            ByStandard::Standard => ThreadPitch::Standard,
            ByStandard::Given(value) => ThreadPitch::Given(value),
        };
        let depth = if standard == ThreadStandard::Custom { by_standard(get("depth"))? } else { ByStandard::Standard };
        let record = ThreadFeature {
            source: source.into(),
            rim: self.selection(source, Element::Edges, &Sel::Ids(vec![*id]))?.0,
            size: ThreadSize {
                standard,
                nominal: typed("nominal")?,
                pitch,
                fit: typed("fit")?,
                crest_radius: by_standard(get("crest_r"))?,
                root_radius: by_standard(get("root_r"))?,
                profile_angle: typed("angle")?,
                depth,
                starts: typed("starts")?,
                hand,
                side,
            },
            run: HelixRun { length: typed("length")?, lead_in: typed("lead_in")?, lead_out: typed("lead_out")? },
        };
        let spec = ThreadSpec {
            standard,
            nominal: Length::mm(values["nominal"]),
            pitch: if values["pitch"] > 0.0 { Pitch::Given(Length::mm(values["pitch"])) } else { Pitch::Standard },
            starts: values["starts"] as u32,
            hand,
            side,
            fit: Length::mm(values["fit"]),
            crest_radius: (values["crest_r"] > 0.0).then(|| Length::mm(values["crest_r"])),
            root_radius: (values["root_r"] > 0.0).then(|| Length::mm(values["root_r"])),
            custom: CustomProfile {
                depth: (values["depth"] > 0.0).then(|| Length::mm(values["depth"])),
                angle: Angle::degrees(values["angle"]),
            },
        };
        let name = options.name.clone();
        let (node, rebuild) =
            self.create_feature(self.body_owner(source), FeatureKind::Thread(record), name.as_deref(), "thread", json!({"name":name}))?;
        let g = spec.geometry_in(Some(Length::mm(2.0 * radius)));
        let [major, pitch_d, minor] = basic_diameters(&spec, g.major.mm, g.pitch_diameter.mm, g.minor.mm, g.pitch.mm);
        let given = options.fit.is_some();
        Ok(ThreadResult {
            body: node,
            name: self.node_name(node),
            source: source.into(),
            edge: *id,
            kind: if internal { "internal" } else { "external" }.into(),
            standard: standard_name(standard).into(),
            nominal: values["nominal"],
            pitch: g.pitch.mm,
            lead: g.lead.mm,
            basic_major_diameter: major,
            basic_pitch_diameter: pitch_d,
            basic_minor_diameter: minor,
            fit: values["fit"],
            fit_reason: if given { "Explicit fit".into() } else { "App default 0.2 mm".into() },
            radial_relief: spec.radial_relief().mm,
            length: values["length"],
            available_length: cylinder.map(|c| (c.span.to - c.span.from).length()),
            rebuild,
        })
    }
}
