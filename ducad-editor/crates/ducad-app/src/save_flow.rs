//! Alur berkas yang melindungi pekerjaan pengguna:
//!
//! - nama berkas yang tidak pernah menimpa berkas lain ([`unique_path`]);
//! - dialog nama untuk "Simpan Sebagai" di tablet, yang tidak punya dialog
//!   simpan sinkron;
//! - konfirmasi sebelum dokumen dengan perubahan belum tersimpan diganti.

use std::path::{Path, PathBuf};

use eframe::egui;

use crate::app::DuCADApp;
use crate::mobile::OpenPurpose;

/// Aksi yang membuang dokumen aktif, ditunda sampai pengguna memutuskan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplaceAction {
    New,
    /// Tampilkan picker berkas.
    OpenPicker,
    /// Buka berkas ini (dari Files.app / "Buka di DUCAD").
    OpenPath(PathBuf),
}

#[derive(Default)]
pub struct SaveFlow {
    /// Isi kolom nama; `Some` = dialog "Simpan Sebagai" tablet terbuka.
    pub name_dialog: Option<String>,
    /// Menunggu jawaban "simpan dulu / buang / batal".
    pub confirm: Option<ReplaceAction>,
    /// Dijalankan setelah penyimpanan berhasil.
    after_save: Option<ReplaceAction>,
    /// Stempel edit saat dokumen terakhir disimpan atau dibuka.
    saved_stamp: u64,
}

impl SaveFlow {
    pub fn dialog_open(&self) -> bool {
        self.name_dialog.is_some() || self.confirm.is_some()
    }
}

/// Nama berkas yang sah di Files.app dan sistem berkas lain: tanpa pemisah
/// folder, karakter kontrol, atau titik di awal. `None` bila tak tersisa apa pun.
pub fn sanitize_stem(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .chars()
        .map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { ' ' } else { c })
        .collect();
    let joined = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let stem: String = joined.trim_start_matches(['.', ' ']).chars().take(100).collect();
    let stem = stem.trim_end_matches(['.', ' ']);
    (!stem.is_empty()).then(|| stem.to_string())
}

/// `<dir>/<stem>.<ext>`, atau `<stem> 2.<ext>`, `<stem> 3.<ext>`, … bila sudah ada.
pub fn unique_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let named = |n: u32| {
        let suffix = if n > 1 { format!(" {n}") } else { String::new() };
        dir.join(format!("{stem}{suffix}.{ext}"))
    };
    (1..=u32::MAX).map(named).find(|p| !p.exists()).unwrap_or_else(|| named(1))
}

/// Folder baru di `dir` untuk ekspor banyak berkas.
pub fn unique_dir(dir: &Path, name: &str) -> PathBuf {
    let named = |n: u32| dir.join(if n > 1 { format!("{name} {n}") } else { name.to_string() });
    (1..=u32::MAX).map(named).find(|p| !p.exists()).unwrap_or_else(|| named(1))
}

/// Jalur ekspor di folder Dokumen tablet. Nama bawaan generik ("model.step")
/// diganti nama dokumen supaya ekspor dua dokumen tidak saling menimpa.
pub fn export_path(docs: &Path, document: Option<&Path>, default_name: &str) -> PathBuf {
    let default = Path::new(default_name);
    let part = |p: &Path| p.file_stem().map(|s| s.to_string_lossy().into_owned());
    let ext = default
        .extension()
        .map(|e| e.to_string_lossy().into_owned())
        .unwrap_or_else(|| "dat".to_string());
    let stem = part(default).unwrap_or_default();
    let stem = match document.and_then(part) {
        Some(doc) if ["model", "sketch", "render", ""].contains(&stem.as_str()) => doc,
        _ => stem,
    };
    unique_path(docs, &sanitize_stem(&stem).unwrap_or_else(|| "DUCAD".into()), &ext)
}

/// Berkas dari luar sandbox disalin ke `docs` supaya "Simpan" menulis ke
/// tempat yang terlihat pengguna; berkas yang sudah di `docs` dipakai langsung.
pub fn adopt_into_documents(path: &Path, docs: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(docs)?;
    let inside = match (path.canonicalize(), docs.canonicalize()) {
        (Ok(p), Ok(d)) => p.starts_with(&d) && !p.starts_with(d.join("Inbox")),
        _ => false,
    };
    if inside {
        return Ok(path.to_path_buf());
    }
    let text = |s: Option<&std::ffi::OsStr>| s.map(|s| s.to_string_lossy().into_owned());
    let stem = text(path.file_stem())
        .and_then(|s| sanitize_stem(&s))
        .unwrap_or_else(|| "DUCAD".into());
    let ext = text(path.extension()).unwrap_or_else(|| "ducad".into());
    let dest = unique_path(docs, &stem, &ext);
    std::fs::copy(path, &dest)?;
    Ok(dest)
}

/// Handler untuk berkas yang dibuka dari luar aplikasi, menurut ekstensinya.
pub fn purpose_for(path: &Path) -> Option<OpenPurpose> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "ducad" => Some(OpenPurpose::Native),
        "step" | "stp" => Some(OpenPurpose::Step),
        "stl" => Some(OpenPurpose::Stl),
        "dxf" => Some(OpenPurpose::Dxf),
        "svg" => Some(OpenPurpose::SvgInsert),
        _ => None,
    }
}

impl DuCADApp {
    /// Ada perubahan sejak dokumen terakhir disimpan, dibuka, atau dibuat.
    pub fn has_unsaved_changes(&self) -> bool {
        self.model.doc.dirty || self.edit_stamp() != self.save_flow.saved_stamp
    }

    /// Dokumen saat ini sama dengan yang ada di disk (atau masih kosong).
    pub(crate) fn mark_document_clean(&mut self) {
        self.model.doc.dirty = false;
        self.save_flow.saved_stamp = self.edit_stamp();
    }

    /// Ganti dokumen aktif; bertanya dulu bila ada perubahan belum tersimpan.
    /// Dokumen latihan tutorial boleh dibuang tanpa bertanya.
    pub fn request_replace(&mut self, action: ReplaceAction) {
        if self.has_unsaved_changes() && !self.onboarding.owns_doc {
            self.save_flow.confirm = Some(action);
        } else {
            self.run_replace(action);
        }
    }

    fn run_replace(&mut self, action: ReplaceAction) {
        match action {
            ReplaceAction::New => self.new_document(),
            ReplaceAction::OpenPicker => self.open_native(),
            ReplaceAction::OpenPath(path) => self.open_native_path(path),
        }
    }

    /// Jalankan aksi yang menunggu penyimpanan selesai.
    pub(crate) fn run_after_save(&mut self) {
        if let Some(action) = self.save_flow.after_save.take() {
            self.run_replace(action);
        }
    }

    /// Dialog nama untuk "Simpan Sebagai" di tablet.
    pub(crate) fn open_save_name_dialog(&mut self) {
        let name = self
            .current_file_path
            .as_deref()
            .and_then(Path::file_stem)
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| ducad_i18n::t!("recovery-untitled"));
        self.save_flow.name_dialog = Some(name);
    }

    /// Simpan ke folder Dokumen dengan nama pilihan pengguna, tanpa menimpa.
    pub(crate) fn confirm_save_name(&mut self, raw: &str) {
        self.save_flow.name_dialog = None;
        let docs = crate::platform::documents_dir();
        if let Err(e) = std::fs::create_dir_all(&docs) {
            let err = e.to_string();
            self.file_status = Some(ducad_i18n::t!("file-save-failed", error = err.as_str()));
            return;
        }
        let raw = raw.trim();
        let raw = raw.strip_suffix(".ducad").unwrap_or(raw);
        let stem = sanitize_stem(raw).unwrap_or_else(|| ducad_i18n::t!("recovery-untitled"));
        self.save_native_to(unique_path(&docs, &stem, "ducad"));
    }

    /// Berkas yang dikirim OS ("Buka di DUCAD").
    pub(crate) fn poll_incoming_files(&mut self) {
        for path in crate::platform::take_incoming_files() {
            match purpose_for(&path) {
                Some(OpenPurpose::Native) => self.request_replace(ReplaceAction::OpenPath(path)),
                Some(purpose) => self.open_picked(purpose, path),
                None => {
                    let name = path.display().to_string();
                    self.file_status =
                        Some(ducad_i18n::t!("file-open-unsupported", name = name.as_str()));
                }
            }
        }
    }

    /// Dialog nama dan konfirmasi; keduanya wajib dijawab (`UiLock::Dialog`).
    pub(crate) fn show_save_flow(&mut self, ctx: &egui::Context) {
        if let Some(mut name) = self.save_flow.name_dialog.take() {
            let (mut save, mut cancel) = (false, false);
            let modal = egui::Modal::new(egui::Id::unique("ducad-save-name-modal")).show(ctx, |ui| {
                ui.set_max_width(ducad_ui::dialog_width(ui, 360.0));
                ui.strong(ducad_i18n::t!("save-name-title"));
                let device = if crate::platform::is_phone() { "iPhone" } else { "iPad" };
                ui.label(egui::RichText::new(ducad_i18n::t!("save-name-help", device = device)).small());
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY),
                );
                save = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.horizontal(|ui| {
                    save |= ui.button(ducad_i18n::t!("save-name-save")).clicked();
                    cancel = ui.button(ducad_i18n::t!("save-cancel")).clicked();
                });
            });
            cancel |= modal.is_top_modal && ctx.input(|i| i.key_pressed(egui::Key::Escape));
            if save {
                self.confirm_save_name(&name);
            } else if cancel {
                self.save_flow.after_save = None;
            } else {
                self.save_flow.name_dialog = Some(name);
            }
        }

        if let Some(action) = self.save_flow.confirm.take() {
            let (mut save, mut discard, mut cancel) = (false, false, false);
            let modal = egui::Modal::new(egui::Id::unique("ducad-unsaved-modal")).show(ctx, |ui| {
                ui.set_max_width(ducad_ui::dialog_width(ui, 360.0));
                ui.strong(ducad_i18n::t!("unsaved-title"));
                ui.label(ducad_i18n::t!("unsaved-help"));
                ui.horizontal_wrapped(|ui| {
                    save = ui.button(ducad_i18n::t!("unsaved-save")).clicked();
                    discard = ui.button(ducad_i18n::t!("unsaved-discard")).clicked();
                    cancel = ui.button(ducad_i18n::t!("save-cancel")).clicked();
                });
            });
            cancel |= modal.is_top_modal && ctx.input(|i| i.key_pressed(egui::Key::Escape));
            if save {
                self.save_flow.after_save = Some(action);
                self.save_native();
                // Dialog berkas desktop dibatalkan atau gagal menulis: jangan
                // jalankan aksi lama setelah penyimpanan berikutnya.
                if self.save_flow.name_dialog.is_none() {
                    self.save_flow.after_save = None;
                }
            } else if discard {
                self.run_replace(action);
            } else if !cancel {
                self.save_flow.confirm = Some(action);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ducad-save-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn name(p: &Path) -> String {
        p.file_name().unwrap().to_string_lossy().into_owned()
    }

    #[test]
    fn stems_are_safe_file_names() {
        assert_eq!(sanitize_stem("braket/kiri: v2").as_deref(), Some("braket kiri v2"));
        assert_eq!(sanitize_stem("../../etc").as_deref(), Some("etc"));
        assert_eq!(sanitize_stem("  Poros Ø20 é ").as_deref(), Some("Poros Ø20 é"));
        assert_eq!(sanitize_stem(" ./ "), None);
        assert_eq!(sanitize_stem(&"x".repeat(300)).unwrap().len(), 100);
    }

    #[test]
    fn exports_never_overwrite_and_use_the_document_name() {
        let d = tmp("export");
        let doc = Path::new("/x/plat.ducad");
        let first = export_path(&d, Some(doc), "model.step");
        assert_eq!(name(&first), "plat.step");
        std::fs::write(&first, b"1").unwrap();
        assert_eq!(name(&export_path(&d, Some(doc), "model.step")), "plat 2.step");
        assert_eq!(name(&export_path(&d, None, "model.stl")), "model.stl");
        assert_eq!(name(&export_path(&d, Some(doc), "verify-report.json")), "verify-report.json");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn outside_files_are_copied_but_own_documents_are_not() {
        let d = tmp("adopt");
        let (docs, other) = (d.join("docs"), d.join("other"));
        std::fs::create_dir_all(docs.join("Inbox")).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        for p in [docs.join("a.ducad"), other.join("a.ducad"), docs.join("Inbox/b.ducad")] {
            std::fs::write(p, b"x").unwrap();
        }
        assert_eq!(adopt_into_documents(&docs.join("a.ducad"), &docs).unwrap(), docs.join("a.ducad"));
        assert_eq!(
            adopt_into_documents(&other.join("a.ducad"), &docs).unwrap(),
            docs.join("a 2.ducad")
        );
        assert_eq!(
            adopt_into_documents(&docs.join("Inbox/b.ducad"), &docs).unwrap(),
            docs.join("b.ducad")
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn unsaved_changes_are_confirmed_before_the_document_is_replaced() {
        let mut app = DuCADApp::new_for_test();
        assert!(!app.has_unsaved_changes());
        app.request_replace(ReplaceAction::New);
        assert_eq!(app.save_flow.confirm, None, "dokumen kosong langsung diganti");

        app.sync_kernel_ops = true;
        app.create_primitive(ducad_ui::PrimitiveKind::Box, [10.0; 3], [0.0; 3], true);
        assert!(app.has_unsaved_changes());
        app.request_replace(ReplaceAction::New);
        assert_eq!(app.save_flow.confirm, Some(ReplaceAction::New));
        assert_eq!(app.model.doc.bodies.len(), 1, "dokumen belum dibuang");
        assert_eq!(app.ui_lock(), crate::ui_lock::UiLock::Dialog);

        // Simpan, lalu aksi yang tertunda berjalan.
        let d = tmp("confirm");
        let path = d.join("kubus.ducad");
        app.save_flow.after_save = app.save_flow.confirm.take();
        app.save_native_to(path.clone());
        assert!(path.is_file());
        assert!(app.model.doc.bodies.is_empty(), "dokumen baru dibuka setelah simpan");
        assert!(!app.has_unsaved_changes());

        app.open_native_path(path);
        assert_eq!(app.model.doc.bodies.len(), 1);
        assert!(!app.has_unsaved_changes(), "dokumen yang baru dibuka tidak kotor");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn incoming_files_are_routed_by_extension() {
        assert_eq!(purpose_for(Path::new("a.DUCAD")), Some(OpenPurpose::Native));
        assert_eq!(purpose_for(Path::new("a.stp")), Some(OpenPurpose::Step));
        assert_eq!(purpose_for(Path::new("a.txt")), None);
    }
}
