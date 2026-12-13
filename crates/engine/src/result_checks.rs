//! Results QymCAD 0.2 builds green although they are not what the operation means, judged on the built model at every
//! call boundary (round D2, review R4): a check that runs only where the node is made misses the edit that rebuilds it
//! later. Each defect is keyed by its node and a stable code, so the same defect of a node whose numbers change is not
//! told as a new one (D2-15); a defect the call did not bring is no refusal, and a document that holds one opens with
//! it told as a warning. Nothing is built here: the checks read what the app derived and the kernel's measurements.

use crate::session::Session;
use qymcad_doc::{FeatureKind, Node};
use qymcad_rebuild::{BodyKey, NodeOutcome, Sheetness};
use std::collections::BTreeMap;

/// A node's defects by code: the message says what is wrong and what to do.
pub(crate) type Defects = BTreeMap<(qymcad_doc::Id<Node>, &'static str), String>;

impl Session {
    /// The defects of the built model now. The kernel volumes are read from the last [`Session::refresh_volumes`] of
    /// this revision; with none, a check that needs them is skipped.
    pub(crate) fn result_defects(&self) -> Defects {
        let mut out = Defects::new();
        let read = self.native.read();
        let derived = read.derived();
        let fresh = self.volume_revision == Some(read.head().rev);
        for node in read.doc().timeline().in_order() {
            if derived.nodes().get(&node.id).is_none_or(|built| built.outcome != NodeOutcome::Built) {
                continue;
            }
            let own = BodyKey { node: node.id, slot: qymcad_doc::BodySlot { index: 0 } };
            match &node.kind {
                FeatureKind::Stitch(_) if fresh => {
                    if let Some(message) = self.false_solid(own) {
                        out.insert((node.id, "F-198"), message);
                    }
                }
                FeatureKind::Thicken(spec) if fresh => {
                    if let Some((code, message)) = self.thicken_fault(own, spec) {
                        out.insert((node.id, code), message);
                    }
                }
                FeatureKind::MeshRecognised(_) | FeatureKind::MeshSolid(_) if fresh => {
                    let solid = derived.body(own).is_some_and(|body| body.sheet == Sheetness::Solid);
                    let (shells, solids) = self.shells.get(&own).copied().unwrap_or((0, 0));
                    if !solid || solids == 0 {
                        out.insert(
                            (node.id, "recognise-not-solid"),
                            format!("recognition result has {shells} shells and {solids} solids; use polyhedron mode or a repaired mesh (D2-9: QymCAD 0.2 can recognise an open shell)"),
                        );
                    }
                }
                FeatureKind::BodyBoolean(spec) => {
                    if derived.body(spec.base.into()).is_some_and(|base| base.sheet == Sheetness::Sheet) {
                        out.insert((node.id, "F-205"), sheet_operand("the boolean's body A"));
                    }
                }
                FeatureKind::Prism(_)
                | FeatureKind::Revolve(_)
                | FeatureKind::Sweep(_)
                | FeatureKind::Loft(_)
                | FeatureKind::Primitive(_) => {
                    // D2-5, narrowed by the coordinator: a profile operation on a sheet is honest work when it changes the
                    // sheet (a hole cut in a surface: 2400 -> 2300 mm2); refused only when it reports success and leaves
                    // the sheet as it was (a cut beside the sheet).
                    let sheets: Vec<_> = derived
                        .bodies()
                        .iter()
                        .filter(|(_, body)| body.consumed_by == Some(node.id) && body.sheet == Sheetness::Sheet)
                        .map(|(_, body)| body)
                        .collect();
                    let made: Vec<_> = derived.bodies().iter().filter(|(key, _)| key.node == node.id).map(|(_, body)| body).collect();
                    if let ([sheet], [result]) = (sheets.as_slice(), made.as_slice()) {
                        let (faces, before, after) = (sheet.built.faces().len(), mesh_area(sheet), mesh_area(result));
                        // R7-11: equal counts and an area within a tolerance relative to the sheet do not prove that
                        // nothing was cut (a corner of 1e-6 mm² trimmed off a 1e8 mm² sheet keeps one face and four
                        // edges). Untouched is also the same box and the same edge ends, to the app's point tolerance.
                        if faces == result.built.faces().len()
                            && (after - before).abs() <= 1e-9 * before.max(1.0)
                            && same_place(sheet, result)
                        {
                            out.insert(
                                (node.id, "sheet-untouched"),
                                format!("the operation does not touch the sheet it targets: QymCAD 0.2 reports success and leaves the sheet as it was ({faces} faces, {before:.1} mm2 before and after); edit refused atomically, the document is unchanged; place the profile over the sheet"),
                            );
                        }
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// F-198, as QymCAD 0.2 still shows it: a tolerance wider than the gap between two sheets glues them into a SOLID
    /// that encloses nothing (two parallel 60 x 40 sheets 5 apart at tolerance 5.1: kernel volume 4000 mm³, area 4800
    /// mm², green). A solid's kernel volume and the volume its own display mesh encloses agree within the mesh's error;
    /// here they do not. The body is judged whether or not a later operation consumed it.
    fn false_solid(&self, key: BodyKey) -> Option<String> {
        let read = self.native.read();
        let body = read.derived().body(key).filter(|body| body.sheet == Sheetness::Solid)?;
        let kernel = self.volumes.get(&key).copied()?;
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
        ((kernel - mesh).abs() > 0.05 * kernel.max(mesh) + 1e-6).then(|| {
            format!(
                "the stitch gives a solid that is not one (kernel volume {kernel:.1} mm3, its faces enclose {mesh:.1} mm3): most likely the tolerance is wider than the gap between the sheets' edges, so it joined sheets that do not meet (F-198); use a smaller `tolerance`, or keep the sheets apart by more than it"
            )
        })
    }

    /// D2-11 (samples note 9): a sheet's plate welded into the solid of its part (`ThickenJoin::Into`) is judged on the
    /// kernel's measurements of the result against the solid it took: QymCAD 0.2 compares the result with the sheet (no
    /// volume) only, so a plate inside the solid passes with nothing added (the plate 28800 mm³ stays 28800), and a plate
    /// apart from it is welded into one body of two separate solids (33600 mm³, its box spanning the 8 mm gap).
    fn thicken_fault(&self, own: BodyKey, spec: &qymcad_doc::ThickenFeature) -> Option<(&'static str, String)> {
        let qymcad_doc::ThickenJoin::Into(target) = spec.join else { return None };
        let target = BodyKey::from(target);
        if target == BodyKey::from(spec.source) {
            return None;
        }
        let (result, taken) = (self.volumes.get(&own).copied()?, self.volumes.get(&target).copied()?);
        if let Some(&(_, solids)) = self.shells.get(&own).filter(|(_, solids)| *solids > 1) {
            return Some((
                "thicken-apart",
                format!(
                    "the plate does not touch the solid it is welded into: QymCAD 0.2 makes one body of {solids} separate solids ({taken:.1} mm3 before, {result:.1} after; its box spans the gap); edit refused atomically, the document is unchanged; put the sheet against the solid, or make the plate in a Part of its own"
                ),
            ));
        }
        (result - taken <= 1e-6 * taken.abs().max(1.0)).then(|| {
            (
                "thicken-adds-nothing",
                format!(
                    "the plate adds no material to the solid it is welded into ({taken:.1} mm3 before, {result:.1} after): it lies inside the solid; edit refused atomically, the document is unchanged; thicken to the other side, or move the sheet out to the solid's surface"
                ),
            )
        })
    }

    /// Bodies measured beside the current ones, as a later operation may consume them: the result of every Stitch
    /// (D2-2), of every recognised mesh (D2-9) and of every Thicken with the solid it welds into (D2-11).
    pub(crate) fn measured_consumed(&self, key: BodyKey) -> bool {
        let read = self.native.read();
        let timeline = read.doc().timeline();
        let made = |kind: fn(&FeatureKind) -> bool| key.slot.index == 0 && timeline.node(key.node).is_some_and(|node| kind(&node.kind));
        made(|kind| {
            matches!(kind, FeatureKind::Stitch(_) | FeatureKind::Thicken(_) | FeatureKind::MeshRecognised(_) | FeatureKind::MeshSolid(_))
        }) || timeline
            .in_order()
            .any(|node| matches!(&node.kind, FeatureKind::Thicken(spec) if spec.join == qymcad_doc::ThickenJoin::Into(key.into())))
    }
}

/// Whether two bodies stand in the same place: the same display-mesh box and the same edges end to end, each point
/// within the app's point tolerance (`qymcad_math::tol::SAME_POINT`).
fn same_place(a: &qymcad_rebuild::BodyDerived, b: &qymcad_rebuild::BodyDerived) -> bool {
    let near = |p: qymcad_math::Point3, q: qymcad_math::Point3| (p - q).length() <= qymcad_math::tol::SAME_POINT.mm;
    let boxes = match (a.built.mesh().bounds(), b.built.mesh().bounds()) {
        (qymcad_math::Box3::Spanned(p), qymcad_math::Box3::Spanned(q)) => near(p.min, q.min) && near(p.max, q.max),
        (qymcad_math::Box3::Empty, qymcad_math::Box3::Empty) => true,
        _ => false,
    };
    let ends = |body: &qymcad_rebuild::BodyDerived| body.built.edges().iter().map(|e| [e.start, e.end]).collect::<Vec<_>>();
    let (mut left, right) = (ends(a), ends(b));
    boxes
        && left.len() == right.len()
        && right.iter().all(|[p, q]| {
            let found = left.iter().position(|[s, e]| (near(*s, *p) && near(*e, *q)) || (near(*s, *q) && near(*e, *p)));
            found.map(|at| left.swap_remove(at)).is_some()
        })
}

/// The area of a body's display mesh, mm2.
fn mesh_area(body: &qymcad_rebuild::BodyDerived) -> f64 {
    body.built
        .mesh()
        .placed_triangles()
        .map(|t| {
            let [a, b, c] = t.corners;
            let (u, w) = ((b.x - a.x, b.y - a.y, b.z - a.z), (c.x - a.x, c.y - a.y, c.z - a.z));
            let n = (u.1 * w.2 - u.2 * w.1, u.2 * w.0 - u.0 * w.2, u.0 * w.1 - u.1 * w.0);
            (n.0 * n.0 + n.1 * n.1 + n.2 * n.2).sqrt() / 2.0
        })
        .sum()
}

/// F-205 and F-200 on a rebuild: the operand that must be a solid is a sheet now (an edit upstream opened it).
fn sheet_operand(what: &str) -> String {
    format!(
        "{what} is a sheet (a surface without volume): QymCAD 0.2 builds such an operation green with a result that does not mean it (a boolean on a sheet gives an empty body or drops B: FINDINGS F-200, F-205); the operand must be a solid: put back the edit that opened it, or thicken the sheet first"
    )
}

/// What a stored face or edge selection of a sheet tool resolves to on the built model (D2-4).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PickState {
    /// How many of its stored picks resolve to nothing now (a described selection counts none).
    lost: usize,
    /// How many picks it stores.
    stored: usize,
    /// The tool's word and what it picks, for the refusal.
    what: (&'static str, &'static str),
    /// For a Patch: why its edges are no single closed boundary now (F-199), if they are not.
    contour: Option<String>,
}

/// The stored selections of every built Face copy, Offset surface, Replace face and Patch node.
/// A node with stored picks: the node, its reference, the body it reads, and (tool, kind) to name them.
type StoredPick = (qymcad_doc::Id<Node>, qymcad_doc::TopoRef, BodyKey, (&'static str, &'static str));

pub(crate) type Picks = BTreeMap<qymcad_doc::Id<Node>, PickState>;

impl Session {
    /// The stored selections now. QymCAD 0.2 keeps them as `AtLeastOne`: after an edit upstream it builds on what is left
    /// of them without a word (a copy of the top and four fillet faces becomes a copy of the top once the fillet is
    /// suppressed), and a Patch spans the edges as OCCT chains them (F-199). Read with the kernel's topology.
    pub(crate) fn stored_picks(&mut self) -> Picks {
        let nodes: Vec<StoredPick> = {
            let read = self.native.read();
            let derived = read.derived();
            read.doc()
                .timeline()
                .in_order()
                .filter(|node| derived.nodes().get(&node.id).is_some_and(|built| built.outcome == NodeOutcome::Built))
                .filter_map(|node| match &node.kind {
                    FeatureKind::FaceCopy(spec) => Some((node.id, spec.faces.clone(), spec.source.into(), ("face_copy", "faces"))),
                    FeatureKind::OffsetSurface(spec) => {
                        Some((node.id, spec.faces.clone(), spec.source.into(), ("offset_surface", "faces")))
                    }
                    FeatureKind::SurfaceReplace(spec) => {
                        Some((node.id, spec.faces.clone(), spec.source.into(), ("surface_replace", "faces")))
                    }
                    FeatureKind::Patch(spec) => Some((node.id, spec.edges.clone(), spec.source.into(), ("patch", "edges"))),
                    _ => None,
                })
                .collect()
        };
        let mut out = Picks::new();
        for (node, reference, source, what) in nodes {
            let Ok(resolved) = self.native.read().derived().resolve(&reference, source) else { continue };
            let ids: Vec<crate::topology::TopoId> = resolved.into_iter().map(crate::topology::TopoId::from).collect();
            let stored = match &reference.query {
                qymcad_doc::TopoQuery::Pick(_) => 1,
                qymcad_doc::TopoQuery::Picks(picks) => picks.len(),
                _ => 0,
            };
            let lost = stored.saturating_sub(ids.len());
            let contour = if what.0 == "patch" {
                let Ok(topology) = self.read_topology(source, false) else { continue };
                let picked: Vec<_> = topology.edges.iter().filter(|e| ids.contains(&e.id)).map(|e| (e.id, e.a, e.b)).collect();
                let loops = crate::surfaces::patch_loops(&picked);
                (!crate::surfaces::patch_boundary(&picked) || loops > 1).then(|| {
                    format!(
                        "the {} stored edges of this patch make {loops} chains that do not close as one boundary now: QymCAD spans what OCCT chains of them and drops the rest without a word (F-199); edit refused atomically, the document is unchanged; put the edit back, or pick the boundary again with patch `feature`",
                        ids.len()
                    )
                })
            } else {
                None
            };
            out.insert(node, PickState { lost, stored, what, contour });
        }
        out
    }

    /// The refusals of an edit that left a stored selection with fewer of its picks than before, or a Patch without its
    /// one boundary.
    pub(crate) fn pick_problems(&self, before: &Picks, now: &Picks) -> Vec<String> {
        let mut problems = Vec::new();
        for (node, state) in now {
            let issue =
                |message: String| crate::session::NodeIssue { node: node.raw(), name: self.native_node_name(*node), message }.to_string();
            let was = before.get(node);
            // A node built before keeps what it lost then; one built anew (created, switched on, past the marker) loses none.
            if state.lost > was.map_or(0, |was| was.lost) {
                let (tool, kind) = state.what;
                problems.push(issue(format!(
                    "the edit leaves {} of the {} {kind} this {tool} stored: QymCAD 0.2 builds it on the {kind} that are left without a word; edit refused atomically, the document is unchanged; put the edit back, or pick the {kind} again with {tool} `feature`",
                    state.stored - state.lost, state.stored
                )));
            } else if let Some(contour) = state.contour.as_ref().filter(|_| was.is_none_or(|was| was.contour.is_none())) {
                problems.push(issue(contour.clone()));
            }
        }
        problems
    }
}
