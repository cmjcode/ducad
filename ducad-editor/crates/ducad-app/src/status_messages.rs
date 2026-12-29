//! Pesan status di kanvas: hasil simpan/impor/ekspor dan galat operasi.
//!
//! Sejak toast Tahap 3 dilepas (commit "perbaiki tampilan"), `file_status`,
//! `constraint_status` dan sebagian besar `model_status` di-set di puluhan
//! tempat tetapi tidak pernah tampil: impor STEP yang gagal, PNG yang
//! tersimpan, dan pemulihan autosave diam saja. Modul ini memantau perubahan
//! ketiga field itu **tanpa mengosongkannya** (tes dan kode lain masih
//! membacanya) dan menampilkannya sebagai tumpukan kecil di bawah pil status,
//! sekaligus indikator impor yang sedang berjalan beserta tombol batal.

use ducad_ui::{CanvasHud, StatusLevel, StatusMessage};
use eframe::egui;

use crate::app::DuCADApp;

/// Paling banyak pesan yang tampil bersamaan.
const MAX_VISIBLE: usize = 3;

#[derive(Debug, Clone)]
struct Entry {
    msg: StatusMessage,
    expires_at: f64,
}

/// Antrean pesan aktif plus nilai terakhir tiap field status yang sudah
/// dilihat, untuk mendeteksi pesan baru.
#[derive(Debug, Default)]
pub struct StatusQueue {
    next_id: u64,
    entries: Vec<Entry>,
    seen: [Option<String>; 3],
}

impl StatusQueue {
    pub fn push(&mut self, text: &str, now: f64) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        let level = classify(text);
        let ttl = match level {
            StatusLevel::Info => 5.0,
            StatusLevel::Warning => 8.0,
            StatusLevel::Error => 12.0,
        };
        if let Some(e) = self.entries.iter_mut().find(|e| e.msg.text == text) {
            e.expires_at = now + ttl;
            return;
        }
        self.next_id += 1;
        self.entries.push(Entry {
            msg: StatusMessage { id: self.next_id, level, text: text.to_string() },
            expires_at: now + ttl,
        });
        let excess = self.entries.len().saturating_sub(MAX_VISIBLE);
        self.entries.drain(..excess);
    }

    /// Catat nilai field status saat ini; nilai yang berubah dan tidak
    /// kosong menjadi pesan baru.
    pub fn observe(&mut self, current: [Option<&String>; 3], now: f64) {
        self.entries.retain(|e| e.expires_at > now);
        for (i, cur) in current.into_iter().enumerate() {
            if self.seen[i].as_ref() != cur {
                self.seen[i] = cur.cloned();
                if let Some(text) = cur {
                    self.push(text, now);
                }
            }
        }
    }

    pub fn dismiss(&mut self, id: u64) {
        self.entries.retain(|e| e.msg.id != id);
    }

    /// Terbaru di atas.
    pub fn visible(&self) -> Vec<StatusMessage> {
        self.entries.iter().rev().map(|e| e.msg.clone()).collect()
    }

    pub fn next_expiry(&self) -> Option<f64> {
        self.entries.iter().map(|e| e.expires_at).reduce(f64::min)
    }
}

/// Heuristik tingkat keparahan (ID + EN). Pesan status di codebase berupa
/// teks bebas, jadi kata kuncilah satu-satunya sinyal.
pub fn classify(msg: &str) -> StatusLevel {
    let lower = msg.to_lowercase();
    const ERROR: &[&str] = &[
        "gagal", "galat", "error", "failed", "tidak valid", "invalid", "tidak bisa", "cannot",
        "could not", "rusak", "corrupt", "ditolak", "rejected",
    ];
    const WARNING: &[&str] = &[
        "peringatan", "warning", "konflik", "conflict", "dibatalkan", "cancelled", "tidak ada",
        "no visible", "pilih ", "select ",
    ];
    if ERROR.iter().any(|k| lower.contains(k)) {
        StatusLevel::Error
    } else if WARNING.iter().any(|k| lower.contains(k)) {
        StatusLevel::Warning
    } else {
        StatusLevel::Info
    }
}

impl DuCADApp {
    /// Indikator impor + pesan status, mulai di `anchor` (di bawah pil status
    /// dan petunjuk langkah berikutnya).
    pub fn show_status_messages(&mut self, ui: &mut egui::Ui, mut anchor: egui::Pos2) {
        let now = ui.ctx().input(|i| i.time);

        if let Some(first) = self.import_worker.active().first() {
            let secs = first.started.elapsed().as_secs();
            let n = self.import_worker.pending();
            let text = if n == 1 {
                ducad_i18n::t!("import-busy", name = first.name.as_str(), secs = secs)
            } else {
                ducad_i18n::t!("import-busy-many", count = n, secs = secs)
            };
            if CanvasHud::show_busy(ui, anchor, &text) {
                for name in self.import_worker.cancel_all() {
                    self.file_status = Some(ducad_i18n::t!("import-cancelled", name = name.as_str()));
                }
            }
            anchor.y += 32.0;
        }

        self.status_queue.observe(
            [
                self.model_status.as_ref(),
                self.file_status.as_ref(),
                self.constraint_status.as_ref(),
            ],
            now,
        );
        let items = self.status_queue.visible();
        if let Some(id) = CanvasHud::show_status_messages(ui, anchor, &items) {
            self.status_queue.dismiss(id);
        }
        if let Some(at) = self.status_queue.next_expiry() {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64((at - now).max(0.05)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_status_values_become_messages_once_and_expire() {
        let mut q = StatusQueue::default();
        let saved = "PNG tersimpan: a.png".to_string();
        q.observe([None, Some(&saved), None], 0.0);
        q.observe([None, Some(&saved), None], 1.0);
        assert_eq!(q.visible().len(), 1, "nilai yang sama tidak diulang");
        assert_eq!(q.visible()[0].level, StatusLevel::Info);

        let failed = "Impor STEP gagal: file rusak".to_string();
        q.observe([Some(&failed), Some(&saved), None], 2.0);
        let v = q.visible();
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].level, StatusLevel::Error, "terbaru di atas");

        q.observe([Some(&failed), Some(&saved), None], 10.0);
        assert_eq!(q.visible().len(), 1, "info kedaluwarsa, galat masih tampil");
        q.dismiss(q.visible()[0].id);
        assert!(q.visible().is_empty());
    }

    #[test]
    fn queue_keeps_only_latest_few() {
        let mut q = StatusQueue::default();
        for i in 0..6 {
            q.push(&format!("pesan {i}"), 0.0);
        }
        let v = q.visible();
        assert_eq!(v.len(), MAX_VISIBLE);
        assert_eq!(v[0].text, "pesan 5");
    }

    #[test]
    fn cancel_message_is_a_warning() {
        let msg = ducad_i18n::t!("import-cancelled", name = "x.step");
        assert_eq!(classify(&msg), StatusLevel::Warning, "{msg}");
    }
}
