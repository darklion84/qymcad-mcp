//! One tessellation per body per mesh export.
//!
//! QymCAD 0.2 tessellates every exact body it writes into a mesh file ([`Question::ExportMesh`]), and the server needs
//! the very same triangles again, for the report and for joining the points faces share (`export.rs`). Asked twice,
//! the kernel meshed twice; its time grows with the square of the triangles on one face (a sphere of 80,000 triangles:
//! 0.8 s; of a million: minutes), so the second question doubled the longest step of an export. The session's kernel is
//! opened through [`RememberingKernels`]: while an export keeps ([`ExportMeshes::keeping`]), each answer to that
//! question is remembered, and the server's own question is then given the remembered answer ([`Kept::give`]). Every
//! other door of the kernel passes straight through. The price is one more copy of each mesh, held from the app's
//! question until the server's own (or the end of the export).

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
    /// The export meshes the kernel itself made for this session: the body, and whether it was asked while keeping
    /// (the app's question) or not (the server's own).
    #[cfg(test)]
    pub(crate) meshed: Arc<Mutex<Vec<(BodyKey, bool)>>>,
}

impl ExportMeshes {
    pub(crate) fn phase(&self) -> MutexGuard<'_, Phase> {
        // a poisoned lock still holds a usable phase: at worst one answer less is kept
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
        self.meshes.meshed.lock().unwrap().push((*body, asked_in.is_some()));
        // an answer is kept for the export its question was asked in: one whose question was asked before this
        // export began keeping is not. The copy is made outside the lock.
        if let Some(copy) = asked_in.map(|_| answer.clone()) {
            if let Phase::Keeping { export, kept } = &mut *self.meshes.phase() {
                if asked_in == Some(*export) {
                    kept.insert(asked, copy);
                }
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

#[cfg(test)]
mod tests {
    use super::*;
    use qymcad_math::{Length, Point3};
    use qymcad_mesh::{FaceTriangles, Mesh, Triangle, TriangleIndex};
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A kernel that counts its export meshes and may run something while it makes one. Each mesh is its own: one
    /// triangle as wide as the count, on a face named by the count.
    #[derive(Default)]
    struct Counting {
        made: Arc<AtomicUsize>,
        meanwhile: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    }

    impl KernelSession for Counting {
        fn ask(&self, _: &Question) -> Result<Answer, KernelRefusal> {
            let made = self.made.fetch_add(1, Ordering::Relaxed) as u64 + 1;
            if let Some(run) = self.meanwhile.lock().unwrap().take() {
                run();
            }
            let point = |x: f64, y: f64| Point3 { x, y, z: 0.0 };
            let corners = vec![point(0.0, 0.0), point(made as f64, 0.0), point(0.0, 1.0)];
            let mesh = Mesh::new(corners, vec![Triangle::from([0, 1, 2])]).unwrap();
            let face = FaceTriangles { name: NameId::from_bits(made), triangles: vec![TriangleIndex::new(0)] };
            Ok(Answer::ExportMesh(Built::new(mesh, vec![face], Vec::new()).unwrap()))
        }
        fn quality(&self) -> GeomQuality {
            unimplemented!()
        }
        fn apply(&mut self, _: &BodyOperation, _: &dyn Stop) -> Result<Landed, KernelRefusal> {
            unimplemented!()
        }
        fn trial(&self, _: &BodyOperation, _: &dyn Stop) -> Result<TrialOutcome, KernelRefusal> {
            unimplemented!()
        }
        fn recognised_kinds(&self, _: &RecogniseAsk, _: &dyn Stop) -> Result<RecognisedKinds, KernelRefusal> {
            unimplemented!()
        }
        fn mesh(&self, _: BodyKey) -> Result<Built<NameId>, KernelRefusal> {
            unimplemented!()
        }
        fn drop_body(&mut self, _: BodyKey) {
            unimplemented!()
        }
        fn split(&mut self, _: &ParcelPlan) -> Vec<Parcel> {
            unimplemented!()
        }
        fn join(&mut self, _: Vec<Parcel>) {
            unimplemented!()
        }
        fn save_bodies(&self, _: &[BodyKey]) -> Result<BodyBlobs, KernelRefusal> {
            unimplemented!()
        }
        fn load_bodies(&mut self, _: &BodyBlobs) -> Result<(), KernelRefusal> {
            unimplemented!()
        }
        fn read(&self, _: &ExchangeSource, _: ExactFormat) -> Result<ExactTree, ExchangeError> {
            unimplemented!()
        }
        fn write(&self, _: &ExportTree, _: ExactFormat, _: LengthUnit) -> Result<Vec<u8>, ExchangeError> {
            unimplemented!()
        }
    }

    fn remembering() -> (Remembering, ExportMeshes, Arc<AtomicUsize>) {
        let (meshes, made) = (ExportMeshes::default(), Arc::new(AtomicUsize::new(0)));
        let kernel = Counting { made: made.clone(), meanwhile: Mutex::new(None) };
        (Remembering { kernel: Box::new(kernel), meshes: meshes.clone() }, meshes, made)
    }

    fn mesh_of(body: u64) -> Question {
        Question::ExportMesh { body: BodyKey::from_bits(body), deflection: Length::mm(0.2) }
    }

    fn built(answer: Answer) -> Built<NameId> {
        let Answer::ExportMesh(built) = answer else { panic!("not an export mesh: {answer:?}") };
        built
    }

    #[test]
    fn an_answer_is_kept_while_the_app_writes_and_given_once() {
        let (kernel, meshes, made) = remembering();
        let made = || made.load(Ordering::Relaxed);
        kernel.ask(&mesh_of(1)).unwrap();
        kernel.ask(&mesh_of(1)).unwrap();
        assert_eq!(made(), 2, "nothing is kept outside an export");
        let kept = meshes.keeping();
        let for_the_app = built(kernel.ask(&mesh_of(1)).unwrap());
        assert_eq!(made(), 3);
        kept.give();
        kernel.ask(&mesh_of(2)).unwrap();
        assert_eq!(made(), 4, "another body is the kernel's");
        kernel.ask(&Question::ExportMesh { body: BodyKey::from_bits(1), deflection: Length::mm(0.05) }).unwrap();
        assert_eq!(made(), 5, "another deflection is the kernel's");
        let given = built(kernel.ask(&mesh_of(1)).unwrap());
        assert_eq!(made(), 5, "the kept answer is given");
        assert_eq!(given, for_the_app, "whole: the mesh and its faces");
        kernel.ask(&mesh_of(1)).unwrap();
        assert_eq!(made(), 6, "and given once");
        drop(kept);
        assert!(matches!(*meshes.phase(), Phase::Off));
    }

    #[test]
    fn nothing_kept_outlives_an_export_that_ends_while_keeping() {
        let (kernel, meshes, made) = remembering();
        let kept = meshes.keeping();
        kernel.ask(&mesh_of(1)).unwrap();
        assert!(matches!(&*meshes.phase(), Phase::Keeping { kept, .. } if kept.len() == 1));
        drop(kept);
        assert!(matches!(*meshes.phase(), Phase::Off));
        let next = meshes.keeping();
        next.give();
        kernel.ask(&mesh_of(1)).unwrap();
        assert_eq!(made.load(Ordering::Relaxed), 2, "the next export does not see it");
    }

    /// An export refused after the app wrote ends while giving, with answers the server never asked for.
    #[test]
    fn nothing_kept_outlives_an_export_that_ends_while_giving() {
        let (kernel, meshes, made) = remembering();
        let kept = meshes.keeping();
        kernel.ask(&mesh_of(1)).unwrap();
        kernel.ask(&mesh_of(2)).unwrap();
        kept.give();
        kernel.ask(&mesh_of(1)).unwrap();
        assert!(matches!(&*meshes.phase(), Phase::Giving(kept) if kept.len() == 1));
        drop(kept);
        assert!(matches!(*meshes.phase(), Phase::Off));
        kernel.ask(&mesh_of(2)).unwrap();
        assert_eq!(made.load(Ordering::Relaxed), 3, "the answer left is not given later");
    }

    /// A question asked in one export and answered when the next one keeps is not kept for the next.
    #[test]
    fn a_late_answer_is_not_kept_for_another_export() {
        let (meshes, made) = (ExportMeshes::default(), Arc::new(AtomicUsize::new(0)));
        let first = meshes.keeping();
        let next: Arc<Mutex<Option<Kept>>> = Arc::default();
        let (later, slot) = (meshes.clone(), next.clone());
        let meanwhile: Box<dyn FnOnce() + Send> = Box::new(move || {
            drop(first);
            *slot.lock().unwrap() = Some(later.keeping());
        });
        let kernel = Counting { made: made.clone(), meanwhile: Mutex::new(Some(meanwhile)) };
        let kernel = Remembering { kernel: Box::new(kernel), meshes: meshes.clone() };
        kernel.ask(&mesh_of(1)).unwrap();
        assert!(matches!(&*meshes.phase(), Phase::Keeping { kept, .. } if kept.is_empty()));
        next.lock().unwrap().as_ref().unwrap().give();
        kernel.ask(&mesh_of(1)).unwrap();
        assert_eq!(made.load(Ordering::Relaxed), 2);
    }
}
