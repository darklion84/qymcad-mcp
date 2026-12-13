//! Isolated, synchronous QymCAD session and its process-wide kernel runtime.

use crate::error::{Error, Result};
use crate::files::{sweep_scratch, FileAssociation, Scratch};
use crate::history::{ToolHistory, UNDO_LIMIT};
use crate::Id;
use qymcad_doc::{AnyId, DocRev};
use qymcad_home::{Home, RunId, UnixSecs};
use qymcad_jobs::RunMode;
use qymcad_kernel_port::DiagnosticSink;
use qymcad_math::{Angle, Placement, Point3};
use qymcad_occt::OcctFactory;
use qymcad_ops::OpRequest;
use qymcad_phrase::{LanguageChoice, LanguageCode, Said};
use qymcad_session::{NoJournal, NoRunsSeen, OpOutcome, Session as NativeSession, SessionStart};
use qymcad_settings::{AutosaveEvery, GeneralSettings, UndoCap};
use qymcad_threads::{ThreadCount, ThreadPool};
use qymcad_view::{Camera, Orbit, Projection, Scale, SceneExtent, ScreenPoint, ScreenRect, ScreenVec, View};
use qymcad_words::{Catalogue, KeyStyle, SystemLocale, Words};
use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

pub(crate) use crate::report::{serialize_coordinate, serialize_coordinates};
pub use crate::report::{BodyInfo, NodeIssue, Rebuild};

pub(crate) const NATIVE_UNDO_CAP: u32 = (UNDO_LIMIT as u32 + 1) * 512;

struct KernelRuntime {
    factory: Arc<OcctFactory>,
    pool: ThreadPool,
}

fn runtime() -> Result<&'static KernelRuntime> {
    static RUNTIME: OnceLock<Result<KernelRuntime>> = OnceLock::new();
    RUNTIME
        .get_or_init(|| {
            bound_kernel_heaps();
            let startup_error = |error: &dyn fmt::Debug| Error::Internal(format!("cannot start OCCT runtime: {error:?}"));
            let pool = ThreadPool::start(ThreadCount::new(2)).map_err(|error| startup_error(&error))?;
            let factory = Arc::new(OcctFactory::start(&pool.budget(), &DiagnosticSink::silent()).map_err(|error| startup_error(&error))?);
            Ok(KernelRuntime { factory, pool })
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// The thread budget of the process-wide pool, for work the app spreads over it (the CPU renderer's bands).
pub(crate) fn thread_budget() -> Result<qymcad_threads::ThreadBudget> {
    Ok(runtime()?.pool.budget())
}

/// Call first in the server process, before starting threads.
pub fn bound_kernel_heaps() {
    static BOUND: std::sync::Once = std::sync::Once::new();
    BOUND.call_once(|| {
        OcctFactory::bound_heaps();
        sweep_scratch(&std::env::temp_dir());
    });
}

pub(crate) fn words() -> &'static Words {
    static WORDS: OnceLock<Words> = OnceLock::new();
    WORDS.get_or_init(|| {
        Words::new(
            Arc::new(Catalogue::embedded()),
            &LanguageChoice::Chosen(LanguageCode::english()),
            &SystemLocale::stand_in("en"),
            KeyStyle::Plain,
        )
    })
}

pub struct Session {
    pub(crate) native: NativeSession,
    pub(crate) history: ToolHistory,
    pub(crate) association: FileAssociation,
    pub(crate) scratch: Scratch,
    pub(crate) volumes: BTreeMap<qymcad_rebuild::BodyKey, f64>,
    pub(crate) body_bounds: BTreeMap<qymcad_rebuild::BodyKey, qymcad_math::Box3>,
    /// Shell and solid counts of current solid bodies, read with the volumes (sealed-void diagnostic).
    pub(crate) shells: BTreeMap<qymcad_rebuild::BodyKey, (u32, u32)>,
    pub(crate) volume_revision: Option<DocRev>,
    /// The display build each body was measured on ([`Session::refresh_volumes`]): a body whose build is the very same
    /// after a revision that did not touch it (a placement, a navigation, a new Part) keeps its measurements.
    pub(crate) measured_builds: BTreeMap<qymcad_rebuild::BodyKey, crate::report::MeasuredBuild>,
    /// The new pieces each Split faces node cut when it was last built at a call's start: kept while the node is
    /// suppressed or past the rollback marker, so that building it again is judged against them (F-188, D2-3).
    pub(crate) split_cuts_seen: BTreeMap<qymcad_doc::Id<qymcad_doc::Node>, std::collections::BTreeSet<u64>>,
    /// The pieces of the splits as last checked ([`crate::split::SplitMemo`]).
    pub(crate) split_memo: crate::split::SplitMemo,
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session").field("path", &self.path()).field("key", &self.native.read().head().key).finish_non_exhaustive()
    }
}

impl Session {
    /// A new document with one empty part, ready to model in.
    pub fn new_part() -> Result<Self> {
        let runtime = runtime()?;
        let scratch = Scratch::in_dir(&std::env::temp_dir())?;
        let native = NativeSession::new(SessionStart {
            run: RunId::of_this_process(UnixSecs::now()),
            home: Home::under(scratch.path().join("home")),
            general: GeneralSettings { autosave: AutosaveEvery::Never, undo_cap: UndoCap(NATIVE_UNDO_CAP), ..GeneralSettings::default() },
            kernels: runtime.factory.clone(),
            threads: runtime.pool.budget(),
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
            producer: qymcad_doc::Producer { build: format!("qymcad-mcp {}", env!("CARGO_PKG_VERSION")) },
            now: Instant::now(),
            runs: Arc::new(NoRunsSeen),
        })
        .map_err(|error| Error::Internal(format!("cannot start QymCAD session: {}", words().say(&error.phrase()))))?;
        let mut session = Self {
            native,
            scratch,
            history: ToolHistory::default(),
            association: FileAssociation::default(),
            volumes: BTreeMap::new(),
            body_bounds: BTreeMap::new(),
            shells: BTreeMap::new(),
            volume_revision: None,
            measured_builds: BTreeMap::new(),
            split_cuts_seen: BTreeMap::new(),
            split_memo: crate::split::SplitMemo::default(),
        };
        session.settle()?;
        Ok(session)
    }

    /// Wait for both the committed revision and its automatic follow-up edits.
    pub(crate) fn settle(&mut self) -> Result<()> {
        let inactivity = Duration::from_secs(30);
        let mut last_progress = Instant::now();
        let mut derived_rev = self.native.read().derived().rev();
        let mut running = Vec::new();
        loop {
            self.check_native_step_budget()?;
            let tick = self.native.tick(Instant::now());
            self.check_native_step_budget()?;
            let read = self.native.read();
            let revision = read.derived().rev();
            if revision != derived_rev || tick.landed != 0 || tick.running != running {
                last_progress = Instant::now();
                derived_rev = revision;
                running = tick.running;
            }
            if read.dialogs().iter().any(|d| matches!(d, qymcad_session::Dialog::SeatLost(_))) {
                self.native.seats_answered();
                continue;
            }
            if running.is_empty() && tick.landed == 0 && read.derived().whole() && read.derived().for_doc() == Some(read.head().rev) {
                return Ok(());
            }
            if last_progress.elapsed() >= inactivity {
                return Err(Error::Internal(format!(
                    "QymCAD did not settle: head {:?}, derived {:?}, rebuild {:?}",
                    read.head().rev,
                    read.derived().for_doc(),
                    read.derived().report().ended
                )));
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    pub(crate) fn run(&mut self, request: &OpRequest) -> Result<Vec<AnyId>> {
        self.check_native_step_budget()?;
        let read = self.native.read();
        let before = read.head().key;
        let told = read.board().told();
        let value_edit = matches!(request, OpRequest::Value(qymcad_ops::ValueOp::SetValue(_)));
        let array_faults = value_edit.then(|| self.array_copy_faults());
        let sketch_patterns = value_edit.then(|| self.sketch_pattern_sizes());
        let outcome = self.native.run(request);
        if let Some(before) = array_faults {
            for (id, total) in self.array_copy_faults() {
                if before.get(&id) != Some(&total) {
                    crate::patterns::check_total(total)?;
                }
            }
        }
        if let Some(before) = sketch_patterns {
            for (pattern, (sketch, total)) in self.sketch_pattern_sizes() {
                if before.get(&pattern).is_none_or(|(_, was)| *was != total) {
                    let error = crate::sketch::patterns::check_total(total).expect_err("listed past the limit");
                    let sketch = self.sketch_node(sketch).map_or(sketch.raw(), |n| n.raw());
                    return Err(Error::Invalid(format!(
                        "sketch pattern {} of sketch {sketch}: {error}; edit refused atomically, the document is unchanged",
                        pattern.raw()
                    )));
                }
            }
        }
        let committed = self.native.read().head().key;
        self.settle()?;
        let after = self.native.read();
        let native_unwound = after.board().told_since(told).any(|entry| {
            entry.source == qymcad_notice::Source::Rebuild && entry.notice.phrase.key.text() == "session-rebuild-failed-undone"
        });
        if matches!(outcome, OpOutcome::Done { .. }) {
            if after.head().key == before && (committed != before || native_unwound) {
                return Err(Error::Internal("kernel failure, the document is as it was".into()));
            }
            if native_unwound {
                return Err(Error::Internal("kernel failure during rebuild".into()));
            }
        }
        match outcome {
            OpOutcome::Done { made, .. } => Ok(made),
            OpOutcome::Unchanged => Ok(Vec::new()),
            OpOutcome::Refused(error) => Err(Error::Invalid(words().say(&error.phrase()))),
            other => Err(Error::Internal(format!("unexpected QymCAD operation outcome: {other:?}"))),
        }
    }
}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// While set, [`Self::result_bodies`] skips the exact reporting tessellation: `bbox` is zero and `area` the cached
    /// display mesh's, everything else as usual. For `batch`, which discards its steps' body reports (review item E2.5:
    /// a quarter of a 50-step batch on an 8-body assembly); no decision may read those fields while it is set.
    pub fn defer_body_metrics(&mut self, deferred: bool) {}

    /// Highest currently visible record id among the tool creation results.
    pub fn next_id(&self) -> Id {
        let read = self.native.read();
        let doc = read.doc();
        doc.timeline()
            .nodes()
            .ids()
            .map(qymcad_doc::Id::raw)
            .chain(doc.sketches().ids().map(qymcad_doc::Id::raw))
            .chain(doc.planes().ids().map(qymcad_doc::Id::raw))
            .chain(doc.params().ids().map(qymcad_doc::Id::raw))
            .max()
            .unwrap_or_default()
    }
}

/// Test-only faults for paths a real session reaches only under load or with a solver that returns no count: the wait
/// for a started file read gives up, and the sketch read fails.
pub(crate) mod faults {
    #[cfg(test)]
    thread_local! {
        static READ_WAIT_FAILS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        static DETAIL_FAILS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    /// Whether a test made the wait for a started file read give up at once.
    pub(crate) fn read_wait_fails() -> bool {
        #[cfg(test)]
        return READ_WAIT_FAILS.get();
        #[cfg(not(test))]
        false
    }

    /// Whether a test made the sketch read fail.
    pub(crate) fn detail_fails() -> bool {
        #[cfg(test)]
        return DETAIL_FAILS.get();
        #[cfg(not(test))]
        false
    }

    #[cfg(test)]
    pub(crate) fn set_read_wait_fails(fails: bool) {
        READ_WAIT_FAILS.set(fails);
    }

    #[cfg(test)]
    pub(crate) fn set_detail_fails(fails: bool) {
        DETAIL_FAILS.set(fails);
    }
}
