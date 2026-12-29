//! Worker latar belakang untuk Import STEP (Fase 7 — "tessellation di
//! thread terpisah" dari `docs/PLAN.md`). Import STEP adalah satu-satunya
//! operasi kernel yang realistis blocking lama (file besar → `read_step` +
//! `tessellate` bisa makan waktu berarti). Worker membaca file lalu
//! mengirim `KernelShape` + `KernelMesh` hasilnya lewat channel; UI thread
//! mengambilnya tiap frame lewat [`ImportWorker::poll`].
//!
//! Kernel tanpa kunci global (`ducad_kernel::THREAD_SAFE`, PLAN_MIGRASI_TRUCK
//! 5.4): import berjalan sungguh paralel dengan operasi di UI thread (diuji di
//! `ducad-kernel/tests/truck_concurrency.rs`).

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};


use ducad_kernel::{KernelMesh, KernelShape};

/// Satu permintaan import — `name` sudah diturunkan dari nama file di sisi
/// pemanggil (`pick_open_path` sebelumnya), supaya worker tidak perlu tahu
/// apa-apa soal `PathBuf` selain membacanya.
pub struct ImportJob {
    pub name: String,
    pub path: PathBuf,
}

/// Hasil satu `ImportJob` — `outcome` berisi `KernelShape` dan `KernelMesh`
/// yang di-tessellate di background thread, atau pesan error.
pub struct ImportResult {
    pub name: String,
    pub outcome: Result<(KernelShape, KernelMesh), String>,
}

/// Handle sisi UI thread: `submit` menjalankan job di thread-nya sendiri
/// (non-blocking), `poll` dipanggil tiap frame (non-blocking, `try_recv`)
/// untuk mengambil hasil yang sudah siap, `cancel_all` melepas job yang
/// sedang berjalan.
///
/// Satu thread per job: `read_step` tidak bisa diinterupsi di tengah jalan,
/// jadi "batal" berarti hasil job itu dibuang saat tiba, dan job lain tidak
/// ikut tertahan di belakangnya (dulu satu thread berumur panjang memproses
/// job berurutan, sehingga file besar yang dibatalkan tetap memblokir antrean).
pub struct ImportWorker {
    sender: Sender<(u64, ImportResult)>,
    receiver: Receiver<(u64, ImportResult)>,
    next_id: u64,
    active: Vec<ActiveJob>,
    cancelled: std::collections::HashSet<u64>,
}

/// Job yang hasilnya masih ditunggu (untuk indikator sibuk di kanvas).
#[derive(Debug, Clone)]
pub struct ActiveJob {
    pub id: u64,
    pub name: String,
    pub started: std::time::Instant,
}

impl ImportWorker {
    pub fn spawn() -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            sender,
            receiver,
            next_id: 0,
            active: Vec::new(),
            cancelled: Default::default(),
        }
    }

    pub fn submit(&mut self, job: ImportJob) {
        self.next_id += 1;
        let id = self.next_id;
        self.active.push(ActiveJob {
            id,
            name: job.name.clone(),
            started: std::time::Instant::now(),
        });
        let tx = self.sender.clone();
        let ImportJob { name, path } = job;
        let path_inline = path.clone();
        let name_inline = name.clone();
        let spawned = std::thread::Builder::new()
            .name("ducad-import".to_string())
            .spawn(move || {
                let outcome = import_one(&path);
                let _ = tx.send((id, ImportResult { name, outcome }));
            });
        if let Err(e) = spawned {
            // Thread gagal dibuat: impor langsung di thread pemanggil (lambat,
            // tetapi tidak crash; ADR 0009).
            log::error!("thread import gagal dibuat ({e}); impor berjalan di UI thread");
            let outcome = import_one(&path_inline);
            let _ = self.sender.send((id, ImportResult { name: name_inline, outcome }));
        }
    }

    /// Ambil SEMUA hasil yang sudah siap sejak `poll` terakhir; hasil job
    /// yang dibatalkan dibuang.
    pub fn poll(&mut self) -> Vec<ImportResult> {
        let mut out = Vec::new();
        for (id, res) in self.receiver.try_iter() {
            if self.cancelled.remove(&id) {
                log::info!("hasil impor yang dibatalkan dibuang: {}", res.name);
                continue;
            }
            self.active.retain(|j| j.id != id);
            out.push(res);
        }
        out
    }

    /// Job yang masih ditunggu, urut waktu kirim.
    pub fn active(&self) -> &[ActiveJob] {
        &self.active
    }

    pub fn pending(&self) -> usize {
        self.active.len()
    }

    /// Lepas semua job yang sedang berjalan; mengembalikan namanya.
    pub fn cancel_all(&mut self) -> Vec<String> {
        let jobs = std::mem::take(&mut self.active);
        self.cancelled.extend(jobs.iter().map(|j| j.id));
        jobs.into_iter().map(|j| j.name).collect()
    }
}

fn import_one(path: &std::path::Path) -> Result<(KernelShape, KernelMesh), String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    if ext == "stl" {
        let mesh = ducad_io::read_stl(path).map_err(|e| e.to_string())?;
        let shape = ducad_kernel::KernelShape::empty();
        Ok((shape, mesh))
    } else if matches!(ext.as_str(), "3mf" | "obj" | "gltf" | "glb") {
        // Paritas 3.10: mesh (tanpa B-rep); beberapa objek digabung jadi satu.
        let meshes = ducad_io::mesh_formats::read_mesh_file(path).map_err(|e| e.to_string())?;
        let refs: Vec<&KernelMesh> = meshes.iter().map(|m| &m.mesh).collect();
        Ok((ducad_kernel::KernelShape::empty(), KernelMesh::merge(&refs)))
    } else if matches!(ext.as_str(), "igs" | "iges") {
        // Paritas 3.11: IGES → B-rep lewat penerjemah SolidCraft.
        let (shapes, warnings) = ducad_kernel::iges::read_iges(path).map_err(|e| e.to_string())?;
        for w in warnings {
            log::warn!("IGES: {w}");
        }
        let shape = if shapes.len() == 1 {
            shapes.into_iter().next().map(|(_, s)| s).ok_or("IGES kosong")?
        } else {
            let refs: Vec<&ducad_kernel::KernelShape> = shapes.iter().map(|(_, s)| s).collect();
            ducad_kernel::make_compound(&refs).map_err(|e| e.to_string())?
        };
        let mesh = shape.tessellate();
        Ok((shape, mesh))
    } else {
        let shape = ducad_kernel::KernelShape::read_step(path).map_err(|e| e.to_string())?;
        let mesh = shape.tessellate();
        Ok((shape, mesh))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait_results(w: &mut ImportWorker, n: usize) -> Vec<ImportResult> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let mut got = Vec::new();
        while got.len() < n && std::time::Instant::now() < deadline {
            got.extend(w.poll());
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        got
    }

    #[test]
    fn failed_import_reports_error_and_clears_pending() {
        let mut w = ImportWorker::spawn();
        w.submit(ImportJob { name: "missing.step".into(), path: "/nonexistent/missing.step".into() });
        assert_eq!(w.pending(), 1);
        let got = wait_results(&mut w, 1);
        assert_eq!(got.len(), 1);
        assert!(got[0].outcome.is_err());
        assert_eq!(w.pending(), 0);
    }

    #[test]
    fn cancelled_job_result_is_discarded_and_later_jobs_still_arrive() {
        let mut w = ImportWorker::spawn();
        w.submit(ImportJob { name: "a.step".into(), path: "/nonexistent/a.step".into() });
        assert_eq!(w.cancel_all(), vec!["a.step".to_string()]);
        assert_eq!(w.pending(), 0);
        w.submit(ImportJob { name: "b.stl".into(), path: "/nonexistent/b.stl".into() });
        let got = wait_results(&mut w, 1);
        // Hasil `a` (bila sempat tiba) dibuang; hanya `b` yang keluar.
        std::thread::sleep(std::time::Duration::from_millis(50));
        let mut all: Vec<String> = got.into_iter().map(|r| r.name).collect();
        all.extend(w.poll().into_iter().map(|r| r.name));
        assert_eq!(all, vec!["b.stl".to_string()]);
        assert_eq!(w.pending(), 0);
    }
}
