//! Native Part clones and copies: the app's tree actions Make a clone (`AssemblyOp::Clone`,
//! `qymcad-ops/src/assembly/tree.rs:185`) and Copy then Paste of a Part (`PasteOp::Components`,
//! `qymcad-ops/src/paste/mod.rs:138`). Both stand the new Part beside its source; a typed position is a placement after.

use crate::assembly::{made_component, part_name, placement_of, PartRef, PartRotation};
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
        // R5-15: the name check of part_new and rename, before the copy is made
        part_name(name)?;
        let placement = derived_placement(translation_mm, rotation)?;
        if placement.is_some() && self.component_record(src)?.grounding == Grounding::Grounded {
            return Err(Error::Assembly(format!(
                "part {} is grounded and its copy is grounded too, so translation_mm is refused (part_place places free Parts only)",
                src.raw()
            )));
        }
        self.refuse_copy_past_marker(src)?;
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
            if copied.len() != before.len() {
                return Err(Error::Internal(format!(
                    "the copy of Part {} holds {} bodies where the source holds {}; nothing was changed",
                    src.raw(),
                    copied.len(),
                    before.len()
                )));
            }
            s.copy_body_marks(src, part)?;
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
        part_name(name)?;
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

    /// R5-9: the app's paste copies every operation of the Part and not its rollback marker, so a copy of a Part whose
    /// marker puts operations aside builds them all: it would not be the Part as it stands, and its bodies would not
    /// pair with the source's. Refused before anything is made.
    fn refuse_copy_past_marker(&self, src: NativeId<ComponentRec>) -> Result<()> {
        let read = self.native.read();
        let timeline = read.doc().timeline();
        let aside = timeline.in_order().filter(|node| node.part == src && timeline.put_aside(node.id)).count();
        if aside == 0 {
            return Ok(());
        }
        Err(Error::Assembly(format!(
            "the rollback marker of Part {} puts {aside} operations aside, and QymCAD 0.2 copies a Part with all its operations and without its marker, so the copy would build them; part_copy refused, the document is unchanged; move the marker to the end first (part_select the Part, then history_rollback position \"end\")",
            src.raw()
        )))
    }

    /// R5-10: the app's paste copies node names and colours but not the body marks (`body_marks`: a body's own name
    /// and its hidden tick); they are written on the copy's bodies through the app's own doors. R7-16: every mark of a
    /// node of the source, a consumed body's too, so a body that comes back in the copy (its consumer deleted) keeps
    /// it: the graft puts the copied nodes in, in their order (`qymcad_doc::graft`), so the source's n-th node is the
    /// copy's n-th, and a body is the same slot of it.
    fn copy_body_marks(&mut self, src: NativeId<ComponentRec>, copy: NativeId<ComponentRec>) -> Result<()> {
        use qymcad_doc::{BodyRef, Visibility};
        use qymcad_ops::{RenameBody, TimelineOp, VisibilityTarget};
        let mut requests = Vec::new();
        {
            let read = self.native.read();
            let doc = read.doc();
            let nodes = |part| {
                doc.timeline().in_order().filter(|node| node.part == part).map(|node| (node.id, node.kind.code())).collect::<Vec<_>>()
            };
            let (from, to) = (nodes(src), nodes(copy));
            if from.len() != to.len() || from.iter().zip(&to).any(|(a, b)| a.1 != b.1) {
                return Err(Error::Internal(format!(
                    "the copy of Part {} does not hold the operations of its source in their order; nothing was changed",
                    src.raw()
                )));
            }
            let marks = doc.body_marks();
            for source in marks.bodies() {
                let Some(at) = from.iter().position(|(node, _)| *node == source.node) else { continue };
                let copy = BodyRef { node: to[at].0, slot: source.slot };
                if let Some(name) = marks.name(source).filter(|name| marks.name(copy) != Some(*name)) {
                    requests.push(OpRequest::Timeline(TimelineOp::RenameBody(RenameBody { body: copy, name: name.clone() })));
                }
                let hidden = marks.visibility(source);
                if hidden == Visibility::Hidden && marks.visibility(copy) != hidden {
                    requests.extend(qymcad_ops::visibility_request(doc, &[VisibilityTarget::Body(copy)], hidden));
                }
            }
        }
        for request in requests {
            self.run(&request)?;
        }
        Ok(())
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

    fn derived_result(&mut self, part: NativeId<ComponentRec>) -> Value {
        self.refresh_volumes();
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
