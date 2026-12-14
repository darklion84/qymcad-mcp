//! One tessellation per body per mesh export.
//!
//! QymCAD 0.2 tessellates every exact body it writes into a mesh file ([`Question::ExportMesh`]), and the server needs
//! the very same triangles again, for the report and for joining the points faces share (`export.rs`). Asked twice,
//! the kernel meshed twice; its time grows with the square of the triangles on one face (a sphere of 80,000 triangles:
//! 0.8 s; of a million: minutes), so the second question doubled the longest step of an export. The session's kernel is
//! opened through [`RememberingKernels`]: while an export keeps ([`ExportMeshes::keeping`]), each answer to that
//! question is remembered, and the server's own question is then given the remembered answer ([`Kept::give`]). Every
//! other door of the kernel passes straight through. The price is one more copy of each mesh for the length of the
//! app's write.

use qymcad_kernel_port::{
    Answer, BodyBlobs, BodyKey, BodyOperation, ExactFormat, ExactTree, ExchangeError, ExchangeSource, ExportTree, GeomQuality,
    KernelFactory, KernelRefusal, KernelSession, KernelSettings, Landed, LengthUnit, NameId, Parcel, ParcelPlan, Question, RecogniseAsk,
    RecognisedKinds, Stop, TrialOutcome,
};
use qymcad_mesh::Built;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

/// A body at a deflection (the bits of its millimetres).
type Asked = (BodyKey, u64);

#[derive(Default)]
pub(crate) enum Phase {
    /// No export runs: nothing is remembered.
    #[default]
    Off,
    /// The app writes the file of the export of this number: the answers to its questions are remembered.
    Keeping { export: u64, kept: HashMap<Asked, Answer> },
    /// The server reads the same meshes: each is given once and forgotten.
    Giving(HashMap<Asked, Answer>),
}

/// The export meshes one session remembers, shared with the kernel sessions it opened.
#[derive(Clone, Default)]
pub(crate) struct ExportMeshes {
    phase: Arc<Mutex<Phase>>,
    /// The exports that kept so far: the number of the last one.
    exports: Arc<std::sync::atomic::AtomicU64>,
    /// How many export meshes the kernel itself made for this session.
    #[cfg(test)]
    pub(crate) meshed: Arc<std::sync::atomic::AtomicUsize>,
}

impl ExportMeshes {
    pub(crate) fn phase(&self) -> MutexGuard<'_, Phase> {
        // the phase is replaced whole under the lock, so a poisoned lock still holds a whole one
        self.phase.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Remember the export meshes the kernel is asked for from now until the answer is dropped.
    pub(crate) fn keeping(&self) -> Kept {
        let export = self.exports.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        *self.phase() = Phase::Keeping { export, kept: HashMap::new() };
        Kept(self.clone())
    }
}

/// The meshes of one export; dropping it forgets them, on every way out.
pub(crate) struct Kept(ExportMeshes);

impl Kept {
    /// The app is done writing: the meshes remembered are given to the questions that follow, once each.
    pub(crate) fn give(&self) {
        let mut phase = self.0.phase();
        if let Phase::Keeping { kept, .. } = std::mem::take(&mut *phase) {
            *phase = Phase::Giving(kept);
        }
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        *self.0.phase() = Phase::Off;
    }
}

/// QymCAD's kernel factory, opening sessions that remember export meshes into `meshes`.
pub(crate) struct RememberingKernels {
    pub(crate) kernels: Arc<dyn KernelFactory>,
    pub(crate) meshes: ExportMeshes,
}

impl KernelFactory for RememberingKernels {
    fn session(&self, settings: KernelSettings) -> Box<dyn KernelSession> {
        Box::new(Remembering { kernel: self.kernels.session(settings), meshes: self.meshes.clone() })
    }
}

/// A kernel session of QymCAD with its export meshes remembered. The parcels of a wave are the kernel's own sessions
/// and go back to it as they came.
struct Remembering {
    kernel: Box<dyn KernelSession>,
    meshes: ExportMeshes,
}

impl KernelSession for Remembering {
    fn ask(&self, question: &Question) -> Result<Answer, KernelRefusal> {
        let Question::ExportMesh { body, deflection } = question else { return self.kernel.ask(question) };
        let asked = (*body, deflection.mm.to_bits());
        let asked_in = match &mut *self.meshes.phase() {
            Phase::Giving(kept) => match kept.remove(&asked) {
                Some(answer) => return Ok(answer),
                None => None,
            },
            Phase::Keeping { export, .. } => Some(*export),
            Phase::Off => None,
        };
        // the lock is not held while the kernel works
        let answer = self.kernel.ask(question)?;
        #[cfg(test)]
        self.meshes.meshed.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        // an answer is kept for the export its question was asked in: one that comes late, from a job an earlier
        // export left running, is not
        if let Phase::Keeping { export, kept } = &mut *self.meshes.phase() {
            if asked_in == Some(*export) {
                kept.insert(asked, answer.clone());
            }
        }
        Ok(answer)
    }

    fn quality(&self) -> GeomQuality {
        self.kernel.quality()
    }

    fn apply(&mut self, op: &BodyOperation, stop: &dyn Stop) -> Result<Landed, KernelRefusal> {
        self.kernel.apply(op, stop)
    }

    fn trial(&self, op: &BodyOperation, stop: &dyn Stop) -> Result<TrialOutcome, KernelRefusal> {
        self.kernel.trial(op, stop)
    }

    fn recognised_kinds(&self, ask: &RecogniseAsk, stop: &dyn Stop) -> Result<RecognisedKinds, KernelRefusal> {
        self.kernel.recognised_kinds(ask, stop)
    }

    fn mesh(&self, body: BodyKey) -> Result<Built<NameId>, KernelRefusal> {
        self.kernel.mesh(body)
    }

    fn drop_body(&mut self, body: BodyKey) {
        self.kernel.drop_body(body);
    }

    fn split(&mut self, plan: &ParcelPlan) -> Vec<Parcel> {
        self.kernel.split(plan)
    }

    fn join(&mut self, done: Vec<Parcel>) {
        self.kernel.join(done);
    }

    fn save_bodies(&self, bodies: &[BodyKey]) -> Result<BodyBlobs, KernelRefusal> {
        self.kernel.save_bodies(bodies)
    }

    fn load_bodies(&mut self, blobs: &BodyBlobs) -> Result<(), KernelRefusal> {
        self.kernel.load_bodies(blobs)
    }

    fn read(&self, file: &ExchangeSource, format: ExactFormat) -> Result<ExactTree, ExchangeError> {
        self.kernel.read(file, format)
    }

    fn write(&self, tree: &ExportTree, format: ExactFormat, unit: LengthUnit) -> Result<Vec<u8>, ExchangeError> {
        self.kernel.write(tree, format, unit)
    }
}
