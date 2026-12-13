//! Native Part clones and copies: the app's tree actions Make a clone (`AssemblyOp::Clone`,
//! `qymcad-ops/src/assembly/tree.rs:185`) and Copy then Paste of a Part (`PasteOp::Components`,
//! `qymcad-ops/src/paste/mod.rs:138`). Both stand the new Part beside its source; a typed position is a placement after.

use crate::assembly::{made_component, placement_of, PartRef, PartRotation};
use crate::error::Error;
use crate::error::Result;
use crate::info::clone_source;
use crate::session::{words, Session};
use qymcad_doc::{AnyId, ComponentRec, Grounding, Id as NativeId};
use qymcad_ops::{AssemblyOp, ClipHow, CloneComponent, OpRequest, PasteComponents, PasteOp, PlaceComponent};
use qymcad_phrase::Said;
use serde_json::{json, Value};

impl Session {
    /// The app's tree Copy then Paste of a Part into the root: a deep copy of every body with an independent recipe
    /// (`qymcad_doc::clone_subtree`, the clipboard's graft). Formulas are copied verbatim, so global parameters still
    /// drive the copy. Joints are not copied. The copy stands beside its source, as the app pastes it.
    pub fn part_copy(
        &mut self,
        source: &PartRef,
        name: &str,
        translation_mm: Option<[f64; 3]>,
        rotation: Option<&PartRotation>,
    ) -> Result<Value> {
        let src = self.root_child(source)?;
        let placement = derived_placement(translation_mm, rotation)?;
        if placement.is_some() && self.component_record(src)?.grounding == Grounding::Grounded {
            return Err(Error::Assembly(format!(
                "part {} is grounded and its copy is grounded too, so translation_mm is refused (part_place places free Parts only)",
                src.raw()
            )));
        }
        let args = json!({"source": src.raw(), "name": name, "translation_mm": translation_mm, "rotation": rotation});
        let before: Vec<_> = self.result_bodies().into_iter().filter(|b| b.owner_part == Some(src.raw())).map(|b| b.body_id()).collect();
        self.edit_group("part_copy", args, |s| {
            let request = {
                let read = s.native.read();
                let doc = read.doc();
                let graft = qymcad_doc::clone_subtree(&doc, src, read.derived().names())
                    .map_err(|refusal| Error::Invalid(words().say(&refusal.phrase())))?;
                OpRequest::Paste(PasteOp::Components(Box::new(PasteComponents {
                    grafts: vec![graft],
                    into: doc.root(),
                    how: ClipHow::Copy,
                })))
            };
            let made = s.run(&request)?;
            let part = s.root_child_made(&made)?;
            s.finish_derived(part, name, placement)?;
            let copied: Vec<_> = s.result_bodies().into_iter().filter(|b| b.owner_part == Some(part.raw())).map(|b| b.body_id()).collect();
            let mut out = s.derived_result(part);
            out["copied_from"] = json!(src.raw());
            out["body_map"] = json!(before.iter().zip(&copied).map(|(a, b)| json!([a, b])).collect::<Vec<_>>());
            Ok(out)
        })
    }

    /// The app's Make a clone: a new Part whose one node repeats the source Part's body, so every edit of the source
    /// reaches it; a clone of a clone repeats the original. It stands beside the source, as the app places it.
    pub fn part_instance(
        &mut self,
        source: &PartRef,
        name: &str,
        translation_mm: Option<[f64; 3]>,
        rotation: Option<&PartRotation>,
    ) -> Result<Value> {
        let src = self.root_child(source)?;
        let placement = derived_placement(translation_mm, rotation)?;
        let args = json!({"source": src.raw(), "name": name, "translation_mm": translation_mm, "rotation": rotation});
        self.edit_group("part_instance", args, |s| {
            let into = s.native.read().doc().root();
            let made = s.assembly_run(&OpRequest::Assembly(AssemblyOp::Clone(CloneComponent { source: src, into })))?;
            let part = made_component(&made)?;
            s.finish_derived(part, name, placement)?;
            Ok(s.derived_result(part))
        })
    }

    /// The component a paste made directly in the root.
    fn root_child_made(&self, made: &[AnyId]) -> Result<NativeId<ComponentRec>> {
        let read = self.native.read();
        let doc = read.doc();
        made.iter()
            .find_map(|id| match id {
                AnyId::Component(c) if doc.components().get(*c).and_then(|c| c.parent) == Some(doc.root()) => Some(*c),
                _ => None,
            })
            .ok_or_else(|| Error::Internal("QymCAD pasted no Part".into()))
    }

    /// The name typed and the placement asked of a Part a clone or a copy made.
    fn finish_derived(&mut self, part: NativeId<ComponentRec>, name: &str, placement: Option<qymcad_math::Placement>) -> Result<()> {
        self.name_component(part, name.trim())?;
        if let Some(placement) = placement {
            self.assembly_run(&OpRequest::Assembly(AssemblyOp::Place(PlaceComponent { component: part, placement })))?;
        }
        Ok(())
    }

    fn derived_result(&self, part: NativeId<ComponentRec>) -> Value {
        let mut out = self.part_result(part, true);
        let source = clone_source(&self.native.read().doc(), part).map(NativeId::raw);
        out["part"]["instance_of"] = json!(source);
        out
    }
}

fn derived_placement(translation_mm: Option<[f64; 3]>, rotation: Option<&PartRotation>) -> Result<Option<qymcad_math::Placement>> {
    match (translation_mm, rotation) {
        (None, Some(_)) => Err(Error::Assembly("rotation requires translation_mm".into())),
        (None, None) => Ok(None),
        (Some(t), r) => placement_of(t, r).map(Some),
    }
}
