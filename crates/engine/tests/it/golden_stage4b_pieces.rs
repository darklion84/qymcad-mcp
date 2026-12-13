//! Step 4b: split pieces, measure, rename and appearance on the real kernel. Expected numbers are the 0.1.1 goldens
//! (legacy `golden_split_print.rs`, `golden_measure.rs`, `golden_rename.rs`) and analytic volumes; files written are
//! read back and measured independently.

use super::golden_stage4b_copies::{bbox_close, close, extrude, n, rect, refused, set, snap, undo_all, xy};
use qymcad_engine::*;
use std::path::Path;

/// A 20 mm cube on the XY corner (0..20 on every axis), named "stock".
fn box20(s: &mut Session) -> Id {
    let sk = rect(s, 10., 10., 20., 20.);
    let body = extrude(s, sk, 20., "new_body");
    s.rename(RenameTarget::Feature(body), "stock").unwrap();
    body
}

fn split(s: &mut Session, body: Id, plane: PlaneRef, offset: Num, piece_names: Option<Vec<String>>) -> Result<SplitResult> {
    s.split(&SplitOptions { body: Some(body.into()), plane, offset, name: Some("print split".into()), piece_names })
}

fn volumes(bodies: &[BodyInfo]) -> Vec<f64> {
    let mut v: Vec<f64> = bodies.iter().map(|b| b.volume.unwrap()).collect();
    v.sort_by(f64::total_cmp);
    v
}

fn close_all(got: &[f64], want: &[f64]) {
    assert_eq!(got.len(), want.len(), "{got:?}");
    for (got, want) in got.iter().zip(want) {
        close(*got, *want, 1e-5);
    }
}

/// The volume a binary STL encloses, by the divergence theorem over its triangles: an independent reading of the file.
fn stl_volume(path: &Path) -> f64 {
    let bytes = std::fs::read(path).unwrap();
    let count = u32::from_le_bytes(bytes[80..84].try_into().unwrap()) as usize;
    assert_eq!(bytes.len(), 84 + 50 * count, "binary STL size");
    let f = |at: usize| f64::from(f32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()));
    (0..count)
        .map(|i| {
            let t = 84 + 50 * i + 12;
            let p: Vec<[f64; 3]> = (0..3).map(|k| [f(t + 12 * k), f(t + 12 * k + 4), f(t + 12 * k + 8)]).collect();
            let [a, b, c] = [p[0], p[1], p[2]];
            (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6.
        })
        .sum()
}

/// Legacy `split_box_offsets_survive_edit_reopen_and_app` and `split_every_piece_resolves_by_numeric_and_native_name`:
/// both pieces are slots of one node, each addressable, measurable, exportable alone and renamable.
#[test]
fn split_box_pieces_are_addressable_and_follow_the_offset() {
    let mut s = Session::new_part().unwrap();
    s.param_set("z", &n(10.)).unwrap();
    let body = box20(&mut s);
    let before = snap(&s);
    let result = split(&mut s, body, xy(), Num::Expr("z".into()), None).unwrap();
    assert_eq!(result.body, result.feature);
    assert_eq!(result.name, "print split");
    assert_eq!(result.offset, 10.);
    assert!(result.rebuild.errors.is_empty(), "{:?}", result.rebuild.errors);
    let ids: Vec<BodyId> = result.pieces.iter().map(BodyInfo::body_id).collect();
    assert_eq!(ids, [BodyId::Node(result.feature), BodyId::Piece { node: result.feature, slot: 1 }]);
    let names: Vec<&str> = result.pieces.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["print split 1", "print split 2"]);
    for (piece, (volume, bb)) in result.pieces.iter().zip([(4000., [0., 0., 0., 20., 20., 10.]), (4000., [0., 0., 10., 20., 20., 20.])]) {
        close(piece.volume.unwrap(), volume, 1e-5);
        bbox_close(piece.bbox, bb, 1e-3);
    }
    assert_eq!(s.result_bodies(), result.pieces);
    // Every piece by id and by name: topology, select and measure.
    let top = ids[1];
    assert_eq!(s.resolve_body("print split 2").unwrap(), top);
    let topology = s.topology(Some(top), false).unwrap();
    assert_eq!(topology.body, top);
    assert_eq!(topology.faces.len(), 6);
    let cut = topology.faces.iter().find(|f| (f.centroid[2] - 10.).abs() < 1e-6).unwrap().id;
    let roof = topology.faces.iter().find(|f| (f.centroid[2] - 20.).abs() < 1e-6).unwrap().id;
    let measured = s
        .measure(
            MeasureOperand::Face { body: top, selection: Sel::Ids(vec![cut]) },
            Some(MeasureOperand::Face { body: top, selection: Sel::Ids(vec![roof]) }),
        )
        .unwrap();
    assert_eq!(measured.distance_mm, Some(10.));
    assert_eq!(measured.resolved[0].body, Some(top));
    // dimension_set on the split's offset, and the parameter that drives it.
    set(&mut s, result.feature, "offset", n(5.)).unwrap();
    let v: Vec<f64> = s.result_bodies().iter().map(|b| b.volume.unwrap()).collect();
    close(v[0], 2000., 1e-5);
    close(v[1], 6000., 1e-5);
    s.undo().unwrap();
    s.param_set("z", &n(15.)).unwrap();
    let pieces = s.result_bodies();
    close(pieces[0].volume.unwrap(), 6000., 1e-5);
    close(pieces[1].volume.unwrap(), 2000., 1e-5);
    assert_eq!(pieces.iter().map(BodyInfo::body_id).collect::<Vec<_>>(), ids, "the pieces keep their addresses");

    // Each piece exported alone: the other is hidden (QymCAD 0.2 exports the shown bodies), the file is read back.
    for (shown, hidden, volume) in [(ids[0], ids[1], 6000.), (ids[1], ids[0], 2000.)] {
        s.appearance(hidden, Some(false), None).unwrap();
        let path = crate::scratch::path(&format!("stage4b-piece-{}.stl", shown));
        let report = s.export_bodies(ExportFormat::Stl, &path, Quality::Standard, Some(&[shown]), true).unwrap();
        assert_eq!(report.bodies.iter().map(|b| b.id).collect::<Vec<_>>(), [shown]);
        assert_eq!(report.skipped_hidden, [hidden]);
        close(stl_volume(&path), volume, volume * 2e-3);
        s.appearance(hidden, Some(true), None).unwrap();
        std::fs::remove_file(path).unwrap();
    }

    // Saved and opened again: the same pieces at the same addresses with the same names.
    let path = crate::scratch::path("stage4b-split.qcad");
    s.save_with_overwrite(Some(&path), false, true).unwrap();
    let (reopened, report) = Session::open(&path).unwrap();
    assert!(report.errors.is_empty());
    assert_eq!(
        reopened.result_bodies().iter().map(|b| (b.body_id(), b.name.clone())).collect::<Vec<_>>(),
        [(ids[0], "print split 1".to_string()), (ids[1], "print split 2".to_string())]
    );
    std::fs::remove_file(path).unwrap();

    let steps = undo_all(&mut s);
    assert_eq!(steps[..4], ["appearance", "appearance", "appearance", "appearance"]);
    assert_eq!(steps[4..7], ["param_set", "split", "rename"], "{steps:?}");
    let _ = before;
}

/// Legacy `split_u_xz_positive_y_keeps_three_bodies_and_refuses_count_changes`, with the explicit piece names and the
/// app's own refusals: a plane that cuts nothing, a face of another body, too few names.
#[test]
fn split_u_three_pieces_names_and_refusals() {
    let mut s = Session::new_part().unwrap();
    s.param_set("y", &n(10.)).unwrap();
    // A U: the 20×20 outline minus the 12×16 slot, 10 high = 4000 − 1920 = 2080 mm³.
    let sk = rect(&mut s, 0., 10., 20., 20.);
    let body = extrude(&mut s, sk, 10., "new_body");
    let slot = rect(&mut s, 0., 12., 12., 16.);
    s.extrude(&serde_json::from_value(serde_json::json!({"sketch":slot,"height":10,"op":"cut","target":body})).unwrap()).unwrap();
    let u = s.result_bodies()[0].body_id();
    close(s.result_bodies()[0].volume.unwrap(), 2080., 1e-5);
    let stock = match u {
        BodyId::Node(id) => id,
        BodyId::Piece { .. } => unreachable!(),
    };
    refused(&mut s, "piece_names needs exactly 3 names", |s| {
        split(s, stock, PlaneRef::Base(BaseName::XZ), Num::Expr("y".into()), Some(vec!["a".into()]))
    });
    let names: Vec<String> = ["base", "left", "right"].map(String::from).to_vec();
    let result = split(&mut s, stock, PlaneRef::Base(BaseName::XZ), Num::Expr("y".into()), Some(names)).unwrap();
    close_all(&volumes(&result.pieces), &[400., 400., 1280.]);
    // Pieces stand bottom to top along +Y; the base comes first.
    close(result.pieces[0].volume.unwrap(), 1280., 1e-5);
    bbox_close(result.pieces[0].bbox, [-10., 0., 0., 10., 10., 10.], 1e-3);
    assert_eq!(result.pieces.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["base", "left", "right"]);
    for piece in &result.pieces {
        assert_eq!(s.resolve_body(&piece.name).unwrap(), piece.body_id());
    }
    s.param_set("y", &n(12.)).unwrap();
    close_all(&volumes(&s.result_bodies()), &[320., 320., 1440.]);
    // An offset that changes the count: QymCAD holds the node to the count it was made with.
    let before = (snap(&s), s.result_bodies());
    let error = s.param_set("y", &n(2.)).unwrap_err().to_string();
    assert_eq!((snap(&s), s.result_bodies()), before, "refused edit changed the document: {error}");
    // A piece renamed keeps its address; the old name no longer finds it.
    let right = result.pieces[2].body_id();
    let renamed = s.rename(RenameTarget::Body(right), "wing").unwrap();
    assert_eq!(renamed.target.id, right);
    assert_eq!(renamed.previous_name, "right");
    assert_eq!(s.resolve_body("wing").unwrap(), right);
    assert!(s.resolve_body("right").is_err());
    s.undo().unwrap();
    assert_eq!(s.resolve_body("right").unwrap(), right);
    let steps = undo_all(&mut s);
    assert_eq!(steps[..2], ["param_set", "split"], "refusals left no undo step: {steps:?}");

    // A plane that misses the body, and a face of another body (QymCAD reads the face on the split body).
    let mut s = Session::new_part().unwrap();
    let a = box20(&mut s);
    let far = rect(&mut s, 50., 0., 10., 10.);
    extrude(&mut s, far, 5., "new_body");
    refused(&mut s, "", |s| split(s, a, xy(), n(30.), None));
    let face = s.select(Some(a), Element::Faces, &Sel::Extreme { axis: Axis::Z, max: true }).unwrap().1[0];
    let other = s.result_bodies()[1].id;
    refused(&mut s, "is not available in QymCAD 0.2", |s| {
        s.split(&SplitOptions {
            body: Some(other.into()),
            plane: PlaneRef::Face { body: a.into(), face },
            offset: n(-2.),
            name: None,
            piece_names: None,
        })
    });
    let steps = undo_all(&mut s);
    assert_eq!(steps[..2], ["extrude", "sketch_add"], "refusals left no undo step: {steps:?}");
}

/// The step 2 finding on output slots, reproduced by `split` (FINDINGS-0.2-draft, step 4b). Topology lists every
/// edge of both pieces, but the edges on the cut face pick by id on neither piece, nor do the four side edges of the
/// second piece; `edges_of` the cut face finds none on either piece. The other faces' outlines are whole.
#[test]
fn split_cut_face_edges_do_not_pick_by_id_on_either_piece() {
    let mut s = Session::new_part().unwrap();
    let body = box20(&mut s);
    let result = split(&mut s, body, xy(), n(10.), None).unwrap();
    let (bottom, top) = (result.pieces[0].body_id(), result.pieces[1].body_id());
    // (piece, the z of the cap that is not cut, the way the cut face looks, whether side edges pick by id)
    for (piece, cap, cut_way, sides_pick) in [(bottom, 0., 1., true), (top, 20., -1., false)] {
        let edges = s.topology(Some(piece), false).unwrap().edges;
        assert_eq!(edges.len(), 12);
        for edge in &edges {
            let on_cut = (edge.a[2] - 10.).abs() < 1e-6 && (edge.b[2] - 10.).abs() < 1e-6;
            let on_cap = (edge.a[2] - cap).abs() < 1e-6 && (edge.b[2] - cap).abs() < 1e-6;
            let picks = s.select_body(Some(piece), Element::Edges, &Sel::Ids(vec![edge.id]));
            match picks {
                Ok((_, ids, _)) => {
                    assert!(on_cap || (!on_cut && sides_pick), "{piece}: edge {edge:?} picks");
                    assert_eq!(ids, [edge.id]);
                }
                Err(error) => {
                    assert!(on_cut || (!on_cap && !sides_pick), "{piece}: edge {edge:?} does not pick: {error}");
                    assert!(error.to_string().contains("cannot be held by their persistent ids"), "{error}");
                }
            }
        }
        let outline = |way: f64| Sel::EdgesOf(Box::new(Sel::Facing { dir: [0., 0., way], tol_deg: 1. }));
        assert_eq!(s.select_body(Some(piece), Element::Edges, &outline(-cut_way)).unwrap().1.len(), 4, "{piece}: the cap outline");
        assert_eq!(s.select_body(Some(piece), Element::Edges, &outline(cut_way)).unwrap().1.len(), 0, "{piece}: the cut face outline");
    }
}

/// Legacy `golden_measure`: support planes, cylinder radii, the circle of a rim and point deltas, from the app's ruler.
#[test]
fn measure_planes_cylinders_rims_and_points() {
    let mut s = Session::new_part().unwrap();
    let block = box20(&mut s);
    let face = |dir: [f64; 3]| MeasureOperand::Face { body: block.into(), selection: Sel::Facing { dir, tol_deg: 1. } };
    let gap = s.measure(face([0., 0., 1.]), Some(face([0., 0., -1.]))).unwrap();
    assert_eq!((gap.distance_mm, gap.distance_kind, gap.angle_deg), (Some(20.), Some("support_plane_gap"), Some(0.)));
    let corner = s.measure(face([0., 0., 1.]), Some(face([1., 0., 0.]))).unwrap();
    assert_eq!((corner.distance_mm, corner.angle_deg), (None, Some(90.)));
    let points = s.measure(MeasureOperand::Point([0., 0., 0.]), Some(MeasureOperand::Point([3., 4., 0.]))).unwrap();
    assert_eq!((points.distance_mm, points.delta_mm), (Some(5.), Some([3., 4., 0.])));
    let edge = MeasureOperand::Edge {
        body: block.into(),
        selection: Sel::Ids(vec![s.topology(Some(block.into()), false).unwrap().edges[0].id]),
        at: None,
    };
    close(s.measure(edge, None).unwrap().length_mm.unwrap(), 20., 1e-9);
    refused(&mut s, "a point or planar face alone has no size", |s| s.measure(face([0., 0., 1.]), None));

    // A Ø8 pin 10 high: its wall and its rim.
    let pin_sk = s.sketch_create(&xy(), None).unwrap();
    s.sketch_circle(pin_sk, &n(40.), &n(0.), &n(8.), false).unwrap();
    let pin = extrude(&mut s, pin_sk, 10., "new_body");
    let wall = MeasureOperand::Face { body: pin.into(), selection: Sel::Kind(SelectionKind::Cylinder) };
    let r = s.measure(wall.clone(), None).unwrap();
    assert_eq!((r.radius_mm, r.diameter_mm), (Some(4.), Some(8.)));
    let rim_id = s
        .topology(Some(pin.into()), false)
        .unwrap()
        .edges
        .iter()
        .find(|e| e.kind == EdgeKind::Circle && (e.a[2] - 10.).abs() < 1e-6)
        .unwrap()
        .id;
    let rim = MeasureOperand::Edge { body: pin.into(), selection: Sel::Ids(vec![rim_id]), at: None };
    let r = s.measure(rim.clone(), None).unwrap();
    assert_eq!((r.radius_mm, r.diameter_mm), (Some(4.), Some(8.)));
    close(r.length_mm.unwrap(), 2. * std::f64::consts::PI * 4., 1e-6);
    let centre = MeasureOperand::Edge { body: pin.into(), selection: Sel::Ids(vec![rim_id]), at: Some(MeasureAt::Center) };
    let r = s.measure(centre, Some(MeasureOperand::Point([40., 0., 0.]))).unwrap();
    assert_eq!(r.delta_mm, Some([0., 0., -10.]));
    let r = s.measure(MeasureOperand::Point([50., 0., 5.]), Some(wall)).unwrap();
    assert_eq!((r.distance_mm, r.distance_kind), (Some(6.), Some("point_cylinder_surface")));
    // The rim against the top of the block: parallel, 10 below it (0.1.1 refused this pair).
    let r = s.measure(rim, Some(face([0., 0., 1.]))).unwrap();
    assert_eq!((r.distance_mm, r.distance_kind, r.angle_deg), (Some(10.), Some("circle_support_plane"), Some(0.)));
    let steps = undo_all(&mut s);
    assert_eq!(steps[..3], ["extrude", "sketch_add", "sketch_create"], "measuring adds no undo step: {steps:?}");
}

/// Legacy `golden_rename`, under the QymCAD 0.2 rule that a sketch and its timeline node are one name.
#[test]
fn rename_sketch_and_node_together_bodies_parts_and_refusals() {
    let mut s = Session::new_part().unwrap();
    let sk = rect(&mut s, 0., 0., 10., 6.);
    s.rename(RenameTarget::Sketch(sk), "profile").unwrap();
    let body = extrude(&mut s, sk, 5., "add");
    let r = s.rename(RenameTarget::Sketch(sk), "drawing").unwrap();
    assert_eq!((r.previous_name.as_str(), r.name.as_str(), r.changed), ("profile", "drawing", true));
    let info = s.info();
    assert_eq!(info.sketches[0].name, "drawing");
    assert_eq!(info.timeline.iter().find(|node| node.id == sk).unwrap().name, "drawing");
    assert_eq!(s.resolve("drawing").unwrap(), sk);
    assert!(s.resolve("profile").is_err());
    // The same name again changes nothing and takes no undo step.
    assert!(!s.rename(RenameTarget::Feature(sk), "drawing").unwrap().changed);
    assert_eq!(s.undo().unwrap().call.unwrap().tool, "rename");
    assert_eq!(s.info().timeline.iter().find(|node| node.id == sk).unwrap().name, "profile");
    assert_eq!(s.info().sketches[0].name, "profile");
    assert_eq!(s.resolve("profile").unwrap(), sk);
    // Body and feature labels are separate: the body keeps the feature's name in `name`.
    let r = s.rename(RenameTarget::Body(body.into()), "Housing").unwrap();
    assert_eq!((r.previous_name.as_str(), r.display_name.as_str()), ("Body 1", "Housing"));
    assert_eq!(s.result_bodies()[0].body_name, "Housing");
    assert_eq!(s.resolve_body("Housing").unwrap(), BodyId::Node(body));
    // The Part, by id and then by its new name.
    let part = s.resolve_part(&PartRef::Name("Part 1".into())).unwrap();
    s.rename(RenameTarget::Part(part), "Bracket").unwrap();
    assert_eq!(s.resolve_part(&PartRef::Name("Bracket".into())).unwrap(), part);
    assert!(s.info().components.iter().any(|c| c.id == part && c.name == "Bracket"));
    for (name, words) in [("  ", "empty after trimming"), ("a\nb", "control characters"), ("007", "interpreted as an id")] {
        refused(&mut s, words, |s| s.rename(RenameTarget::Feature(body), name));
    }
    refused(&mut s, "renaming a joint is not available in QymCAD 0.2", |s| s.rename(RenameTarget::Joint(1), "hinge"));
    let steps = undo_all(&mut s);
    assert_eq!(steps[..3], ["rename", "rename", "extrude"], "refusals left no undo step: {steps:?}");
}

/// Colour is the Part's in QymCAD 0.2: set, reset, kept in 3MF, and a no-op adds no undo step.
#[test]
fn appearance_colours_the_part_hides_bodies_and_exports_colour() {
    let mut s = Session::new_part().unwrap();
    let a = box20(&mut s);
    let b_sk = rect(&mut s, 50., 0., 10., 10.);
    let b = extrude(&mut s, b_sk, 5., "new_body");
    let palette = s.result_bodies()[0].color_rgb;
    assert_eq!(s.result_bodies()[0].color_source, "palette");
    let r = s.appearance(a.into(), None, Some(Some([17, 34, 51]))).unwrap();
    assert_eq!((r.color_rgb, r.color_source, r.scope.color, r.changed), ([17, 34, 51], "manual", "part", true));
    assert_eq!(r.lineage_root, s.info().active_component.unwrap());
    // Both bodies of the Part show it.
    assert!(s.result_bodies().iter().all(|body| body.color_rgb == [17, 34, 51] && body.color_source == "manual"));
    assert!(!s.appearance(b.into(), None, Some(Some([17, 34, 51]))).unwrap().changed);
    // The STEP file names the colour as sRGB fractions (17/255, 34/255, 51/255).
    let path = crate::scratch::path("stage4b-colour.step");
    s.export_bodies(ExportFormat::Step, &path, Quality::Draft, None, false).unwrap();
    let step = std::fs::read_to_string(&path).unwrap();
    let colours: Vec<[f64; 3]> = step
        .split("COLOUR_RGB(")
        .skip(1)
        .filter_map(|rest| {
            let args: Vec<f64> = rest.split(')').next()?.split(',').skip(1).filter_map(|v| v.trim().parse().ok()).collect();
            (args.len() == 3).then(|| [args[0], args[1], args[2]])
        })
        .collect();
    eprintln!("STEP colours: {colours:?}");
    assert!(!colours.is_empty(), "STEP carries the Part colour");
    for colour in colours {
        for (got, want) in colour.into_iter().zip([17., 34., 51.]) {
            close(got, want / 255., 1e-4);
        }
    }
    std::fs::remove_file(path).unwrap();
    let r = s.appearance(b.into(), Some(false), Some(None)).unwrap();
    assert_eq!((r.visible, r.color_rgb, r.color_source), (false, palette, "palette"));
    assert!(s.result_bodies().iter().any(|body| body.id == a && body.visible));
    let steps = undo_all(&mut s);
    assert_eq!(steps[..3], ["appearance", "appearance", "extrude"], "the no-op added no undo step: {steps:?}");
}
