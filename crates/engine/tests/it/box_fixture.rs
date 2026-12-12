//! Build fixtures through QymCAD's public operation door. No modelling tool is needed to prepare the files.

use qymcad_doc::{
    BasePlane, BodyRef, Combine, EntityUse, FeatureKind, NodePlace, Picked, PrimitiveFeature, PrimitiveShape, ProjectionFollow, TopoRef,
    Value, ValueInput,
};
use qymcad_home::{Home, RunId, UnixSecs};
use qymcad_jobs::RunMode;
use qymcad_kernel_port::DiagnosticSink;
use qymcad_math::{Angle, Placement, Point2, Point3};
use qymcad_occt::OcctFactory;
use qymcad_ops::{FaceRef, FeatureOp, NewFeature, NewSketch, OpRequest, ProjSource, ProjectInto, SketchOp, SketchSeat};
use qymcad_rebuild::{BodyKey, RebuildEnd};
use qymcad_session::{FileOutcome, FileRequest, NoJournal, NoRunsSeen, OpOutcome, Session, SessionStart};
use qymcad_settings::{AutosaveEvery, GeneralSettings};
use qymcad_threads::{ThreadCount, ThreadPool};
use qymcad_view::{Camera, Orbit, Projection, Scale, SceneExtent, ScreenPoint, ScreenRect, ScreenVec, View};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(super) fn box_file(parameter: &str, with_projection: bool, path: &Path) {
    // Bootstrap the public Stage 0 benchmark in a test-specific Home.
    OcctFactory::bound_heaps();
    let pool = ThreadPool::start(ThreadCount::new(2)).unwrap();
    let kernels = Arc::new(OcctFactory::start(&pool.budget(), &DiagnosticSink::silent()).unwrap());
    let mut native = Session::new(SessionStart {
        run: RunId::of_this_process(UnixSecs::now()),
        home: Home::under(path.with_extension("home")),
        general: GeneralSettings { autosave: AutosaveEvery::Never, ..GeneralSettings::default() },
        kernels,
        threads: pool.budget(),
        mode: RunMode::Inline,
        view: View::Space(Camera {
            frame: Placement::IDENTITY,
            orbit: Orbit { yaw: Angle::degrees(-45.0), pitch: Angle::degrees(30.0), roll: Angle::degrees(0.0) },
            target: Point3::ORIGIN,
            scale: Scale::px_per_mm(4.0),
            framed_at: Scale::px_per_mm(4.0),
            projection: Projection::Ortho,
            viewport: ScreenRect::at(ScreenPoint { x: 0.0, y: 0.0 }, ScreenVec { x: 800.0, y: 600.0 }),
            scene: SceneExtent::Unmeasured,
        }),
        journal: Box::new(NoJournal),
        diagnostics: DiagnosticSink::silent(),
        producer: qymcad_doc::Producer { build: "stage1b test fixture".into() },
        now: Instant::now(),
        runs: Arc::new(NoRunsSeen),
    })
    .unwrap();
    settle(&mut native);
    let part = native.read().context().active().unwrap();
    let input = if parameter == "height" { 10.0 } else { 20.0 };
    done(
        &mut native,
        OpRequest::Value(qymcad_ops::ValueOp::AddParam(qymcad_ops::NewParam {
            name: qymcad_value::Ident::new(parameter).unwrap(),
            value: ValueInput::Literal(input),
        })),
    );
    let driver = Value::typed(ValueInput::of_text(parameter).unwrap());
    let made = done(
        &mut native,
        OpRequest::Feature(FeatureOp::Create(Box::new(NewFeature {
            spec: FeatureKind::Primitive(PrimitiveFeature {
                shape: PrimitiveShape::Box {
                    width: if parameter == "width" { driver.clone() } else { Value::literal(20.0) },
                    depth: Value::literal(20.0),
                    height: if parameter == "height" { driver } else { Value::literal(10.0) },
                },
                placement: Placement::IDENTITY,
                combine: Combine::NewBody,
            }),
            part,
            place: NodePlace::AtBar,
        }))),
    );
    let body = BodyKey::own(qymcad_doc::first_node(&made).unwrap());
    if with_projection {
        let side = *native
            .read()
            .derived()
            .body(body)
            .unwrap()
            .normals
            .iter()
            .find(|(_, normal)| normal.get().y < -0.999)
            .expect("front normal")
            .0;
        let made = done(
            &mut native,
            OpRequest::Sketch(SketchOp::Create(NewSketch { seat: SketchSeat::World(BasePlane::Xz), part, origin: Point2::ORIGIN })),
        );
        let sketch = made
            .iter()
            .find_map(|id| match id {
                qymcad_doc::AnyId::Sketch(sketch) => Some(*sketch),
                _ => None,
            })
            .unwrap();
        done(
            &mut native,
            OpRequest::Sketch(SketchOp::Project(ProjectInto {
                sketch,
                source: ProjSource::FaceOutline(FaceRef {
                    body: BodyRef::from(body),
                    face: TopoRef::one(Picked { name: side, seen: None }),
                }),
                follow: ProjectionFollow::Associative,
                usage: EntityUse::Construction,
            })),
        );
    }
    assert_eq!(native.read().derived().report().ended, RebuildEnd::Done);
    assert!(native.read().faults().is_empty(), "{:?}", native.read().faults());
    let request = native.file(FileRequest::SaveAs(path.to_owned()));
    assert!(matches!(request, FileOutcome::Started(_)), "{request:?}");
    settle(&mut native);
    assert_eq!(native.read().file().saved.key(), Some(native.read().head().key));
    assert_eq!(native.read().file().path.as_deref(), Some(path));
}

fn done(native: &mut Session, request: OpRequest) -> Vec<qymcad_doc::AnyId> {
    let outcome = native.run(&request);
    settle(native);
    match outcome {
        OpOutcome::Done { made, .. } => made,
        other => panic!("expected a native commit for {request:?}, got {other:?}"),
    }
}

fn settle(native: &mut Session) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let tick = native.tick(Instant::now());
        let read = native.read();
        if tick.running.is_empty() && tick.landed == 0 && read.derived().whole() && read.derived().for_doc() == Some(read.head().rev) {
            return;
        }
        assert!(Instant::now() < deadline, "native test fixture did not settle");
        std::thread::sleep(Duration::from_millis(1));
    }
}

pub(super) fn assert_volume(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1e-3, "volume {actual} mm³, expected {expected} mm³");
}
