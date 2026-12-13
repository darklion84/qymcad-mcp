//! Surface tools that consume their inputs: the app's Replace face, Stitch and Trim records
//! (`qymcad-part/src/dress/sheets.rs`), with re-picks. Replace face swaps faces of a solid for a sheet that closes them,
//! Stitch joins sheets into one body (a solid when they close a shell, as the app's kernel gives it), Trim keeps the
//! piece of a sheet nearest a part-local point.

use crate::error::{Error, Result};
use crate::session::{words, Rebuild, Session};
use crate::surfaces::stitch_tolerance;
use crate::topology::{Sel, TopoId};
use crate::value::Num;
use crate::{BodyId, Id};
use qymcad_doc::{FeatureKind, Node, StitchFeature, SurfaceReplaceFeature, TrimFeature};
use qymcad_math::Point3;
use qymcad_rebuild::{BodyKey, Sheetness};
use serde_json::json;

impl Session {
    /// A body a node takes as an input: current (or consumed by `node` itself, the node being re-picked), built before
    /// `node`.
    fn live_input(&self, body: BodyId, node: Option<qymcad_doc::Id<Node>>) -> Result<BodyKey> {
        let key = self.body_key(body)?;
        let consumer = self.native.read().derived().body(key).and_then(|b| b.consumed_by);
        if consumer.is_some() && consumer != node {
            return Err(Error::Invalid(format!("body {body} was consumed by a later feature")));
        }
        if let Some(node) = node {
            let order = self.native.read().doc().timeline().order().to_vec();
            let at = |id: qymcad_doc::Id<Node>| order.iter().position(|n| *n == id);
            if at(key.node) >= at(node) {
                return Err(Error::Invalid(format!("body {body} is built after feature {}, which cannot take it", node.raw())));
            }
        }
        Ok(key)
    }

    /// A sheet body that Replace face, Stitch or Trim takes (`what` names the role in refusals).
    fn sheet_input(&self, body: BodyId, node: Option<qymcad_doc::Id<Node>>, what: &str) -> Result<BodyKey> {
        let key = self.live_input(body, node)?;
        let sheet = self.native.read().derived().body(key).map(|b| b.sheet);
        if sheet != Some(Sheetness::Sheet) {
            return Err(Error::Invalid(format!(
                "body {body} is a solid; {what} must be a sheet (a surface: face_copy, offset_surface, loft surface:true)"
            )));
        }
        Ok(key)
    }

    /// The solid whose faces Replace face drops: the usual source body, which must not be a sheet.
    fn solid_to_replace(&self, body: Option<BodyId>) -> Result<BodyKey> {
        let source = self.modifier_source(body)?;
        if self.is_native_sheet(source) {
            return Err(Error::Invalid(format!(
                "body {} is a sheet; `body` is the solid whose faces are replaced, the sheet goes in `surface`",
                BodyId::from(source)
            )));
        }
        Ok(source)
    }

    /// Replace faces of a solid with a sheet (the app's Replace face): the solid and the sheet are consumed, the node's
    /// body is a new solid. Returns the node (also the body's id), the face ids and the report.
    pub fn surface_replace(
        &mut self,
        body: Option<BodyId>,
        faces: &Sel,
        surface: BodyId,
        name: Option<&str>,
    ) -> Result<(Id, Vec<TopoId>, Rebuild)> {
        let source = self.solid_to_replace(body)?;
        let surface = self.sheet_input(surface, None, "`surface`")?;
        let (faces, ids) = self.surface_faces(source, faces, "replace")?;
        let spec = FeatureKind::SurfaceReplace(SurfaceReplaceFeature { source: source.into(), faces, surface: surface.into() });
        let made = self.create_feature(self.body_owner(source), spec, name, "surface_replace", json!({"name":name}));
        let (id, report) = made.map_err(not_closed)?;
        Ok((id, ids, report))
    }

    /// Re-pick the faces and/or the sheet of an existing Replace face node, rebuilding what depends on it (the app's edit
    /// mode changes either). `ids` are the faces the node holds afterwards: the stored ones when only the sheet changes.
    pub fn repick_surface_replace(
        &mut self,
        feature: Id,
        faces: Option<&Sel>,
        surface: Option<BodyId>,
    ) -> Result<(Id, Vec<TopoId>, Rebuild)> {
        let (node, kind) = self.surface_node(feature, "surface_replace")?;
        let FeatureKind::SurfaceReplace(mut spec) = kind else { unreachable!("checked kind") };
        let source = BodyKey::from(spec.source);
        let ids = match faces {
            Some(sel) => {
                let (reference, ids) = self.surface_faces(source, sel, "replace")?;
                spec.faces = reference;
                ids
            }
            None => self.stored_faces(&spec.faces, source)?,
        };
        if let Some(surface) = surface {
            spec.surface = self.sheet_input(surface, Some(node), "`surface`")?.into();
        }
        self.change_finish(node, FeatureKind::SurfaceReplace(spec), "surface_replace").map_err(not_closed)?;
        Ok((feature, ids, self.current_rebuild()))
    }

    /// The ids a stored face reference resolves to on `source` now.
    fn stored_faces(&self, reference: &qymcad_doc::TopoRef, source: BodyKey) -> Result<Vec<TopoId>> {
        let resolved = self.native.read().derived().resolve(reference, source).map_err(|error| {
            Error::Invalid(format!(
                "the stored faces do not resolve on body {}: {}",
                BodyId::from(source),
                words().say(&qymcad_phrase::Said::phrase(&error))
            ))
        })?;
        Ok(resolved.into_iter().map(TopoId::from).collect())
    }

    /// The sheets a Stitch takes, in the order given (the first is the lineage): at least two, each once, none a solid.
    fn stitch_parts(&self, parts: &[BodyId], node: Option<qymcad_doc::Id<Node>>) -> Result<Vec<BodyKey>> {
        if parts.len() < 2 {
            return Err(Error::Invalid("stitch needs at least two sheets in `parts`".into()));
        }
        let mut seen: Vec<BodyKey> = Vec::new();
        for part in parts {
            let key = self.body_key(*part)?;
            if seen.contains(&key) {
                return Err(Error::Invalid(format!("body {part} is listed twice in `parts`")));
            }
            seen.push(self.sheet_input(*part, node, "every part of a stitch")?);
        }
        Ok(seen)
    }

    /// Stitch sheets into one body (the app's Stitch): every part is consumed; the result is a SOLID when the app's kernel
    /// closes a shell, otherwise a sheet. `tol` is a feature dimension (`tol`), 1e-6..10 mm. Returns the node (also the
    /// body's id).
    pub fn stitch(&mut self, parts: &[BodyId], tol: &Num, name: Option<&str>) -> Result<(Id, Rebuild)> {
        let parts = self.stitch_parts(parts, None)?;
        stitch_tolerance(self.eval_num(tol)?)?;
        let owner = self.body_owner(parts[0]);
        let spec = FeatureKind::Stitch(StitchFeature {
            sheets: parts.into_iter().map(Into::into).collect(),
            tolerance: qymcad_doc::Value::typed(tol.input()?),
        });
        self.edit_group("stitch", json!({"name":name}), |s| {
            let (id, report) = s.create_feature(owner, spec, name, "stitch", json!(null))?;
            s.collapsed_stitch(id)?;
            Ok((id, report))
        })
    }

    /// F-198, as QymCAD 0.2 still shows it: a tolerance wider than the gap between two sheets glues them into a SOLID
    /// that encloses nothing (two parallel 60 x 40 sheets 5 apart at tolerance 5.1: kernel volume 4000 mm³, area 4800
    /// mm², green). A solid's kernel volume and the volume its own display mesh encloses agree within the mesh's error;
    /// here they do not. Measured on the result, never built: the stitch is refused and rolled back.
    fn collapsed_stitch(&mut self, feature: Id) -> Result<()> {
        self.refresh_volumes();
        let read = self.native.read();
        let Some((key, body)) = read.derived().bodies().iter().find(|(key, _)| key.node.raw() == feature && key.slot.index == 0) else {
            return Ok(());
        };
        let Some(kernel) = self.volumes.get(key).copied().filter(|_| body.sheet == Sheetness::Solid) else {
            return Ok(());
        };
        let mesh: f64 = body
            .built
            .mesh()
            .placed_triangles()
            .map(|t| {
                let [a, b, c] = t.corners;
                (a.x * (b.y * c.z - b.z * c.y) - a.y * (b.x * c.z - b.z * c.x) + a.z * (b.x * c.y - b.y * c.x)) / 6.0
            })
            .sum();
        let (kernel, mesh) = (kernel.abs(), mesh.abs());
        if (kernel - mesh).abs() <= 0.05 * kernel.max(mesh) + 1e-6 {
            return Ok(());
        }
        Err(Error::Invalid(format!(
            "the stitch gave a solid that is not one (kernel volume {kernel:.1} mm3, its faces enclose {mesh:.1} mm3): most likely the tolerance is wider than the gap between the sheets' edges, so it joined sheets that do not meet; use a smaller `tolerance` (F-198)"
        )))
    }

    /// Replace the sheets of an existing Stitch node; the tolerance formula stays.
    pub fn repick_stitch(&mut self, feature: Id, parts: &[BodyId]) -> Result<(Id, Rebuild)> {
        let (node, kind) = self.surface_node(feature, "stitch")?;
        let FeatureKind::Stitch(mut spec) = kind else { unreachable!("checked kind") };
        spec.sheets = self.stitch_parts(parts, Some(node))?.into_iter().map(Into::into).collect();
        self.edit_group("stitch", json!({"feature":feature}), |s| {
            s.change_finish(node, FeatureKind::Stitch(spec), "stitch")?;
            s.collapsed_stitch(feature)
        })?;
        Ok((feature, self.current_rebuild()))
    }

    /// The body that cuts: a solid or a sheet (the app takes either), live, built before the node, not the trimmed sheet
    /// itself and in the same Part as it (the kernel works in one part-local frame).
    fn trim_tool(&self, tool: BodyId, sheet: BodyKey, node: Option<qymcad_doc::Id<Node>>) -> Result<BodyKey> {
        let key = self.live_input(tool, node)?;
        if key == sheet {
            return Err(Error::Invalid(format!("body {tool} cannot trim itself; `tool` is another body that cuts the sheet")));
        }
        if self.body_owner(key) != self.body_owner(sheet) {
            return Err(Error::Invalid(format!("the sheet {} and the tool {tool} must belong to the same part", BodyId::from(sheet))));
        }
        Ok(key)
    }

    /// Trim a sheet by a body (the app's Trim): the piece of `body` nearest to `keep` stays, as a NEW sheet; `body` is
    /// consumed, the tool is not. `keep` is part-local, as the app stores it. Returns the node (also the new sheet's id)
    /// and the report.
    pub fn trim(&mut self, body: BodyId, tool: BodyId, keep: [f64; 3], name: Option<&str>) -> Result<(Id, Rebuild)> {
        let sheet = self.sheet_input(body, None, "the body to trim")?;
        let tool = self.trim_tool(tool, sheet, None)?;
        let keep = trim_keep(keep)?;
        let spec = FeatureKind::Trim(TrimFeature { sheet: sheet.into(), tool: tool.into(), keep });
        self.create_feature(self.body_owner(sheet), spec, name, "trim", json!({"name":name}))
    }

    /// Re-pick the sheet, the tool and/or the keep point of an existing Trim node (the app's edit mode sets all three
    /// together, so a new sheet needs its own `keep`).
    pub fn repick_trim(
        &mut self,
        feature: Id,
        body: Option<BodyId>,
        tool: Option<BodyId>,
        keep: Option<[f64; 3]>,
    ) -> Result<(Id, Rebuild)> {
        let (node, kind) = self.surface_node(feature, "trim")?;
        let FeatureKind::Trim(mut spec) = kind else { unreachable!("checked kind") };
        if body.is_some() && keep.is_none() {
            return Err(Error::Invalid("a new sheet needs its own `keep`: the old point lies on the old sheet".into()));
        }
        let sheet = match body {
            Some(body) => self.sheet_input(body, Some(node), "the body to trim")?,
            None => spec.sheet.into(),
        };
        let tool = self.trim_tool(tool.unwrap_or_else(|| BodyKey::from(spec.tool).into()), sheet, Some(node))?;
        if let Some(keep) = keep {
            spec.keep = trim_keep(keep)?;
        }
        (spec.sheet, spec.tool) = (sheet.into(), tool.into());
        self.change_finish(node, FeatureKind::Trim(spec), "trim")?;
        Ok((feature, self.current_rebuild()))
    }
}

/// The point that says which piece of a trimmed sheet stays: three finite numbers, in the Part's own frame (the frame the
/// app stores, `TrimFeature::keep`).
fn trim_keep(keep: [f64; 3]) -> Result<Point3> {
    if keep.iter().all(|c| c.is_finite()) {
        Ok(Point3 { x: keep[0], y: keep[1], z: keep[2] })
    } else {
        Err(Error::Invalid(format!("trim `keep` must be three finite numbers, got {keep:?}")))
    }
}

/// The app's refusal of a sheet that leaves edges of the opening free, said as the old server's pre-check said it (the
/// app's tool restates the same kernel refusal, `qymcad-part/src/dress/sheets.rs:240-249`).
fn not_closed(error: Error) -> Error {
    match error {
        Error::Rebuild(lines) if lines.iter().any(|line| line.contains("does not close the opening")) => Error::Rebuild(
            lines
                .into_iter()
                .map(|line| {
                    if line.contains("does not close the opening") {
                        format!("the sheet does not close what it replaces: {line}")
                    } else {
                        line
                    }
                })
                .collect(),
        ),
        other => other,
    }
}
