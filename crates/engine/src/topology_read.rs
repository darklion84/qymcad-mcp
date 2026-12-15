//! Topology translated from the native derived body and kernel questions.

use crate::error::Result;
use crate::report::{ask_rounds, ASK_PAUSE};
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
        ask_until(self, deadline, ASK_PAUSE, |session| session.native.ask_kernel(&ask), Session::settle)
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
        // The edges of each face, found in one pass over the lines: a search of every line per face would cost their
        // product. A face's edges stay in the order of the lines, each line once however often it names the face.
        let mut edges_of_face: BTreeMap<_, Vec<TopoId>> = BTreeMap::new();
        if adjacency {
            for line in native_lines.iter().filter(|line| edge_names.contains(&line.name)) {
                for (at, face) in line.faces.iter().enumerate() {
                    if !line.faces[..at].contains(face) {
                        edges_of_face.entry(*face).or_default().push(line.name.into());
                    }
                }
            }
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
                    edges: adjacency.then(|| edges_of_face.get(&face.name).cloned().unwrap_or_default()),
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

/// Asks the kernel through `ask` until it answers or refuses. While it says "not ready" or "busy", `settle` runs and
/// the question is asked again, `pause` apart, until `deadline`.
fn ask_until<S>(
    state: &mut S,
    deadline: std::time::Instant,
    pause: std::time::Duration,
    mut ask: impl FnMut(&mut S) -> AskAnswer,
    mut settle: impl FnMut(&mut S) -> Result<()>,
) -> Result<Option<Answer>> {
    let mut result = None;
    ask_rounds(pause, || {
        result = match ask(state) {
            AskAnswer::Answer(answer) => Some(Ok(Some(answer))),
            AskAnswer::Refused(_) => Some(Ok(None)),
            AskAnswer::NotReady | AskAnswer::Busy if std::time::Instant::now() < deadline => settle(state).err().map(Err),
            _ => Some(Err(Error::Internal("QymCAD did not answer the kernel question".into()))),
        };
        result.is_some()
    });
    result.expect("the rounds end with an outcome")
}

#[cfg(test)]
mod tests {
    use super::ask_until;
    use crate::{ArrayDir, Placement, PrimitiveSpec, Session};
    use qymcad_kernel_port::Answer;
    use qymcad_rebuild::AskAnswer;
    use std::collections::{BTreeSet, HashMap};
    use std::time::{Duration, Instant};

    /// What `ask_until` is driven by in place of a session: the answers the kernel gives in turn, and what was done.
    struct Kernel {
        answers: Vec<AskAnswer>,
        asked: u32,
        settled: u32,
    }

    fn kernel(answers: Vec<AskAnswer>) -> Kernel {
        Kernel { answers, asked: 0, settled: 0 }
    }

    fn run(kernel: &mut Kernel, deadline: Instant, pause: Duration) -> crate::error::Result<Option<Answer>> {
        let answer = |kernel: &mut Kernel| {
            kernel.asked += 1;
            kernel.answers.remove(0)
        };
        ask_until(kernel, deadline, pause, answer, |kernel| {
            kernel.settled += 1;
            Ok(())
        })
    }

    /// A kernel that answers "busy" and then "not ready" is asked three times and the session settled twice, a pause
    /// between the rounds: a sleep is never shorter than asked, so the bound cannot fail on a loaded machine. Without
    /// the pause the rounds followed each other as fast as the processor allows (up to the 30 s the call waits).
    #[test]
    fn a_kernel_that_is_not_ready_is_asked_again_after_a_pause() {
        let mut kernel = kernel(vec![AskAnswer::Busy, AskAnswer::NotReady, AskAnswer::Answer(Answer::SolidCount(1))]);
        let pause = Duration::from_millis(20);
        let started = Instant::now();
        let answer = run(&mut kernel, Instant::now() + Duration::from_secs(60), pause).unwrap();
        assert!(matches!(answer, Some(Answer::SolidCount(1))), "{answer:?}");
        assert_eq!((kernel.asked, kernel.settled), (3, 2));
        assert!(started.elapsed() >= 2 * pause, "{:?}", started.elapsed());
    }

    /// Past the deadline "not ready" is the end: no further settling and no further question.
    #[test]
    fn a_kernel_that_is_not_ready_at_the_deadline_is_an_error() {
        let mut kernel = kernel(vec![AskAnswer::NotReady, AskAnswer::Answer(Answer::SolidCount(1))]);
        let error = run(&mut kernel, Instant::now(), Duration::from_millis(1)).unwrap_err();
        assert!(error.to_string().contains("did not answer the kernel question"), "{error}");
        assert_eq!((kernel.asked, kernel.settled), (1, 0));
    }

    /// The list of edges of each face is the one the search of every line per face gave, in the same order: a line that
    /// names the face, lines in the order of the body's, each once. Checked on curved bodies (seams, a line naming one
    /// face) and on a pattern of copies.
    #[test]
    fn the_edges_of_a_face_are_those_the_search_of_every_line_gave() {
        let dir = |count: f64| ArrayDir { dx: 30.0.into(), dy: 0.0.into(), dz: 0.0.into(), count: count.into() };
        let bodies = [
            PrimitiveSpec::Cylinder { r: 10.0.into(), h: 5.0.into() },
            PrimitiveSpec::Sphere { r: 10.0.into() },
            PrimitiveSpec::Torus { major: 10.0.into(), minor: 3.0.into() },
            PrimitiveSpec::Cone { r1: 10.0.into(), r2: 0.0.into(), h: 5.0.into() },
            PrimitiveSpec::Prism { r: 10.0.into(), h: 5.0.into(), n: 12.0.into() },
        ];
        for spec in bodies {
            let curved = !matches!(spec, PrimitiveSpec::Prism { .. });
            let mut s = Session::new_part().unwrap();
            s.primitive(&spec, &Placement::Origin, None).unwrap();
            if !curved {
                s.linear_array(None, &dir(4.0), None, None).unwrap();
            }
            let key = s.body_or_current(None).unwrap();
            let topology = s.read_topology(key, true).unwrap();
            let read = s.native.read();
            let body = read.derived().body(key).unwrap();
            let edge_names: BTreeSet<_> = body.built.edges().iter().map(|edge| edge.name).collect();
            let rows: HashMap<_, _> = topology.faces.iter().map(|face| (face.id, face)).collect();
            assert_eq!(rows.len(), body.built.faces().len());
            let mut listed = 0;
            for face in body.built.faces() {
                let old: Vec<crate::TopoId> = body
                    .lines
                    .iter()
                    .filter(|line| edge_names.contains(&line.name) && line.faces.contains(&face.name))
                    .map(|line| line.name.into())
                    .collect();
                listed += old.len();
                assert_eq!(rows[&face.name.into()].edges.as_ref(), Some(&old), "{spec:?}");
            }
            assert!(listed >= 1, "{spec:?}: {listed}");
        }
    }
}
