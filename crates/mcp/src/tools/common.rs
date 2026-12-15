//! Argument types and result formatting shared by the tool groups.

use qymcad_engine::{BaseName, BodyId, Id, PlaneRef, Rebuild, Session, TopoId};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::PathBuf;

/// An object id or the name it was given.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ObjRef {
    Id(Id),
    Name(String),
}

impl ObjRef {
    pub fn resolve(&self, s: &Session) -> Result<Id, String> {
        match self {
            ObjRef::Id(id) => s.resolve(&id.to_string()),
            ObjRef::Name(n) => s.resolve(n),
        }
        .map_err(|e| e.to_string())
    }

    /// A body by id or by name; a piece's name keeps its output slot.
    pub fn resolve_body(&self, s: &Session) -> Result<BodyId, String> {
        match self {
            ObjRef::Id(id) => s.resolve_body(&id.to_string()),
            ObjRef::Name(n) => s.resolve_body(n),
        }
        .map_err(|e| e.to_string())
    }
}

/// A current body addressed by feature id, output slot, or name.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum BodyArg {
    Id(BodyId),
    Name(String),
}

/// One flat definition per tool instead of `BodyArg` over a separate `BodyId` (tools/list budget): an id or a name,
/// or the `{node, slot}` of an output slot. Serde still judges the value.
impl JsonSchema for BodyArg {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "BodyArg".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "description": "A current body addressed by feature id, output slot, or name.",
            "anyOf": [
                { "type": ["integer", "string"] },
                {
                    "type": "object",
                    "properties": { "node": { "type": "integer" }, "slot": { "type": "integer" } },
                    "required": ["node", "slot"],
                    "additionalProperties": false
                }
            ]
        })
    }
}

impl BodyArg {
    pub fn resolve(&self, session: &Session) -> Result<BodyId, String> {
        match self {
            Self::Id(id) => Ok(*id),
            Self::Name(name) => session.resolve_body(name).map_err(err),
        }
    }
}

/// A plane: `"XY"` (normal +Z), `"XZ"` (−Y), `"YZ"` (+X); `{"plane": <datum>}`; or `{"body": <body>, "face": <face id>}`
/// for a planar face (ids from `topology`).
#[derive(Clone, Debug, JsonSchema)]
#[serde(untagged)]
pub enum PlaneArg {
    Base(BaseName),
    Datum {
        /// Datum plane id or name.
        plane: ObjRef,
    },
    Face {
        /// Body id or name.
        body: BodyArg,
        /// Planar face id from the body's current topology.
        face: TopoId,
    },
}

impl<'de> Deserialize<'de> for PlaneArg {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let bad = || serde::de::Error::custom("expected XY, XZ, YZ, a datum plane, or a body and planar face");
        match &value {
            Value::String(_) => BaseName::deserialize(&value).map(Self::Base).map_err(serde::de::Error::custom),
            Value::Object(object) if object.len() == 1 && object.contains_key("plane") => {
                let plane = ObjRef::deserialize(&object["plane"]).map_err(serde::de::Error::custom)?;
                Ok(Self::Datum { plane })
            }
            Value::Object(object) if object.len() == 2 && object.contains_key("body") && object.contains_key("face") => {
                let body = BodyArg::deserialize(&object["body"]).map_err(serde::de::Error::custom)?;
                let face = TopoId::deserialize(&object["face"]).map_err(serde::de::Error::custom)?;
                Ok(Self::Face { body, face })
            }
            _ => Err(bad()),
        }
    }
}

impl PlaneArg {
    pub fn resolve(&self, s: &Session) -> Result<PlaneRef, String> {
        Ok(match self {
            PlaneArg::Base(b) => PlaneRef::Base(*b),
            PlaneArg::Datum { plane } => PlaneRef::Plane(plane.resolve(s)?),
            PlaneArg::Face { body, face } => PlaneRef::Face { body: body.resolve(s)?, face: *face },
        })
    }
}

pub fn round(v: f64, dp: i32) -> f64 {
    let k = 10f64.powi(dp);
    let scaled = v * k;
    if !scaled.is_finite() {
        return v;
    }
    scaled.round() / k
}

/// A rebuild report: full-precision volume, rounded bounds, empty lists omitted.
pub fn rebuild_json(r: &Rebuild) -> Value {
    let mut o = json!({ "bodies": r.bodies });
    if !r.assembly.is_null() {
        o["assembly"] = r.assembly.clone();
    }
    if !r.errors.is_empty() {
        o["errors"] = json!(r.errors);
    }
    if !r.warnings.is_empty() {
        o["warnings"] = json!(r.warnings);
    }
    if !r.notes.is_empty() {
        o["notes"] = json!(r.notes);
    }
    o
}

pub fn err(e: qymcad_engine::Error) -> String {
    e.to_string()
}

/// The most items one list argument holds (entity, curve and contour ids, polyline and spline points, profile points,
/// loft sections, stitched sheets), checked before any work (U7 F1). QymCAD's own pattern counter stops at 10 000.
pub const MAX_LIST_ITEMS: usize = 1000;

/// Refuses the list argument `what` when it holds more than [`MAX_LIST_ITEMS`].
pub fn listed(what: &str, len: usize) -> Result<(), String> {
    if len > MAX_LIST_ITEMS {
        return Err(format!("`{what}` has {len} items, at most {MAX_LIST_ITEMS}"));
    }
    Ok(())
}

/// The longest `name` a tool takes, in characters (U7 F6).
pub const MAX_NAME_CHARS: usize = 256;

/// What every tool says of its `name` argument; [`name_argument`] holds every tool to it.
pub const NAME_RULE: &str = "At most 256 chars, no control chars.";

/// Tools whose `name` refers to what is already there rather than creating or setting a name (R11-6): a parameter of
/// a file written by the app may have any name. `param_set` holds a NEW parameter's name to the rule itself.
pub const NAME_REFERENCES: [&str; 2] = ["param_delete", "param_set"];

/// The rule of `rename` and `part_new` for every tool's top-level `name` (U7 F6), in one place: checked when the
/// arguments are decoded, before any work, in a single call and in a batch step alike; for the tools of
/// [`NAME_REFERENCES`], not there.
pub fn name_argument(args: &Value) -> Result<(), String> {
    let Some(name) = args.get("name").and_then(Value::as_str) else { return Ok(()) };
    check_name(name)
}

/// [`name_argument`] for one name.
pub fn check_name(name: &str) -> Result<(), String> {
    check_name_as(name, "name")
}

/// [`check_name`] for a named argument other than the top-level `name`.
pub fn check_name_as(name: &str, argument: &str) -> Result<(), String> {
    if name.chars().any(qymcad_engine::refused_in_name) {
        return Err(format!("`{argument}` must not contain Unicode control characters or characters that reorder or hide text"));
    }
    let count = name.chars().count();
    if count > MAX_NAME_CHARS {
        return Err(format!("`{argument}` is {count} characters long, at most {MAX_NAME_CHARS}"));
    }
    Ok(())
}

#[cfg(test)]
mod name_tests {
    use super::{check_name, check_name_as, MAX_NAME_CHARS};

    /// A name may not hold a character that reorders or hides text, in the words used for a control character; the
    /// joiners that Persian, the Indic scripts and emoji need stay.
    #[test]
    fn a_name_refuses_characters_that_reorder_or_hide_text() {
        for name in ["gnp\u{202E}", "a\u{200B}b", "\u{FEFF}a", "x\u{2066}", "a\u{AD}b", "a\u{E0067}"] {
            let error = check_name(name).unwrap_err();
            assert!(
                error.contains("must not contain Unicode control characters or characters that reorder or hide text"),
                "{name:?}: {error}"
            );
            assert!(check_name_as(name, "piece_names[1]").unwrap_err().contains("`piece_names[1]`"));
        }
        assert!(check_name("a\u{200C}b\u{200D}c").is_ok());
    }

    #[test]
    fn named_arguments_accept_the_limit_and_reject_one_more_character() {
        for argument in ["piece_names[2]", "dimension_name"] {
            assert!(check_name_as(&"x".repeat(MAX_NAME_CHARS), argument).is_ok());
            let error = check_name_as(&"x".repeat(MAX_NAME_CHARS + 1), argument).unwrap_err();
            assert!(error.contains(argument), "{error}");
            assert!(!error.contains("`name`"), "{error}");
        }
    }
}

/// Validate a file path an agent asked us to read or write (docs/SECURITY.md):
/// - the extension must be one of `exts` (so a confused or prompt-injected agent cannot overwrite arbitrary files
///   such as shell profiles through this server);
/// - relative paths resolve against the server's working directory;
/// - with `QYMCAD_MCP_ROOT` set, the file must lie inside that directory (symlinks resolved);
/// - the file itself and QymCAD's save companions (`<path>.tmp~`, `<path>.bak`) must not be symlinks, or a write
///   would follow the link to an arbitrary file.
pub fn checked_path(path: &str, exts: &[&str]) -> Result<PathBuf, String> {
    let p = PathBuf::from(path);
    let p = if p.is_absolute() { p } else { std::env::current_dir().map_err(|e| e.to_string())?.join(p) };
    let ext = p.extension().and_then(|e| e.to_str()).map(str::to_lowercase).unwrap_or_default();
    if !exts.contains(&ext.as_str()) {
        return Err(format!(
            "`{path}`: only {} files are allowed here",
            exts.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join(", ")
        ));
    }
    let name = p.file_name().ok_or_else(|| format!("`{path}` has no file name"))?.to_owned();
    let parent = p.parent().ok_or_else(|| format!("`{path}` has no directory"))?;
    let parent = std::fs::canonicalize(parent).map_err(|e| format!("directory of `{path}`: {e}"))?;
    if let Some(root) = std::env::var_os("QYMCAD_MCP_ROOT") {
        let root = std::fs::canonicalize(&root).map_err(|e| format!("QYMCAD_MCP_ROOT: {e}"))?;
        if !parent.starts_with(&root) {
            return Err(format!("`{path}` is outside QYMCAD_MCP_ROOT ({})", root.display()));
        }
    }
    let file = parent.join(&name);
    for candidate in [file.clone(), sibling(&file, ".tmp~"), sibling(&file, ".bak")] {
        if std::fs::symlink_metadata(&candidate).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(format!("`{}` is a symbolic link; refusing to follow it", candidate.display()));
        }
    }
    Ok(file)
}

fn sibling(file: &std::path::Path, suffix: &str) -> PathBuf {
    let mut s = file.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

#[cfg(test)]
mod tests {
    use super::round;
    use serde_json::json;

    #[test]
    fn rebuild_reporting_keeps_separate_assembly_diagnostics() {
        let assembly = json!({"healthy":false,"faulty_joints":[17],"violated_joints":[],"conflict":false});
        let report = qymcad_engine::Rebuild { assembly: assembly.clone(), ..Default::default() };
        assert_eq!(super::rebuild_json(&report)["assembly"], assembly);
    }

    #[test]
    fn rounding_a_large_finite_value_preserves_it() {
        // Rounding to six decimal places needs a factor 10^6. For 10^303 the product
        // is 10^309, beyond f64::MAX (~1.8 × 10^308), although the input is finite.
        // Its f64 spacing is much larger than 10^-6, so rounding must leave it unchanged.
        for value in [1e303, -1e303] {
            assert_eq!(round(value, 6), value, "rounding must preserve a finite value when scaling overflows");
            assert_eq!(json!(round(value, 6)), json!(value));
        }
        // 1.23456 × 10^3 rounds to 1235, then dividing by 10^3 gives 1.235.
        assert_eq!(round(1.23456, 3), 1.235);
    }
}
