//! Surface tools: the app's FaceCopy and OffsetSurface nodes (ADR 0060), SurfaceReplace and Stitch (ADR 0061), Trim (ADR 0062),
//! Patch (ADR 0063).
//! FaceCopy and OffsetSurface take faces of a body (solid or sheet) and make a NEW sheet body beside it; the source is read,
//! not consumed. Several faces make ONE sheet body. SurfaceReplace swaps faces of a solid for a sheet that closes them and
//! Stitch joins sheets into one body; both consume their inputs. Faces are stored as `Ref::picks` of the resolved ids, the
//! way the app's own edit mode stores them (`apply/update.rs`).

use crate::error::Error;
use crate::error::Result;
use crate::session::Rebuild;
use crate::session::Session;
use crate::topology::Sel;
use crate::value::Num;
use crate::Id;

/// The app's Stitch tolerance field (`start_stitch_cmd`: `CmdParam::new("f-stitch-tol", "tol", 0.01, 1e-6, 10.0)`): the default and
/// the range. The kernel has no limit of its own.
pub const STITCH_TOLERANCE_DEFAULT: f64 = 0.01;

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// Copy faces into a new sheet body (the app's Copy faces). Returns the node (also the sheet's id), the face ids and the report.
    pub fn face_copy(&mut self, body: Option<Id>, faces: &Sel, name: Option<&str>) -> Result<(Id, Vec<u32>, Rebuild)> {
        Err(Error::NotPorted("face_copy"))
    }

    // PORT-STUB
    /// Move faces along their normals into a new sheet body (the app's Offset surface): outward of a solid is positive, zero is
    /// a copy in place. `dist` is a feature dimension, editable with `dimension_set`.
    pub fn offset_surface(&mut self, body: Option<Id>, faces: &Sel, dist: &Num, name: Option<&str>) -> Result<(Id, Vec<u32>, Rebuild)> {
        Err(Error::NotPorted("offset_surface"))
    }

    // PORT-STUB
    /// Span a surface over a boundary of edges (the app's Patch): a NEW sheet body of one face, `tangent` meeting the neighbouring faces
    /// smoothly instead of flat. The source is not consumed. Returns the node (also the sheet's id), the edge ids and the report.
    pub fn patch(&mut self, body: Option<Id>, edges: &Sel, tangent: bool, name: Option<&str>) -> Result<(Id, Vec<u32>, Rebuild)> {
        Err(Error::NotPorted("patch"))
    }

    // PORT-STUB
    /// Replace the faces of an existing FaceCopy node, rebuilding what depends on it.
    pub fn repick_face_copy(&mut self, feature: Id, faces: &Sel) -> Result<(Id, Vec<u32>, Rebuild)> {
        Err(Error::NotPorted("repick_face_copy"))
    }

    // PORT-STUB
    /// Replace the faces of an existing OffsetSurface node; the distance formula stays.
    pub fn repick_offset_surface(&mut self, feature: Id, faces: &Sel) -> Result<(Id, Vec<u32>, Rebuild)> {
        Err(Error::NotPorted("repick_offset_surface"))
    }

    // PORT-STUB
    /// Re-pick the edges and/or the mode of an existing Patch node (the app's edit mode sets both). `ids` are empty when only the
    /// mode changes.
    pub fn repick_patch(&mut self, feature: Id, edges: Option<&Sel>, tangent: Option<bool>) -> Result<(Id, Vec<u32>, Rebuild)> {
        Err(Error::NotPorted("repick_patch"))
    }

    // PORT-STUB
    /// Replace the sheets of an existing Stitch node; the tolerance formula stays.
    pub fn repick_stitch(&mut self, feature: Id, parts: &[Id]) -> Result<(Id, Rebuild)> {
        Err(Error::NotPorted("repick_stitch"))
    }

    // PORT-STUB
    /// Re-pick the faces and/or the sheet of an existing SurfaceReplace node, rebuilding what depends on it (the app's edit mode
    /// changes either). `ids` are the faces the node holds afterwards: the stored ones when only the sheet changes.
    pub fn repick_surface_replace(&mut self, feature: Id, faces: Option<&Sel>, surface: Option<Id>) -> Result<(Id, Vec<u32>, Rebuild)> {
        Err(Error::NotPorted("repick_surface_replace"))
    }

    // PORT-STUB
    /// Re-pick the sheet, the tool and/or the keep point of an existing Trim node (the app's edit mode sets all three together, so a
    /// new sheet needs its own `keep`).
    pub fn repick_trim(&mut self, feature: Id, body: Option<Id>, tool: Option<Id>, keep: Option<[f64; 3]>) -> Result<(Id, Rebuild)> {
        Err(Error::NotPorted("repick_trim"))
    }

    // PORT-STUB
    /// Stitch sheets into one body (the app's Stitch): every part is consumed; the result is a SOLID when the sheets close a
    /// shell, otherwise a sheet. `tol` is a feature dimension (`tol`), 1e-6..10 mm. Returns the node (also the body's id).
    pub fn stitch(&mut self, parts: &[Id], tol: &Num, name: Option<&str>) -> Result<(Id, Rebuild)> {
        Err(Error::NotPorted("stitch"))
    }

    // PORT-STUB
    /// Replace faces of a solid with a sheet (the app's Replace face): `src` and `surface` are consumed, the node's body is a
    /// new solid. Returns the node (also the body's id), the face ids and the report.
    pub fn surface_replace(&mut self, body: Option<Id>, faces: &Sel, surface: Id, name: Option<&str>) -> Result<(Id, Vec<u32>, Rebuild)> {
        Err(Error::NotPorted("surface_replace"))
    }

    // PORT-STUB
    /// Trim a sheet by a body (the app's Trim): the piece of `body` nearest to `keep` stays, as a NEW sheet; `body` is consumed, the
    /// tool is not. `keep` is part-local. Returns the node (also the new sheet's id) and the report.
    pub fn trim(&mut self, body: Id, tool: Id, keep: [f64; 3], name: Option<&str>) -> Result<(Id, Rebuild)> {
        Err(Error::NotPorted("trim"))
    }
}
