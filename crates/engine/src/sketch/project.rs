//! Body edges and face outlines projected into a sketch by the app's own projection (`SketchOp::Project`): associative
//! (the curves follow the body on every rebuild), laid as ordinary geometry. The session lays edges the derived data
//! did not hold yet as a second history step of its own (STAGE0 P1.3); the call boundary groups both.

use super::native::SketchId;
use super::{ProjSource, ProjectionResult, SketchProjection};
use crate::error::Result;
use crate::session::Rebuild;
use crate::topology::{one_pick, TopoId};
use crate::{BodyId, Error, Id, Session};
use qymcad_doc::{BodyRef, EntityUse, ProjectionFollow, ProjectionRec, ProjectionSource, SketchPlane, TopoRef};
use qymcad_ops::{EdgeRef, FaceRef, ProjSource as NativeSource, ProjectInto, SketchOp};
use std::collections::BTreeSet;

/// The one picked name a projection record or a sketch seat holds, when it holds exactly one.
fn picked_name(reference: &TopoRef) -> Option<TopoId> {
    match reference.query.picked().as_slice() {
        [one] => Some(TopoId(one.name.bits())),
        _ => None,
    }
}

/// The engine's description of a stored projection source.
fn source_of(record: &ProjectionRec) -> Option<ProjSource> {
    match &record.source {
        ProjectionSource::Edge { edge, .. } => picked_name(edge).map(ProjSource::Edge),
        ProjectionSource::Face { face, .. } => picked_name(face).map(ProjSource::Face),
    }
}

/// The body a stored projection reads.
fn body_of(record: &ProjectionRec) -> BodyRef {
    match record.source {
        ProjectionSource::Edge { body, .. } | ProjectionSource::Face { body, .. } => body,
    }
}

/// Whether `record` is the projection `sketch_project` lays for `source` of `body`: the same body (node and slot), the
/// same source, following the body and laid as geometry. A fixed or construction projection of the same edge is
/// another thing, and is never reported as this one.
fn is_ours(record: &ProjectionRec, body: BodyRef, source: &ProjSource) -> bool {
    body_of(record) == body
        && source_of(record).as_ref() == Some(source)
        && record.follow == ProjectionFollow::Associative
        && record.usage == EntityUse::Geometry
}

/// The old wire spelling of a source in messages (`Edge(123)`, `Face(456)`).
fn label(source: &ProjSource) -> String {
    match source {
        ProjSource::Edge(id) => format!("Edge({id})"),
        ProjSource::Face(id) => format!("Face({id})"),
    }
}

impl Session {
    pub(super) fn project_into_sketch(
        &mut self,
        sketch: Id,
        body: BodyId,
        sources: &[ProjSource],
    ) -> Result<(ProjectionResult, Option<Rebuild>)> {
        if sources.is_empty() {
            return Err(Error::Invalid("projection selection resolved to nothing".into()));
        }
        let id = self.sketch_id(sketch)?;
        let key = self.body_key(body).map_err(|_| Error::NotFound(format!("body {body}")))?;
        let body_ref = BodyRef::from(key);
        let mut unique: Vec<ProjSource> = Vec::new();
        for source in sources {
            if !unique.contains(source) {
                unique.push(*source);
            }
        }
        {
            let read = self.native.read();
            let derived = read.derived().body(key).ok_or_else(|| Error::Invalid(format!("body {body} has no built shape")))?;
            if derived.consumed_by.is_some() {
                return Err(Error::Invalid(format!("body {body} is consumed; re-read current topology")));
            }
            let rec = read.doc().sketch(id).expect("resolved sketch");
            for source in &unique {
                match source {
                    ProjSource::Edge(edge) => {
                        if derived.built.edges().iter().filter(|candidate| TopoId::from(candidate.name) == *edge).count() != 1 {
                            return Err(Error::NotFound(format!("edge {edge} of body {body} (re-read topology after each rebuild)")));
                        }
                    }
                    ProjSource::Face(face) => {
                        // The face carries its name through the features built on the host body, so the same name on
                        // the body asked for is the face the sketch stands on.
                        let hosted = matches!(&rec.plane, SketchPlane::Face { face: host, .. } if picked_name(host) == Some(*face));
                        if !hosted {
                            return Err(Error::Invalid(format!(
                                "face projection requires sketch {sketch} to be hosted on face {face} of body {body}"
                            )));
                        }
                        if derived.built.faces().iter().filter(|candidate| TopoId::from(candidate.name) == *face).count() != 1 {
                            return Err(Error::NotFound(format!("face {face} of body {body} (missing or ambiguous; re-read topology)")));
                        }
                    }
                }
            }
        }
        // A source the sketch already projects is not projected again: its record is reported (idempotent, as 0.1.1
        // was; the 0.2 operation itself would lay a second record over the same edges).
        let held = |s: &Self, source: &ProjSource| {
            s.sketch_record(id).projections.iter().find(|record| is_ours(record, body_ref, source)).map(|record| record.id)
        };
        let fresh: Vec<ProjSource> = unique.iter().filter(|source| held(self, source).is_none()).copied().collect();
        self.edit_group("sketch_project", serde_json::json!({"sketch": sketch, "body": body}), |s| {
            let edges: Vec<EdgeRef> = fresh
                .iter()
                .filter_map(|source| match source {
                    ProjSource::Edge(edge) => Some(EdgeRef { body: body_ref, edges: one_pick(*edge) }),
                    ProjSource::Face(_) => None,
                })
                .collect();
            let mut requests: Vec<NativeSource> = fresh
                .iter()
                .filter_map(|source| match source {
                    ProjSource::Face(face) => Some(NativeSource::FaceOutline(FaceRef { body: body_ref, face: one_pick(*face) })),
                    ProjSource::Edge(_) => None,
                })
                .collect();
            if !edges.is_empty() {
                requests.insert(0, NativeSource::Edges(edges));
            }
            for source in requests {
                let op = ProjectInto { sketch: id, source, follow: ProjectionFollow::Associative, usage: EntityUse::Geometry };
                s.sketch_op(SketchOp::Project(op), "sketch_project")?;
            }
            s.projection_result(id, body_ref, &unique)
        })
    }

    /// The records of `sources` in `sketch` after the edit, each holding curves, with their curves and points.
    fn projection_result(&mut self, id: SketchId, body: BodyRef, sources: &[ProjSource]) -> Result<(ProjectionResult, Option<Rebuild>)> {
        let rec = self.sketch_record(id);
        let mut projections = Vec::new();
        let mut entities = BTreeSet::new();
        let mut points = BTreeSet::new();
        for source in sources {
            let record = rec
                .projections
                .iter()
                .find(|record| is_ours(record, body, source) && !record.curves.is_empty())
                .ok_or_else(|| Error::Invalid(format!("projection source {} yielded no geometry", label(source))))?;
            projections.push(record.id.raw());
            entities.extend(record.curves.iter().map(|curve| curve.entity.raw()));
            points.extend(record.points.iter().map(|point| point.raw()));
        }
        self.refresh_volumes();
        let result = ProjectionResult { projections, entities: entities.into_iter().collect(), points: points.into_iter().collect() };
        Ok((result, Some(self.current_rebuild())))
    }

    pub(super) fn projections_of(&self, sketch: Id, ids: &[Id]) -> Vec<SketchProjection> {
        let Ok(id) = self.sketch_id(sketch) else { return Vec::new() };
        let read = self.native.read();
        let Some(rec) = read.doc().sketch(id) else { return Vec::new() };
        rec.projections
            .iter()
            .filter(|record| ids.contains(&record.id.raw()))
            .filter_map(|record| {
                Some(SketchProjection {
                    id: record.id.raw(),
                    body: qymcad_rebuild::BodyKey::from(body_of(record)).into(),
                    src: source_of(record)?,
                    points: record.points.iter().map(|point| point.raw()).collect(),
                    entities: record.curves.iter().map(|curve| curve.entity.raw()).collect(),
                })
            })
            .collect()
    }
}
