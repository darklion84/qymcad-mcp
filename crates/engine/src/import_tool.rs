//! STEP and IGES solids brought in through the app's import door (`import_files.rs`): every solid of the file lands as
//! a part with its import node, in the file's tree; the original bytes are embedded by that step.

use crate::error::Error;
use crate::error::Result;
use crate::session::{words, NodeIssue, Rebuild, Session};
use crate::Id;
use qymcad_doc::{AnyId, ComponentRec, FeatureKind, Id as NativeId, Name, Node};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// The largest STEP or IGES file read. QymCAD 0.2 itself reads any size (`qymcad-session/src/import.rs:279`).
pub(crate) const MAX_EXACT_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone, Debug, Serialize)]
pub struct ImportedBody {
    pub body: Id,
    pub name: String,
    /// Localised native body label, independent of the imported component label.
    pub body_name: String,
    pub solid: u32,
    pub scale: f64,
    #[serde(rename = "volume_mm3")]
    pub volume: f64,
    #[serde(serialize_with = "crate::session::serialize_coordinates")]
    pub bbox: [f64; 6],
}

#[derive(Clone, Debug, Serialize)]
pub struct ImportResult {
    pub source: Id,
    pub feature: Id,
    pub bodies: Vec<ImportedBody>,
    pub warnings: Vec<crate::session::NodeIssue>,
    pub rebuild: Rebuild,
}

/// What a landing made: the embedded file, the component at its top, and its body nodes in timeline order.
pub(crate) struct Landed {
    pub(crate) source: Id,
    pub(crate) top: Id,
    pub(crate) nodes: Vec<NativeId<Node>>,
}

impl Session {
    pub fn import(&mut self, path: &Path, scale: f64, solids: Option<&[u32]>, name: Option<&str>) -> Result<ImportResult> {
        match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
            Some("step" | "stp" | "iges" | "igs") => {}
            _ => return Err(Error::Invalid("import path must end in .step, .stp, .iges or .igs".into())),
        }
        let bytes = crate::import_files::read_checked(path, "import source", MAX_EXACT_BYTES)?;
        if qymcad_io::format_of_extension(&path.extension().unwrap_or_default().to_string_lossy())
            .is_some_and(|format| format.id == qymcad_io::FormatId::Step)
        {
            crate::import_files::refuse_step_external_references(
                &bytes,
                &format!("import source {}", path.display()),
                "the document is unchanged; export the assembly as one STEP file that holds its parts and import that",
            )?;
        }
        if !(scale.is_finite() && scale > 0.0) {
            return Err(Error::Invalid(format!("scale must be finite and positive, got {scale}")));
        }
        let name = Self::given_name(name)?;
        let wanted: Option<BTreeSet<u32>> = match solids {
            Some([]) => return Err(Error::Invalid("solids must contain at least one source index".into())),
            Some(values) => Some(values.iter().copied().collect()),
            None => None,
        };
        let (stage, staged) = crate::import_files::stage(self, path, &bytes, &[])?;
        let arguments = serde_json::json!({"path": path, "scale": scale, "solids": solids, "name": name});
        let result = self.edit_group("import", arguments, |s| {
            let landed = s.land_model(path, &staged, scale);
            s.drop_pending();
            let (made, warned) = landed?;
            let landed = s.name_landing(&made, name)?;
            let indexes = s.landed_solids(&landed.nodes);
            if let Some(wanted) = &wanted {
                let have: BTreeSet<u32> = indexes.values().copied().collect();
                if let Some(bad) = wanted.iter().find(|index| !have.contains(index)) {
                    return Err(Error::Invalid(format!("solid index {bad} does not exist in the imported tree")));
                }
                if *wanted != have {
                    return Err(Error::Invalid(
                        "importing a subset of the solids is not available in QymCAD 0.2: it lands every solid of the file; pass no solids"
                            .into(),
                    ));
                }
            }
            s.refresh_volumes();
            let rebuild = s.current_rebuild();
            let mut bodies = Vec::new();
            for node in &landed.nodes {
                let report = rebuild
                    .bodies
                    .iter()
                    .find(|body| body.id == node.raw() && body.slot == 0)
                    .ok_or_else(|| Error::Internal(format!("imported node {} built no body", node.raw())))?;
                let volume = report.volume.ok_or_else(|| Error::Internal(format!("imported body {} has no exact volume", node.raw())))?;
                bodies.push(ImportedBody {
                    body: node.raw(),
                    name: report.name.clone(),
                    body_name: report.body_name.clone(),
                    solid: indexes.get(node).copied().unwrap_or_default(),
                    scale,
                    volume,
                    bbox: report.bbox_world,
                });
            }
            let mut warnings = rebuild.warnings.clone();
            warnings.extend(warned.into_iter().map(|message| NodeIssue { node: landed.top, name: s.node_name(landed.top), message }));
            Ok(ImportResult { source: landed.source, feature: landed.top, bodies, warnings, rebuild })
        });
        drop(stage);
        result
    }

    /// The file's solid index each body node of a landing brings: its own (an import node) or that of the part it
    /// repeats (an instance node).
    fn landed_solids(&self, nodes: &[NativeId<Node>]) -> BTreeMap<NativeId<Node>, u32> {
        let read = self.native.read();
        let doc = read.doc();
        let of_part: BTreeMap<NativeId<ComponentRec>, u32> = doc
            .timeline()
            .in_order()
            .filter_map(|node| match &node.kind {
                FeatureKind::Import(import) => Some((node.part, import.solid.index)),
                _ => None,
            })
            .collect();
        doc.timeline()
            .in_order()
            .filter(|node| nodes.contains(&node.id))
            .filter_map(|node| {
                let index = match &node.kind {
                    FeatureKind::Import(import) => Some(import.solid.index),
                    FeatureKind::Instance(instance) => of_part.get(&instance.source).copied(),
                    _ => None,
                }?;
                Some((node.id, index))
            })
            .collect()
    }

    /// Names what a landing made the 0.1.1 way: a name asked for goes to the component at the top (the part of a single
    /// body, else the file's group) and every body node takes the name of its part, so a body is addressed by the name
    /// the tree shows for it. Each rename is a native step of the same call.
    pub(crate) fn name_landing(&mut self, made: &[AnyId], name: Option<&str>) -> Result<Landed> {
        let source = made.iter().find_map(|id| if let AnyId::Source(id) = id { Some(id.raw()) } else { None });
        let components: Vec<NativeId<ComponentRec>> =
            made.iter().filter_map(|id| if let AnyId::Component(id) = id { Some(*id) } else { None }).collect();
        let top = {
            let read = self.native.read();
            let doc = read.doc();
            components
                .iter()
                .copied()
                .find(|id| doc.component(*id).and_then(|c| c.parent).is_none_or(|parent| !components.contains(&parent)))
                .ok_or_else(|| Error::Internal("QymCAD landed no component".into()))?
        };
        let bodies: Vec<NativeId<ComponentRec>> = {
            let read = self.native.read();
            let doc = read.doc();
            doc.timeline().in_order().filter(|node| made.contains(&AnyId::Node(node.id))).map(|node| node.part).collect()
        };
        if let Some(name) = name {
            self.rename_landed(AnyId::Component(top), name)?;
            // A file of one solid names its body: the part it lands as takes the name too, under a group of the file's
            // tree as well (0.1.1 reported the body under the name asked for).
            if let [part] = bodies.as_slice() {
                if *part != top {
                    self.rename_landed(AnyId::Component(*part), name)?;
                }
            }
        }
        let parts: Vec<(NativeId<Node>, String)> = {
            let read = self.native.read();
            let doc = read.doc();
            doc.timeline()
                .in_order()
                .filter(|node| made.contains(&AnyId::Node(node.id)))
                .map(|node| (node.id, words().name(&qymcad_doc::display_name(&doc, AnyId::Component(node.part)))))
                .collect()
        };
        for (node, part) in &parts {
            if *part != self.native_node_name(*node) {
                self.rename_landed(AnyId::Node(*node), part)?;
            }
        }
        let source = source.ok_or_else(|| Error::Internal("QymCAD embedded no source".into()))?;
        Ok(Landed { source, top: top.raw(), nodes: parts.into_iter().map(|(node, _)| node).collect() })
    }

    fn rename_landed(&mut self, id: AnyId, name: &str) -> Result<()> {
        let request = {
            let read = self.native.read();
            qymcad_ops::rename_request(read.doc(), id, Name::Given(name.into()), &|shown| words().name(shown))
                .ok_or_else(|| Error::Internal("QymCAD offers no rename of the imported object".into()))?
        };
        self.edit(&request, "import", serde_json::Value::Null)?;
        Ok(())
    }
}
