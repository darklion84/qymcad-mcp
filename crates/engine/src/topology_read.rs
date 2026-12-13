//! Topology translated from the native derived body and kernel questions.

use crate::error::Result;
use crate::topology::{EdgeInfo, EdgeKind, FaceInfo, FaceKind, Topology};
use crate::{BodyId, Error, Session, TopoId};
use qymcad_kernel_port::{Answer, Junction, Question, SurfaceKind};
use qymcad_math::{Point3, Unit3};
use qymcad_rebuild::{AskAnswer, BodyAsk, BodyKey};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn xyz(p: Point3) -> [f64; 3] {
    [p.x, p.y, p.z]
}

pub(crate) fn direction(u: Unit3) -> [f64; 3] {
    let v = u.get();
    [v.x, v.y, v.z]
}

impl Session {
    pub(crate) fn ask_body(&mut self, key: BodyKey, question: Question) -> Result<Option<Answer>> {
        let ask = BodyAsk { reads: vec![key], question };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            match self.native.ask_kernel(&ask) {
                AskAnswer::Answer(answer) => return Ok(Some(answer)),
                AskAnswer::Refused(_) => return Ok(None),
                AskAnswer::NotReady | AskAnswer::Busy if std::time::Instant::now() < deadline => self.settle()?,
                _ => return Err(Error::Internal("QymCAD did not answer the kernel question".into())),
            }
        }
    }

    pub(crate) fn read_topology(&mut self, key: BodyKey, adjacency: bool) -> Result<Topology> {
        let read = self.native.read();
        let body = read.derived().body(key).ok_or_else(|| Error::NotFound(format!("body {}", key.node.raw())))?;
        let exact = body.sheet != qymcad_rebuild::Sheetness::Mesh;
        let native_lines = body.lines.clone();
        let by_name: BTreeMap<_, _> = native_lines.iter().map(|line| (line.name, line)).collect();
        let kernel = key.kernel().map_err(|error| Error::Internal(format!("{error:?}")))?;
        let round_faces = body.surfaces.values().any(|kind| matches!(kind, SurfaceKind::Cylinder | SurfaceKind::Sphere));
        let exact_edges: BTreeMap<_, _> = if exact {
            match self.ask_body(key, Question::Edges { body: kernel })? {
                Some(Answer::Edges(edges)) => edges.into_iter().map(|edge| (edge.edge.name, edge)).collect(),
                _ => BTreeMap::new(),
            }
        } else {
            BTreeMap::new()
        };
        let face_samples: BTreeMap<_, _> = if exact && round_faces {
            match self.ask_body(key, Question::Faces { body: kernel })? {
                Some(Answer::Faces(faces)) => faces.into_iter().map(|face| (face.name, face.at)).collect(),
                _ => BTreeMap::new(),
            }
        } else {
            BTreeMap::new()
        };

        let read = self.native.read();
        let body = read.derived().body(key).ok_or_else(|| Error::NotFound(format!("body {}", key.node.raw())))?;
        let mut edge_names = BTreeSet::new();
        let mut edges: Vec<_> = body
            .built
            .edges()
            .iter()
            .map(|edge| {
                let line = by_name.get(&edge.name);
                let junction = line.map(|line| line.junction);
                let neighbours = line.map_or(&[][..], |line| line.faces.as_slice());
                let native = exact_edges.get(&edge.name);
                let edge = native.map_or(edge, |row| &row.edge);
                let polyline = native.map(|row| row.polyline.as_slice()).or_else(|| line.map(|line| line.points.as_slice()));
                let seam = junction == Some(Junction::Seam);
                let closed = edge.start.distance(edge.end) <= 1e-7;
                let circle = edge.is_circular().then(|| edge.axis());
                let radius = circle.map(|axis| edge.start.distance(axis.origin));
                let kind = if edge.is_straight() {
                    EdgeKind::Line
                } else if circle.is_some() {
                    if closed {
                        EdgeKind::Circle
                    } else {
                        EdgeKind::Arc
                    }
                } else {
                    EdgeKind::Other
                };
                let length = match (kind, circle, radius) {
                    (EdgeKind::Line, _, _) => Some(edge.start.distance(edge.end)),
                    (EdgeKind::Circle, _, Some(r)) => Some(std::f64::consts::TAU * r),
                    (EdgeKind::Arc, Some(axis), Some(r)) => {
                        let mid = edge.middle - axis.origin;
                        Some(
                            r * ((edge.start - axis.origin).angle_to(mid).to_radians() + mid.angle_to(edge.end - axis.origin).to_radians()),
                        )
                    }
                    (_, _, _) => polyline.map(|points| points.windows(2).map(|p| p[0].distance(p[1])).sum()),
                };
                let faces = if adjacency {
                    match neighbours {
                        [a, b] => Some([TopoId::from(*a), TopoId::from(*b)]),
                        [a] if seam => Some([TopoId::from(*a); 2]),
                        _ => None,
                    }
                } else {
                    None
                };
                edge_names.insert(edge.name);
                EdgeInfo {
                    id: edge.name.into(),
                    kind,
                    a: xyz(edge.start),
                    b: xyz(edge.end),
                    mid: xyz(edge.middle),
                    length,
                    center: circle.map(|axis| xyz(axis.origin)),
                    axis: circle.map(|axis| direction(axis.direction)),
                    radius,
                    faces,
                    seam,
                }
            })
            .collect();

        let mut counts = BTreeMap::new();
        for face in body.built.faces() {
            *counts.entry(face.name).or_insert(0_u32) += 1;
        }
        let mut faces: Vec<_> = body
            .built
            .faces()
            .iter()
            .map(|face| {
                let kind = match body.surfaces.get(&face.name) {
                    Some(SurfaceKind::Plane) => FaceKind::Plane,
                    Some(SurfaceKind::Cylinder) => FaceKind::Cylinder,
                    Some(SurfaceKind::Cone) => FaceKind::Cone,
                    Some(SurfaceKind::Sphere) => FaceKind::Sphere,
                    _ => FaceKind::Other,
                };
                let centroid = face.face.centroid();
                let axis = body.axes.get(&face.name);
                let axis_point = axis.map(|axis| axis.origin + axis.direction.get() * (centroid - axis.origin).dot(axis.direction.get()));
                FaceInfo {
                    id: face.name.into(),
                    ambiguous_id: counts.get(&face.name).is_some_and(|count| *count > 1),
                    kind,
                    centroid: xyz(centroid),
                    normal: (kind == FaceKind::Plane).then(|| face.face.normal().map(direction)).flatten(),
                    area: face.face.area(),
                    axis: match kind {
                        FaceKind::Cylinder | FaceKind::Cone => {
                            axis.zip(axis_point).map(|(axis, origin)| [xyz(origin), direction(axis.direction)])
                        }
                        _ => None,
                    },
                    radius: axis.zip(face_samples.get(&face.name)).and_then(|(axis, sample)| {
                        let radial = *sample - axis.origin;
                        match kind {
                            FaceKind::Cylinder => Some(radial.cross(axis.direction.get()).length()),
                            FaceKind::Sphere => Some(radial.length()),
                            _ => None,
                        }
                    }),
                    center: (kind == FaceKind::Sphere).then(|| axis.map(|axis| xyz(axis.origin))).flatten(),
                    edges: adjacency.then(|| {
                        native_lines
                            .iter()
                            .filter(|line| edge_names.contains(&line.name) && line.faces.contains(&face.name))
                            .map(|line| line.name.into())
                            .collect()
                    }),
                }
            })
            .collect();
        faces.sort_by_key(|face| face.id);
        edges.sort_by_key(|edge| edge.id);
        let warnings = counts
            .values()
            .any(|count| *count > 1)
            .then(|| "Several faces share a persistent id; select an unambiguous face.".into())
            .into_iter()
            .collect();
        Ok(Topology { body: BodyId::from(key), body_name: self.body_name(key), coordinate_frame: "part_local", faces, edges, warnings })
    }
}
