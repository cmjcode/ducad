use std::path::PathBuf;

use crate::app::DuCADApp;
use crate::model::{BodyGeometry, ModelDoc};
use crate::types::ToolKind;

impl DuCADApp {
    /// Hanya desktop; kode bersama memakai `request_open`, yang di tablet
    /// menampilkan picker asinkron.
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    pub fn pick_open_path(&mut self, filter_name: &str, extensions: &[&str]) -> Option<PathBuf> {
        let mut dialog = rfd::FileDialog::new().add_filter(filter_name, extensions);
        if let Some(p) = &self.current_file_path {
            if let Some(dir) = p.parent() {
                dialog = dialog.set_directory(dir);
            }
        }
        dialog.pick_file()
    }

    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    pub fn pick_save_path(
        &mut self,
        filter_name: &str,
        extensions: &[&str],
        default_name: &str,
    ) -> Option<PathBuf> {
        let mut dialog = rfd::FileDialog::new()
            .set_file_name(default_name)
            .add_filter(filter_name, extensions);
        if let Some(p) = &self.current_file_path {
            if let Some(dir) = p.parent() {
                dialog = dialog.set_directory(dir);
            }
        }
        dialog.save_file()
    }

    /// Tablet: simpan ke folder Dokumen aplikasi (Files.app "Di iPad Ini ▸
    /// DUCAD" / Android `Android/data/<paket>/files`). Hasil ekspor (bukan
    /// `.ducad`) ditawarkan ke share sheet begitu tertulis (`poll_share`).
    #[cfg(any(target_os = "ios", target_os = "android"))]
    pub fn pick_save_path(
        &mut self,
        _filter_name: &str,
        extensions: &[&str],
        default_name: &str,
    ) -> Option<PathBuf> {
        let docs = crate::platform::documents_dir();
        let _ = std::fs::create_dir_all(&docs);
        let path = crate::save_flow::export_path(&docs, self.current_file_path.as_deref(), default_name);
        if !extensions.iter().any(|e| e.eq_ignore_ascii_case("ducad")) {
            self.mobile.pending_share = Some((path.clone(), std::time::Instant::now()));
        }
        Some(path)
    }

    /// Tulis dokumen ke `path` tanpa mengubah berkas aktif, status, atau
    /// penanda tutorial (dipakai juga untuk menyisihkan dokumen kerja saat
    /// tutorial dimulai).
    pub(crate) fn write_native_file(&mut self, path: &std::path::Path) -> anyhow::Result<()> {
        let json = self.native_json()?;
        ducad_io::native::write_atomic_with_backup(path, json.as_bytes())
    }

    /// Isi berkas `.ducad` dokumen ini, persis yang ditulis "Simpan" (juga
    /// dipakai panel Verify untuk memverifikasi model terbuka).
    pub(crate) fn native_json(&mut self) -> anyhow::Result<String> {
        // `design` yang ditulis harus mencerminkan oplog live (perubahan di
        // luar command seperti `note_rigid_move` menandai `oplog_fp_dirty`).
        self.sync_agent_meta();
        // Lembar gambar ikut tersimpan sebagai `design.drawings` (P21.6).
        self.capture_drawing_spec();
        if let Some(spec) = self.drawing_spec.clone() {
            self.agent_meta.design.upsert_drawing(spec);
            self.sync_design_after_agent();
        }
        let body_exports = self.native_export_bodies();
        let ordered = self.plane_ordered_sketches();
        // Datum (bidang + sketsanya, sumbu, titik) ikut tersimpan (Paritas 1.5).
        let datums = self.native_datums();
        ducad_io::native::serialize_full_to_json(
            &ordered,
            &body_exports,
            self.design.as_ref(),
            Some(&self.ink),
            Some(&datums),
        )
    }

    pub fn save_native_to(&mut self, path: PathBuf) {
        match self.write_native_file(&path) {
            Ok(_) => {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("model.ducad");
                self.file_status = Some(ducad_i18n::t!("file-saved-to", name = name));
                self.history_db
                    .adopt_document(crate::history_db::file_key(&path));
                self.activity_cache = self.history_db.load_activities();
                self.current_file_path = Some(path);
                self.onboarding.note_saved();
                crate::mobile::clear_autosave();
                self.mark_document_clean();
                self.run_after_save();
            }
            Err(e) => {
                let err_str = e.to_string();
                self.file_status = Some(ducad_i18n::t!("file-save-failed", error = err_str.as_str()));
            }
        }
    }

    pub fn save_native(&mut self) {
        if let Some(p) = self.current_file_path.clone() {
            self.save_native_to(p);
        } else {
            self.save_native_as();
        }
    }

    pub fn save_native_as(&mut self) {
        if crate::platform::is_mobile() {
            self.open_save_name_dialog();
            return;
        }
        let filter_name = ducad_i18n::t!("file-doc-ducad");
        if let Some(path) = self.pick_save_path(&filter_name, &["ducad"], "model.ducad") {
            self.save_native_to(path);
        }
    }

    pub fn open_native(&mut self) {
        let filter_name = ducad_i18n::t!("file-doc-ducad");
        let Some(path) = self.request_open(crate::mobile::OpenPurpose::Native, &filter_name, &["ducad"])
        else {
            return;
        };
        self.open_native_path(path);
    }

    /// Buka berkas `.ducad` pada `path` — seluruh tumpukan undo diganti baru,
    /// sehingga urutan undo global (turunan stempel tiap tumpukan) ikut bersih.
    pub fn open_native_path(&mut self, path: PathBuf) {
        // Geometri disiapkan SEBELUM state lama dibuang: body turunan oplog
        // (format v4) tanpa cache yang cocok dibangun ulang lewat replay.
        let prepared = ducad_io::native::load(&path).and_then(|mut loaded| {
            for w in &loaded.warnings {
                log::warn!("{}: {w}", path.display());
            }
            let mut replayed = if loaded.needs_replay() {
                replay_derived_bodies(&path)?
            } else {
                std::collections::HashMap::new()
            };
            let mut geos = Vec::with_capacity(loaded.bodies.len());
            for nb in &mut loaded.bodies {
                let geo = match nb.shape.take() {
                    Some(shape) => BodyGeometry::from_shape(shape),
                    None => replayed.remove(&nb.name).ok_or_else(|| {
                        anyhow::anyhow!("body '{}' tidak dihasilkan ulang oleh oplog", nb.name)
                    })?,
                };
                geos.push(geo);
            }
            Ok((loaded, geos))
        });
        match prepared {
            Ok((mut loaded, geos)) => {
                self.load_standard_plane_sketches(
                    loaded.sketch,
                    loaded.front_sketch,
                    loaded.right_sketch,
                );
                self.datum_planes.clear();
                self.datum_plane_counter = 0;
                let assembly_json = loaded.datums.assembly.take();
                self.load_native_datums(std::mem::take(&mut loaded.datums));
                self.selected.clear();
                self.hovered = None;
                self.pending_points.clear();
                self.pending_point_refs.clear();
                self.offset_source = None;
                self.line_chain_start = None;
                self.line_chain_segments = 0;
                self.round_history.clear();
                self.round_history_archive.clear();
                self.editing_round = None;
                self.editing_round_op = None;
                self.active_vertex = None;
                self.active_edge = None;
                self.active_face = None;

                self.design = loaded.design;
                // Lembar gambar tersimpan (P21.6): dibangun ulang saat dibuka.
                self.drawing_spec = self
                    .design
                    .as_ref()
                    .and_then(|d| d.get("drawings"))
                    .and_then(|d| serde_json::from_value::<Vec<ducad_io::drawing::DrawingSpec>>(d.clone()).ok())
                    .and_then(|list| list.into_iter().next());
                self.drawing_sheet_doc = None;
                // Brief, checks, status rilis ikut ke state agent/panel review.
                self.adopt_loaded_design();
                let mut new_model = ModelDoc::default();
                for (nb, geo) in loaded.bodies.into_iter().zip(geos) {
                    let id = new_model.doc.add_body_with_material(&nb.name, nb.material);
                    new_model.geometry.insert(id, geo);
                    if let Some(meta) = new_model.doc.bodies.get_mut(id) {
                        meta.visible = nb.visible;
                        meta.uuid = nb.uuid;
                        meta.mechanical = nb.mechanical;
                    }
                    if let Some((base, native_feats, native_post)) = nb.round_history {
                        let features = native_feats.into_iter().map(crate::types::RoundFeature::from).collect();
                        let post_ops = native_post.into_iter().map(crate::types::RoundPostStep::from).collect();
                        // Riwayat menghasilkan geometri yang tersimpan bersamanya.
                        let result_fingerprint = new_model
                            .geometry
                            .get(id)
                            .map_or(0, |g| g.mesh_fingerprint);
                        self.round_history.insert(
                            id,
                            crate::types::RoundHistory { base, features, post_ops, result_fingerprint },
                        );
                    }
                }
                self.model = new_model;
                self.model_undo = ducad_core::UndoStack::default();
                // Paritas Fase 4: perakitan tersimpan (body lewat UUID).
                self.assembly_from_json(assembly_json);
                // Riwayat parametrik (oplog) ikut hidup lagi, termasuk ikatan
                // sketsa GUI ↔ op `sketch` (ADR 0010, Step 1c).
                self.restore_oplog_from_design();
                self.ink = loaded.ink.unwrap_or_default();
                self.ink_undo = ducad_core::UndoStack::default();
                self.selected_bodies.clear();

                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("document")
                    .to_string();
                // Pengguna perlu tahu bahwa "Simpan" menulis ke salinan di
                // DUCAD, bukan ke berkas asalnya.
                self.file_status = Some(if crate::platform::take_file_copied() {
                    ducad_i18n::t!("file-opened-copy", name = name.as_str())
                } else {
                    ducad_i18n::t!("file-opened", name = name.as_str())
                });
                // Riwayat (dan cabang) berkas ini dari sesi sebelumnya ikut
                // kembali; entri "dibuka" ditambahkan di atasnya.
                self.history_db
                    .set_document(crate::history_db::file_key(&path));
                self.current_file_path = Some(path);
                self.activity_cache = self.history_db.load_activities();
                let act_title = ducad_i18n::t!("file-act-open");
                let act_desc = ducad_i18n::t!("file-act-open-desc", name = name.as_str());
                self.record_activity(
                    ducad_ui::ActivityKindUi::Solid3D,
                    &act_title,
                    &act_desc,
                );
                self.set_tool(ToolKind::Select);
                self.mark_document_clean();
            }
            Err(e) => {
                let err_str = e.to_string();
                self.file_status = Some(ducad_i18n::t!("file-open-failed", error = err_str.as_str()));
            }
        }
    }

    /// Catatan hasil ekspor (Step 4): jumlah body, satuan, batasan format,
    /// dan body tersembunyi yang tidak ikut.
    pub(crate) fn export_note(&self, exported: usize, unit: &str, extra: Option<String>) -> String {
        let hidden = self.model.doc.bodies.values().filter(|b| !b.visible).count();
        let count = exported.to_string();
        let mut note = ducad_i18n::t!("file-export-note", count = count.as_str(), unit = unit);
        if let Some(e) = extra {
            note.push_str("; ");
            note.push_str(&e);
        }
        if hidden > 0 {
            let h = hidden.to_string();
            note.push_str("; ");
            note.push_str(&ducad_i18n::t!("file-export-note-hidden", count = h.as_str()));
        }
        format!("({note})")
    }

    pub fn export_step(&mut self) {
        let filter_name = ducad_i18n::t!("file-step-export-filter");
        let Some(path) = self.pick_save_path(&filter_name, &["step", "stp"], "model.step") else {
            return;
        };
        // Hanya body terlihat, sama dengan STL/OBJ/GLB dan ekspor CLI/MCP
        // (Step 4: tidak ada body tersembunyi yang ikut diam-diam).
        let shapes = self.visible_body_shapes();
        if shapes.is_empty() {
            self.file_status = Some(ducad_i18n::t!("file-no-bodies-step"));
            return;
        }
        let note = self.export_note(shapes.len(), "mm", None);
        match ducad_io::step_io::export(&shapes, &path) {
            Ok(_) => {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("model.step");
                self.file_status = Some(format!(
                    "{} {note}",
                    ducad_i18n::t!("file-exported-step", name = name)
                ));
                self.onboarding.note_exported("step");
            }
            Err(e) => {
                let err_str = e.to_string();
                self.file_status = Some(ducad_i18n::t!("file-export-step-failed", error = err_str.as_str()));
            }
        }
    }

    pub fn import_step(&mut self) {
        let filter_name = ducad_i18n::t!("file-step-filter");
        let Some(path) =
            self.request_open(crate::mobile::OpenPurpose::Step, &filter_name, &["step", "stp"])
        else {
            return;
        };
        self.import_step_path(path);
    }

    pub fn import_step_path(&mut self, path: PathBuf) {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file")
            .to_string();
        self.import_worker.submit(crate::import_worker::ImportJob {
            name: name.clone(),
            path: path.clone(),
        });
        self.file_status = Some(ducad_i18n::t!("file-importing-step", name = name.as_str()));
    }

    pub fn import_stl(&mut self) {
        let filter_name = ducad_i18n::t!("file-stl-filter");
        let Some(path) = self.request_open(crate::mobile::OpenPurpose::Stl, &filter_name, &["stl"])
        else {
            return;
        };
        self.import_stl_path(path);
    }

    pub fn import_stl_path(&mut self, path: PathBuf) {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file")
            .to_string();
        self.import_worker.submit(crate::import_worker::ImportJob {
            name: name.clone(),
            path: path.clone(),
        });
        self.file_status = Some(ducad_i18n::t!("file-importing-stl", name = name.as_str()));
    }

    pub fn poll_import_worker(&mut self) {
        for res in self.import_worker.poll() {
            let is_stl = res.name.to_lowercase().ends_with(".stl");
            match res.outcome {
                Ok((shape, mesh)) => {
                    let geo = if is_stl {
                        BodyGeometry::from_mesh_direct(shape, mesh)
                    } else {
                        BodyGeometry::from_shape_with_mesh(shape, mesh)
                    };
                    let act_import = if is_stl {
                        ducad_i18n::t!("file-act-import-stl", name = res.name.as_str())
                    } else {
                        ducad_i18n::t!("file-act-import-step", name = res.name.as_str())
                    };
                    let cmd = crate::model::AddSolidCommand::new(res.name.clone(), geo);
                    self.execute_model_command(
                        Box::new(cmd),
                        &act_import,
                    );
                    self.file_status = if is_stl {
                        Some(ducad_i18n::t!("file-imported-stl", name = res.name.as_str()))
                    } else {
                        Some(ducad_i18n::t!("file-imported-step", name = res.name.as_str()))
                    };
                }
                Err(e) => {
                    let err_str = e.to_string();
                    self.file_status = if is_stl {
                        Some(ducad_i18n::t!("file-import-stl-failed", error = err_str.as_str()))
                    } else {
                        Some(ducad_i18n::t!("file-import-step-failed", error = err_str.as_str()))
                    };
                }
            }
        }
    }

    pub fn export_stl(&mut self) {
        let filter_name = ducad_i18n::t!("file-stl-export-filter");
        let Some(path) = self.pick_save_path(&filter_name, &["stl"], "model.stl") else {
            return;
        };
        let meshes = self.visible_body_meshes();
        if meshes.is_empty() {
            self.file_status = Some(ducad_i18n::t!("file-no-meshes-stl"));
            return;
        }
        let mesh_refs: Vec<&ducad_kernel::KernelMesh> =
            meshes.iter().map(|(_, m)| *m).collect();
        let merged = ducad_kernel::KernelMesh::merge(&mesh_refs);
        let note = self.export_note(
            meshes.len(),
            "mm",
            Some(ducad_i18n::t!("file-export-note-stl")),
        );
        match ducad_io::mesh_export::write_stl_binary(&merged, &path) {
            Ok(_) => {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("model.stl");
                self.file_status = Some(format!(
                    "{} {note}",
                    ducad_i18n::t!("file-exported-stl", name = name)
                ));
            }
            Err(e) => {
                let err_str = e.to_string();
                self.file_status = Some(ducad_i18n::t!("file-export-stl-failed", error = err_str.as_str()));
            }
        }
    }

    pub fn export_obj(&mut self) {
        let filter_name = ducad_i18n::t!("file-obj-filter");
        let Some(path) = self.pick_save_path(&filter_name, &["obj"], "model.obj") else {
            return;
        };
        let meshes = self.visible_body_meshes();
        if meshes.is_empty() {
            self.file_status = Some(ducad_i18n::t!("file-no-meshes-obj"));
            return;
        }
        let note = self.export_note(
            meshes.len(),
            "mm",
            Some(ducad_i18n::t!("file-export-note-obj")),
        );
        match ducad_io::mesh_export::write_obj(&meshes, &path) {
            Ok(_) => {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("model.obj");
                self.file_status = Some(format!(
                    "{} {note}",
                    ducad_i18n::t!("file-exported-obj", name = name)
                ));
            }
            Err(e) => {
                let err_str = e.to_string();
                self.file_status = Some(ducad_i18n::t!("file-export-obj-failed", error = err_str.as_str()));
            }
        }
    }

    pub fn export_glb(&mut self) {
        let filter_name = ducad_i18n::t!("file-glb-filter");
        let Some(path) = self.pick_save_path(&filter_name, &["glb"], "model.glb") else {
            return;
        };
        let bodies = self.visible_bodies_with_material();
        if bodies.is_empty() {
            self.file_status = Some(ducad_i18n::t!("file-no-meshes-glb"));
            return;
        }
        let note = self.export_note(
            bodies.len(),
            "m",
            Some(ducad_i18n::t!("file-export-note-glb")),
        );
        match ducad_io::write_glb(&bodies, &path) {
            Ok(_) => {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("model.glb");
                self.file_status = Some(format!(
                    "{} {note}",
                    ducad_i18n::t!("file-exported-glb", name = name)
                ));
            }
            Err(e) => {
                let err_str = e.to_string();
                self.file_status = Some(ducad_i18n::t!("file-export-glb-failed", error = err_str.as_str()));
            }
        }
    }

    pub fn export_dxf(&mut self) {
        if self.sketch().entities.is_empty() {
            self.file_status =
                Some(ducad_i18n::t!("file-sketch-empty-dxf"));
            return;
        }
        let filter_name = ducad_i18n::t!("file-dxf-export-filter");
        let Some(path) = self.pick_save_path(&filter_name, &["dxf"], "sketch.dxf") else {
            return;
        };
        match ducad_io::dxf::export(self.sketch(), &path) {
            Ok(skipped) => {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("sketch.dxf");
                let mut status = ducad_i18n::t!("file-exported-dxf", name = name);
                // DXF R12: elips, spline, dan path tidak ikut — sebutkan,
                // jangan hilang diam-diam (Step 4).
                if skipped > 0 {
                    let n = skipped.to_string();
                    status.push(' ');
                    status.push_str(&ducad_i18n::t!("file-export-dxf-skipped", count = n.as_str()));
                }
                self.file_status = Some(status);
            }
            Err(e) => {
                let err_str = e.to_string();
                self.file_status = Some(ducad_i18n::t!("file-export-dxf-failed", error = err_str.as_str()));
            }
        }
    }

    pub fn export_sketch_svg(&mut self) {
        if self.sketch().entities.is_empty() {
            self.file_status = Some(ducad_i18n::t!("file-sketch-empty-svg"));
            return;
        }
        let filter_name = ducad_i18n::t!("file-svg-filter");
        let Some(path) = self.pick_save_path(&filter_name, &["svg"], "sketch.svg") else {
            return;
        };
        match ducad_io::export_sketch_svg(self.sketch(), &path) {
            Ok(_) => {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("sketch.svg");
                self.file_status = Some(ducad_i18n::t!("file-exported-svg", name = name));
            }
            Err(e) => {
                let err_str = e.to_string();
                self.file_status = Some(ducad_i18n::t!("file-export-svg-failed", error = err_str.as_str()));
            }
        }
    }

    pub fn import_dxf(&mut self) {
        let filter_name = ducad_i18n::t!("file-dxf-filter");
        let Some(path) = self.request_open(crate::mobile::OpenPurpose::Dxf, &filter_name, &["dxf"])
        else {
            return;
        };
        self.import_dxf_path(path);
    }

    pub fn import_dxf_path(&mut self, path: PathBuf) {
        match ducad_io::dxf::import(&path) {
            Ok(res) => {
                let count = res.entities.len();
                if count == 0 {
                    self.file_status = Some(ducad_i18n::t!("file-dxf-no-entities"));
                    return;
                }
                self.execute_sketch_command(Box::new(ducad_sketch::InsertEntities::new(
                    "Import DXF",
                    res.entities,
                )));
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("file.dxf");
                let mut status = ducad_i18n::t!("file-imported-dxf", name = name, count = count);
                if let Some(unit) = res.source_unit.filter(|u| *u != "mm") {
                    status.push(' ');
                    status.push_str(&ducad_i18n::t!("file-import-dxf-units", unit = unit));
                }
                self.file_status = Some(status);
            }
            Err(e) => {
                let err_str = e.to_string();
                self.file_status = Some(ducad_i18n::t!("file-import-dxf-failed", error = err_str.as_str()));
            }
        }
    }

    /// Muat font kustom (.ttf/.otf) untuk tool teks.
    pub fn load_custom_font_path(&mut self, path: PathBuf) {
        match std::fs::read(&path) {
            Ok(bytes) => {
                let file_name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("Custom Font")
                    .to_string();
                self.custom_font_bytes = Some(bytes);
                self.text_popup_state.custom_font_name = Some(file_name);
                self.model_status = Some("Font kustom berhasil dimuat".to_string());
            }
            Err(e) => self.model_status = Some(format!("Font kustom gagal dibaca: {e}")),
        }
    }

    /// Tambahkan part eksternal (`.ducad`) ke perakitan dari jalur yang sudah dipilih.
    pub fn add_external_part_path(&mut self, path: PathBuf) {
        match self.add_external_part(&path) {
            Ok(ids) => {
                self.selected_assembly_instance = ids.first().copied();
                self.assembly_drawer.stale_external = self
                    .poll_external_sources()
                    .into_iter()
                    .map(|(id, _)| id)
                    .collect();
            }
            Err(e) => self.model_status = Some(e),
        }
    }

    /// Membuat dokumen DrawingSheet baru dari seluruh body solid, mesh, dan entitas sketsa dasar.
    /// Ubah entitas sketsa yang aktif menjadi ruas garis 3D di koordinat dunia.
    ///
    /// Lingkaran, busur, dan elips dicacah menjadi poligon karena konsumennya
    /// — HLR gambar kerja dan Vector Snapshot — sama-sama bekerja pada ruas
    /// garis lurus. Dipakai bersama oleh keduanya supaya sketsa yang sama
    /// muncul identik di gambar teknik dan di tangkapan viewport.
    pub fn sketch_world_segments(&self) -> Vec<(glam::Vec3, glam::Vec3)> {
        let mut sketch_segments: Vec<(glam::Vec3, glam::Vec3)> = Vec::new();
        let plane = &self.active_plane;
        for (_, entity) in &self.sketch().entities {
            match entity {
                // Titik sketch tidak punya ruas untuk digambar.
                ducad_sketch::Entity::Point { .. } => {}
                ducad_sketch::Entity::Line { start, end, .. } => {
                    let p1 = plane.to_world(*start, 0.0);
                    let p2 = plane.to_world(*end, 0.0);
                    sketch_segments.push((p1, p2));
                }
                ducad_sketch::Entity::Circle { center, radius, .. } => {
                    let steps = 36;
                    let mut prev = plane.to_world(
                        *center + glam::DVec2::new(*radius, 0.0),
                        0.0,
                    );
                    for i in 1..=steps {
                        let theta = (i as f64) * std::f64::consts::TAU / (steps as f64);
                        let pt = plane.to_world(
                            *center + glam::DVec2::new(radius * theta.cos(), radius * theta.sin()),
                            0.0,
                        );
                        sketch_segments.push((prev, pt));
                        prev = pt;
                    }
                }
                ducad_sketch::Entity::Arc {
                    center,
                    radius,
                    start_angle,
                    end_angle,
                    ..
                } => {
                    let steps = 24;
                    let span = if *end_angle >= *start_angle {
                        *end_angle - *start_angle
                    } else {
                        *end_angle + std::f64::consts::TAU - *start_angle
                    };
                    let mut prev = plane.to_world(
                        *center + glam::DVec2::new(radius * start_angle.cos(), radius * start_angle.sin()),
                        0.0,
                    );
                    for i in 1..=steps {
                        let t = i as f64 / steps as f64;
                        let a = *start_angle + span * t;
                        let pt = plane.to_world(
                            *center + glam::DVec2::new(radius * a.cos(), radius * a.sin()),
                            0.0,
                        );
                        sketch_segments.push((prev, pt));
                        prev = pt;
                    }
                }
                ducad_sketch::Entity::Spline { points, .. } => {
                    if points.len() >= 2 {
                        for w in points.windows(2) {
                            let p1 = plane.to_world(w[0], 0.0);
                            let p2 = plane.to_world(w[1], 0.0);
                            sketch_segments.push((p1, p2));
                        }
                    }
                }
                ducad_sketch::Entity::Ellipse {
                    center,
                    radius_x,
                    radius_y,
                    ..
                } => {
                    let steps = 36;
                    let mut prev = plane.to_world(
                        *center + glam::DVec2::new(*radius_x, 0.0),
                        0.0,
                    );
                    for i in 1..=steps {
                        let theta = (i as f64) * std::f64::consts::TAU / (steps as f64);
                        let pt = plane.to_world(
                            *center
                                + glam::DVec2::new(
                                    radius_x * theta.cos(),
                                    radius_y * theta.sin(),
                                ),
                            0.0,
                        );
                        sketch_segments.push((prev, pt));
                        prev = pt;
                    }
                }
                ducad_sketch::Entity::Path { subpaths, .. } => {
                    for sub in subpaths {
                        let pts = sub.flatten(0.05);
                        for w in pts.windows(2) {
                            let p1 = plane.to_world(w[0], 0.0);
                            let p2 = plane.to_world(w[1], 0.0);
                            sketch_segments.push((p1, p2));
                        }
                    }
                }
            }
        }

        sketch_segments
    }

    /// Lembar gambar saat ini plus anotasi GD&T dari panel Fitur Industri.
    pub fn build_annotated_drawing_sheet(&self) -> ducad_io::drawing::DrawingSheet {
        let mut sheet = self.build_current_drawing_sheet();
        sheet.annotations = self.industry.annotations.clone();
        // Redline (catatan review) tersimpan di spec lembar, bukan di panel.
        sheet.annotations.extend(self.sheet_redlines());
        sheet
    }

    pub fn build_current_drawing_sheet(&self) -> ducad_io::drawing::DrawingSheet {
        let shapes = self.all_body_shapes();
        let meshes = self.visible_body_meshes();
        let mesh_refs: Vec<&ducad_kernel::KernelMesh> = meshes.iter().map(|(_, m)| *m).collect();

        let sketch_segments = self.sketch_world_segments();

        // Spec tersimpan (P21.6) menjadi sumber; tanpa spec, perilaku lama:
        // A4 lanskap + satu potongan mengikuti panel Section.
        let stored = self.drawing_spec.is_some();
        let spec = self.drawing_spec.clone().unwrap_or_else(|| self.default_drawing_spec());
        let bbox = ducad_kernel::KernelMesh::merge(&mesh_refs)
            .bounding_box()
            .unwrap_or(([0.0; 3], [100.0, 100.0, 100.0]));
        let requests: Vec<ducad_kernel::SectionRequest> = spec
            .sections
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .filter_map(|s| s.to_request(bbox).ok())
            .collect();
        let drawing = ducad_kernel::HlrExtractor::extract_drawing_with(
            &shapes,
            &mesh_refs,
            &sketch_segments,
            &ducad_kernel::DrawingOptions {
                sections: requests,
                default_section: spec.sections.is_none(),
                exact: true,
            },
        );

        let mut sheet = ducad_io::drawing::DrawingSheet::from_spec(drawing, &spec);
        if !stored {
            // Lembar baru: kepala gambar bawaan (bukan kosong dari spec).
            sheet.title_block = ducad_io::drawing::TitleBlockInfo {
                scale: sheet.title_block.scale.clone(),
                ..Default::default()
            };
        }
        self.render_sheet_shaded(&mut sheet);

        // Tambahkan entitas sketsa profil (lingkaran, busur, ellips) secara permanen ke fitur geometris Tampak Atas
        for (_, entity) in &self.sketch().entities {
            match entity {
                ducad_sketch::Entity::Circle { center, radius, .. } => {
                    let feat = ducad_kernel::HlrGeometricFeature::Circle {
                        center: [center.x as f32, center.y as f32],
                        radius: *radius as f32,
                        edge: None,
                    };
                    if !sheet.drawing.top.features.iter().any(|f| match f {
                        ducad_kernel::HlrGeometricFeature::Circle { center: c, radius: r, .. } => {
                            (c[0] - center.x as f32).hypot(c[1] - center.y as f32) < 1.0 && (r - *radius as f32).abs() < 0.5
                        }
                        _ => false,
                    }) {
                        sheet.drawing.top.features.push(feat);
                    }
                }
                ducad_sketch::Entity::Arc {
                    center,
                    radius,
                    start_angle,
                    end_angle,
                    ..
                } => {
                    let feat = ducad_kernel::HlrGeometricFeature::Arc {
                        center: [center.x as f32, center.y as f32],
                        radius: *radius as f32,
                        start_angle: *start_angle as f32,
                        end_angle: *end_angle as f32,
                        edge: None,
                    };
                    sheet.drawing.top.features.push(feat);
                }
                ducad_sketch::Entity::Ellipse {
                    center,
                    radius_x,
                    radius_y,
                    ..
                } => {
                    let feat = ducad_kernel::HlrGeometricFeature::Ellipse {
                        center: [center.x as f32, center.y as f32],
                        radius_x: *radius_x as f32,
                        radius_y: *radius_y as f32,
                        rotation: 0.0,
                    };
                    sheet.drawing.top.features.push(feat);
                }
                _ => {}
            }
        }

        // Regenerasi dimensi lengkap agar semua fitur sketsa terhitung dan mengikuti skala
        sheet.generate_auto_dimensions();

        // Ekstraksi Tabel BOM (Bill of Materials) & Part Callout Balloons
        let mut bom_items: Vec<ducad_io::drawing::BomItem> = Vec::new();
        let mut part_centers_3d: Vec<(usize, glam::Vec3)> = Vec::new();

        if !self.assembly_tree.instances.is_empty() {
            // Skenario A: Dari Assembly Tree (Part Instances)
            let mut groups: std::collections::HashMap<String, (u32, String, glam::Vec3)> = std::collections::HashMap::new();
            for inst in self.assembly_tree.instances.values() {
                if !inst.visible {
                    continue;
                }
                let mat_name = "Aluminium 6061-T6".to_string();
                let pos = glam::Vec3::new(inst.translation.0 as f32, inst.translation.1 as f32, inst.translation.2 as f32);
                let entry = groups.entry(inst.name.clone()).or_insert((0, mat_name, pos));
                entry.0 += 1;
            }

            let mut sorted_groups: Vec<(String, u32, String, glam::Vec3)> = groups
                .into_iter()
                .map(|(name, (qty, mat, pos))| (name, qty, mat, pos))
                .collect();
            sorted_groups.sort_by(|a, b| a.0.cmp(&b.0));

            for (idx, (name, qty, mat, pos)) in sorted_groups.into_iter().enumerate() {
                let item_no = idx + 1;
                bom_items.push(ducad_io::drawing::BomItem {
                    item_number: item_no,
                    part_name: name,
                    quantity: qty,
                    material: mat,
                    description: "Assembly Component".to_string(),
                });
                part_centers_3d.push((item_no, pos));
            }
        } else {
            // Skenario B: Dari Solid Bodies dokumen aktif
            let bodies_data = self.visible_bodies_with_material();
            if !bodies_data.is_empty() {
                let mut groups: std::collections::HashMap<String, (u32, String, glam::Vec3)> = std::collections::HashMap::new();
                for (name, mat, mesh) in &bodies_data {
                    let mat_name = match mat.preset {
                        ducad_core::MaterialPreset::MattePlastic => "Matte Plastic (ABS)".to_string(),
                        ducad_core::MaterialPreset::GlossyPlastic => "Glossy Plastic".to_string(),
                        ducad_core::MaterialPreset::AnodizedAluminum => "Aluminium 6061-T6".to_string(),
                        ducad_core::MaterialPreset::PolishedChrome => "Stainless Steel".to_string(),
                        ducad_core::MaterialPreset::TranslucentGlass => "Acrylic / Glass".to_string(),
                        ducad_core::MaterialPreset::Custom => "Custom Material".to_string(),
                    };
                    let center = if let Some((bmin, bmax)) = mesh.bounding_box() {
                        glam::Vec3::new(
                            (bmin[0] + bmax[0]) * 0.5,
                            (bmin[1] + bmax[1]) * 0.5,
                            (bmin[2] + bmax[2]) * 0.5,
                        )
                    } else {
                        glam::Vec3::ZERO
                    };
                    let entry = groups.entry(name.to_string()).or_insert((0, mat_name, center));
                    entry.0 += 1;
                }

                let mut sorted_groups: Vec<(String, u32, String, glam::Vec3)> = groups
                    .into_iter()
                    .map(|(name, (qty, mat, pos))| (name, qty, mat, pos))
                    .collect();
                sorted_groups.sort_by(|a, b| a.0.cmp(&b.0));

                for (idx, (name, qty, mat, pos)) in sorted_groups.into_iter().enumerate() {
                    let item_no = idx + 1;
                    bom_items.push(ducad_io::drawing::BomItem {
                        item_number: item_no,
                        part_name: name,
                        quantity: qty,
                        material: mat,
                        description: "Solid Body Component".to_string(),
                    });
                    part_centers_3d.push((item_no, pos));
                }
            }
        }

        if !bom_items.is_empty() {
            sheet.bom_table.items = bom_items;
            sheet.show_bom_table = true;

            // Buat Callout Balloons untuk Isometric View
            let (_, right_vec, up_vec) = ducad_kernel::ProjectedViewKind::Isometric.camera_vectors();
            let right_g = glam::Vec3::new(right_vec.x, right_vec.y, right_vec.z);
            let up_g = glam::Vec3::new(up_vec.x, up_vec.y, up_vec.z);

            let iso_info = sheet
                .view_placements
                .iter()
                .find(|p| p.kind == ducad_kernel::ProjectedViewKind::Isometric)
                .map(|p| (p.center_mm, p.scale, sheet.drawing.isometric.center_2d()));

            if let Some((iso_center, s, v_center)) = iso_info {
                for (item_no, p3d) in part_centers_3d {
                    let u = p3d.dot(right_g);
                    let v = p3d.dot(up_g);
                    let target_x = iso_center[0] + (u - v_center[0]) * s;
                    let target_y = iso_center[1] + (v - v_center[1]) * s;
                    let balloon_pos = [target_x + 18.0, target_y + 12.0];
                    sheet.add_balloon(item_no, [target_x, target_y], balloon_pos, ducad_kernel::ProjectedViewKind::Isometric);
                }
                sheet.auto_position_balloons_around_iso();
            }
        }

        if let Some(path) = &self.current_file_path {
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                sheet.title_block.project_title = stem.to_uppercase();
                sheet.title_block.drawing_number = format!("DWG-{}", stem.to_uppercase());
            }
        }

        // Lembar tersimpan: BOM, balon, dan kepala gambar hasil suntingan
        // pengguna menang atas yang dibangkitkan otomatis di atas.
        if let Some(layout) = spec.layout.as_ref().filter(|_| stored) {
            if let Some(bom) = &layout.bom {
                sheet.bom_table = bom.clone();
            }
            sheet.balloons = layout.balloons.clone();
            if let Some(tb) = &layout.title_block {
                let scale = sheet.title_block.scale.clone();
                sheet.title_block = tb.clone();
                sheet.title_block.scale = scale;
            }
        }

        sheet
    }

    /// Spec bawaan lembar GUI: A4 lanskap, potongan mengikuti panel Section.
    fn default_drawing_spec(&self) -> ducad_io::drawing::DrawingSpec {
        let sections = self.section_enabled.then(|| {
            let axis = match self.section_axis {
                crate::types::SectionAxis::X => ducad_kernel::SectionAxis::X,
                crate::types::SectionAxis::Y => ducad_kernel::SectionAxis::Y,
                crate::types::SectionAxis::Z => ducad_kernel::SectionAxis::Z,
            };
            // Panel Section memakai posisi mutlak; spec memakai offset dari
            // pusat kotak pembatas.
            let meshes = self.visible_body_meshes();
            let refs: Vec<&ducad_kernel::KernelMesh> = meshes.iter().map(|(_, m)| *m).collect();
            let center = ducad_kernel::KernelMesh::merge(&refs)
                .bounding_box()
                .map(|(lo, hi)| [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5, (lo[2] + hi[2]) * 0.5])
                .unwrap_or([0.0; 3]);
            let i = match axis {
                ducad_kernel::SectionAxis::X => 0,
                ducad_kernel::SectionAxis::Y => 1,
                ducad_kernel::SectionAxis::Z => 2,
            };
            vec![ducad_io::drawing::SectionSpec {
                label: "A".to_string(),
                parent: if i == 2 { ducad_io::drawing::ParentView::Front } else { ducad_io::drawing::ParentView::Top },
                axis: Some(axis),
                offset: self.section_offset - center[i],
                flip: false,
                path: None,
            }]
        });
        ducad_io::drawing::DrawingSpec {
            paper: ducad_io::drawing::PaperSize::A4Landscape,
            sections,
            ..Default::default()
        }
    }

    /// Isi gambar render berbayang lembar (CPU, sama dengan jalur headless).
    fn render_sheet_shaded(&self, sheet: &mut ducad_io::drawing::DrawingSheet) {
        if sheet.shaded.is_empty() {
            return;
        }
        let bodies = self.visible_bodies_with_material();
        let shaded: Vec<ducad_io::drawing::ShadedBody<'_>> = bodies
            .iter()
            .map(|(_, mat, mesh)| ducad_io::drawing::ShadedBody {
                mesh,
                color: [mat.base_color[0], mat.base_color[1], mat.base_color[2]],
            })
            .collect();
        for view in &mut sheet.shaded {
            let (w, h) = view.pixel_size();
            view.image = ducad_io::drawing::render_shaded(&shaded, view.spec.camera, w, h);
        }
    }

    /// Penanda murah "geometri berubah": jumlah body + sidik jari mesh-nya.
    pub(crate) fn drawing_geometry_stamp(&self) -> u64 {
        let mut stamp = 0xcbf2_9ce4_8422_2325u64;
        for (id, body) in self.model.doc.bodies.iter() {
            if !body.visible {
                continue;
            }
            if let Some(geo) = self.model.geometry.get(id) {
                stamp = (stamp ^ geo.mesh_fingerprint).wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        stamp
    }

    /// Salin keadaan lembar yang sedang disunting ke `drawing_spec` (tata
    /// letak, skala, tampak, catatan) supaya bisa disimpan dan dibangun ulang.
    pub(crate) fn capture_drawing_spec(&mut self) {
        let Some(sheet) = &self.drawing_sheet_doc else {
            return;
        };
        let mut spec = self.drawing_spec.clone().unwrap_or_else(|| self.default_drawing_spec());
        spec.paper = sheet.paper_size;
        spec.scale = ducad_io::drawing::ScaleSpec::Fixed(sheet.scale);
        spec.views = sheet.view_options.clone();
        spec.hidden_lines = sheet.show_hidden_lines;
        spec.notes = sheet.notes.clone();
        spec.shaded = sheet.shaded.iter().map(|s| s.spec).collect();
        // Potongan yang dihapus di editor ikut hilang dari spec.
        let labels: Vec<String> = sheet.drawing.sections.iter().map(|s| s.label.to_ascii_uppercase()).collect();
        match &mut spec.sections {
            Some(list) => list.retain(|s| labels.contains(&s.label.to_ascii_uppercase())),
            None if labels.is_empty() => spec.sections = Some(Vec::new()),
            None => {}
        }
        spec.layout = Some(sheet.to_layout());
        self.drawing_spec = Some(spec);
    }

    /// Bangun ulang lembar dari geometri terkini; tata letak pengguna dan
    /// dimensi asosiatif dipertahankan lewat `DrawingSpec.layout`.
    pub(crate) fn rebuild_drawing_sheet(&mut self) {
        self.capture_drawing_spec();
        let sheet = self.build_annotated_drawing_sheet();
        self.drawing_sheet_geometry = self.drawing_geometry_stamp();
        self.drawing_sheet_doc = Some(sheet);
    }

    /// Daftar potongan spec yang bisa diubah; potongan A-A bawaan
    /// (`sections: None`) dijadikan eksplisit dulu.
    fn drawing_sections_mut(spec: &mut ducad_io::drawing::DrawingSpec) -> &mut Vec<ducad_io::drawing::SectionSpec> {
        spec.sections.get_or_insert_with(|| {
            vec![ducad_io::drawing::SectionSpec {
                label: "A".to_string(),
                parent: ducad_io::drawing::ParentView::Top,
                axis: Some(ducad_kernel::SectionAxis::Y),
                offset: 0.0,
                flip: false,
                path: None,
            }]
        })
    }

    /// Alat Section: tambah potongan dari garis potong di tampak induk
    /// (`points` = koordinat model 2D tampak itu).
    pub(crate) fn drawing_add_section(&mut self, parent: ducad_kernel::ProjectedViewKind, points: Vec<[f32; 2]>) {
        let Some(sheet) = &self.drawing_sheet_doc else {
            return;
        };
        let parent_view = match parent {
            ducad_kernel::ProjectedViewKind::Front => ducad_io::drawing::ParentView::Front,
            ducad_kernel::ProjectedViewKind::Right => ducad_io::drawing::ParentView::Right,
            _ => ducad_io::drawing::ParentView::Top,
        };
        // Spec menyimpan garis potong relatif pusat kotak pembatas.
        let (lo, hi) = (sheet.drawing.model_bbox_min, sheet.drawing.model_bbox_max);
        let center = (glam::Vec3::from_array(lo) + glam::Vec3::from_array(hi)) * 0.5;
        let (_, right, up) = parent.camera_vectors();
        let (cu, cv) = (center.dot(right), center.dot(up));
        let path: Vec<[f32; 2]> = points.iter().map(|p| [p[0] - cu, p[1] - cv]).collect();

        self.capture_drawing_spec();
        let Some(mut spec) = self.drawing_spec.clone() else {
            return;
        };
        let sections = Self::drawing_sections_mut(&mut spec);
        let label = ('A'..='Z')
            .find(|c| !sections.iter().any(|s| s.label.eq_ignore_ascii_case(&c.to_string())))
            .unwrap_or('Z');
        sections.push(ducad_io::drawing::SectionSpec {
            label: label.to_string(),
            parent: parent_view,
            axis: None,
            offset: 0.0,
            flip: false,
            path: Some(path),
        });
        // Tampak baru butuh tempat: tata letak tampak dihitung ulang.
        if let Some(layout) = &mut spec.layout {
            layout.views.clear();
        }
        self.drawing_spec = Some(spec);
        let sheet = self.build_annotated_drawing_sheet();
        let made = sheet.drawing.section(label).is_some_and(|s| s.cut_area_mm2 > 1e-6);
        self.drawing_sheet_geometry = self.drawing_geometry_stamp();
        self.drawing_sheet_doc = Some(sheet);
        self.file_status = Some(if made {
            format!("Potongan {label}-{label} ditambahkan")
        } else {
            format!("Potongan {label}-{label}: garis potong tidak memotong body")
        });
    }

    /// Balik arah pandang potongan berlabel `label`.
    pub(crate) fn drawing_flip_section(&mut self, label: char) {
        self.capture_drawing_spec();
        let Some(mut spec) = self.drawing_spec.clone() else {
            return;
        };
        let sections = Self::drawing_sections_mut(&mut spec);
        if let Some(s) = sections.iter_mut().find(|s| s.label.eq_ignore_ascii_case(&label.to_string())) {
            s.flip = !s.flip;
        }
        self.drawing_spec = Some(spec);
        let sheet = self.build_annotated_drawing_sheet();
        self.drawing_sheet_geometry = self.drawing_geometry_stamp();
        self.drawing_sheet_doc = Some(sheet);
    }

    /// Sisipkan render berbayang dari arah kamera viewport saat ini.
    pub(crate) fn drawing_insert_shaded(&mut self) {
        self.capture_drawing_spec();
        let Some(mut spec) = self.drawing_spec.clone() else {
            return;
        };
        let eye = (self.camera.eye() - self.camera.target).normalize_or_zero();
        let camera = ducad_io::drawing::ShadedCamera::Custom {
            yaw: eye.x.atan2(-eye.y).to_degrees(),
            pitch: eye.z.clamp(-1.0, 1.0).asin().to_degrees(),
        };
        spec.shaded.push(ducad_io::drawing::ShadedSpec { camera, px_per_mm: 8 });
        // Kolom render menggeser tampak lain: tata letak tampak dihitung ulang.
        if let Some(layout) = &mut spec.layout {
            layout.views.clear();
            layout.shaded_centers.clear();
        }
        self.drawing_spec = Some(spec);
        let sheet = self.build_annotated_drawing_sheet();
        self.drawing_sheet_geometry = self.drawing_geometry_stamp();
        self.drawing_sheet_doc = Some(sheet);
    }

    /// Membuka tampilan lembar kerja teknik 2D (Drawing Sheet).
    pub fn open_drawing_sheet(&mut self) {
        if self.drawing_sheet_doc.is_none() {
            let sheet = self.build_annotated_drawing_sheet();
            self.drawing_sheet_geometry = self.drawing_geometry_stamp();
            self.drawing_sheet_doc = Some(sheet);
        }
        self.drawing_sheet_state.is_open = true;
        let act_title = ducad_i18n::t!("menu-drawing-sheet");
        self.record_activity(
            ducad_ui::ActivityKindUi::Solid3D,
            &act_title,
            "Membuka lembar kerja teknik 2D (Drawing Sheet)",
        );
    }

    /// Ekspor lembar kerja gambar teknik ke PDF Vektor.
    pub fn export_drawing_pdf(&mut self) {
        let sheet = self
            .drawing_sheet_doc
            .as_ref()
            .cloned()
            .unwrap_or_else(|| self.build_annotated_drawing_sheet());

        let filter_name = ducad_i18n::t!("file-pdf-filter");
        let default_name = format!(
            "{}.pdf",
            sheet
                .title_block
                .project_title
                .to_lowercase()
                .replace(' ', "_")
        );

        let Some(path) = self.pick_save_path(&filter_name, &["pdf"], &default_name) else {
            return;
        };

        match ducad_io::export_pdf(&sheet, &path) {
            Ok(_) => {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("drawing.pdf");
                self.file_status = Some(ducad_i18n::t!("file-exported-pdf", name = name));
                self.onboarding.note_exported("pdf");
            }
            Err(e) => {
                let err_str = e.to_string();
                self.file_status =
                    Some(ducad_i18n::t!("file-export-pdf-failed", error = err_str.as_str()));
            }
        }
    }

    /// Ekspor lembar kerja gambar teknik ke file CAD DXF ber-layer.
    pub fn export_drawing_dxf(&mut self) {
        let sheet = self
            .drawing_sheet_doc
            .as_ref()
            .cloned()
            .unwrap_or_else(|| self.build_annotated_drawing_sheet());

        let filter_name = ducad_i18n::t!("file-drawing-dxf-filter");
        let default_name = format!(
            "{}_drawing.dxf",
            sheet
                .title_block
                .project_title
                .to_lowercase()
                .replace(' ', "_")
        );

        let Some(path) = self.pick_save_path(&filter_name, &["dxf"], &default_name) else {
            return;
        };

        match ducad_io::export_drawing_sheet(&sheet, &path) {
            Ok(_) => {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("drawing.dxf");
                self.file_status = Some(ducad_i18n::t!("file-exported-drawing-dxf", name = name));
            }
            Err(e) => {
                let err_str = e.to_string();
                self.file_status =
                    Some(ducad_i18n::t!("file-export-drawing-dxf-failed", error = err_str.as_str()));
            }
        }
    }

    /// Ekspor lembar kerja gambar teknik ke file SVG Vektor 2D.
    pub fn export_drawing_svg(&mut self) {
        let sheet = self
            .drawing_sheet_doc
            .as_ref()
            .cloned()
            .unwrap_or_else(|| self.build_annotated_drawing_sheet());

        let filter_name = ducad_i18n::t!("file-drawing-svg-filter");
        let default_name = format!(
            "{}_drawing.svg",
            sheet
                .title_block
                .project_title
                .to_lowercase()
                .replace(' ', "_")
        );

        let Some(path) = self.pick_save_path(&filter_name, &["svg"], &default_name) else {
            return;
        };

        match ducad_io::export_drawing_sheet_svg(&sheet, &path) {
            Ok(_) => {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("drawing.svg");
                self.file_status = Some(ducad_i18n::t!("file-exported-drawing-svg", name = name));
            }
            Err(e) => {
                let err_str = e.to_string();
                self.file_status =
                    Some(ducad_i18n::t!("file-export-drawing-svg-failed", error = err_str.as_str()));
            }
        }
    }

    /// Ekspor Vector Snapshot: "memipihkan" sudut pandang kamera viewport saat
    /// ini menjadi garis vektor 2D dan menuliskannya sebagai berkas SVG.
    ///
    /// Berbeda dengan [`Self::export_drawing_svg`] yang menghasilkan lembar
    /// gambar teknik berskala milimeter dari empat tampak ortogonal baku,
    /// fungsi ini menangkap PERSIS sudut pandang yang sedang dipakai — lengkap
    /// dengan perspektif, pergeseran explode, dan bidang potong Section View —
    /// dalam koordinat piksel viewport.
    pub fn export_vector_snapshot(&mut self) {
        let snapshot = match self.capture_view_snapshot() {
            Ok(s) => s,
            Err(msg) => {
                self.file_status = Some(msg);
                return;
            }
        };

        let filter_name = ducad_i18n::t!("file-drawing-svg-filter");
        let default_name = self
            .current_file_path
            .as_ref()
            .and_then(|p| p.file_stem())
            .and_then(|n| n.to_str())
            .map(|stem| format!("{stem}_snapshot.svg"))
            .unwrap_or_else(|| "snapshot.svg".to_string());

        let Some(path) = self.pick_save_path(&filter_name, &["svg"], &default_name) else {
            return;
        };

        match ducad_io::export_vector_snapshot_svg(&snapshot, &path) {
            Ok(_) => {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("snapshot.svg");
                let count = snapshot.segments.len().to_string();
                self.file_status = Some(ducad_i18n::t!(
                    "file-exported-snapshot",
                    name = name,
                    count = count.as_str()
                ));
            }
            Err(e) => {
                let err_str = e.to_string();
                self.file_status = Some(ducad_i18n::t!(
                    "file-export-snapshot-failed",
                    error = err_str.as_str()
                ));
            }
        }
    }

    /// Tangkapan vektor (HLR) sudut pandang viewport saat ini; `Err` berisi
    /// pesan status bila kosong / di luar bingkai.
    pub fn capture_view_snapshot(&self) -> Result<ducad_kernel::VectorSnapshot, String> {
        let camera = self.snapshot_camera();
        let sketch_segments = self.sketch_world_segments();

        // Body terlihat beserta penempatannya. `edge_lines` sudah dihitung
        // sekali saat body dibangun, jadi di sini tidak ada kerja kernel lagi.
        let bodies: Vec<(glam::Mat4, &BodyGeometry)> = self
            .model
            .geometry
            .iter()
            .filter_map(|(id, geo)| {
                let body = self.model.doc.bodies.get(id)?;
                if !body.visible {
                    return None;
                }
                Some((
                    glam::Mat4::from_translation(self.explode_display_offset(id)),
                    geo,
                ))
            })
            .collect();

        if bodies.is_empty() && sketch_segments.is_empty() {
            return Err(ducad_i18n::t!("file-snapshot-empty"));
        }

        let snapshot_bodies: Vec<ducad_kernel::SnapshotBody<'_>> = bodies
            .iter()
            .map(|(model, geo)| {
                ducad_kernel::SnapshotBody::with_model(&geo.edge_lines, geo.mesh.as_ref(), *model)
            })
            .collect();

        let options = ducad_kernel::SnapshotOptions {
            clip_plane: self.section_clip_plane(),
            ..Default::default()
        };
        let snapshot = ducad_kernel::extract_vector_snapshot(
            &camera,
            &snapshot_bodies,
            &sketch_segments,
            &options,
        );

        if snapshot.is_empty() {
            // Geometri ada, tapi tidak ada yang jatuh di dalam bingkai kamera.
            return Err(ducad_i18n::t!("file-snapshot-offscreen"));
        }
        Ok(snapshot)

    }

    /// Susun parameter kamera tangkapan dari kamera orbit viewport.
    ///
    /// `near` disamakan dengan yang dipakai matriks proyeksi render
    /// (`OrbitCamera::view_proj`) supaya geometri yang terpotong di layar juga
    /// terpotong di tangkapan.
    fn snapshot_camera(&self) -> ducad_kernel::SnapshotCamera {
        let [w, h] = self.last_viewport_size;
        ducad_kernel::SnapshotCamera {
            eye: self.camera.eye(),
            target: self.camera.target,
            up: glam::Vec3::Z,
            fov_y: self.camera.fov_y,
            width_px: w.max(1.0),
            height_px: h.max(1.0),
            near: (self.camera.distance * 0.001).max(0.01),
            orthographic: false,
        }
    }
}

/// Bangun ulang geometri body turunan oplog (format v4) dengan me-replay
/// `design` berkas lewat `ducad-engine`. Kunci = nama body.
pub(crate) fn replay_derived_bodies(
    path: &std::path::Path,
) -> anyhow::Result<std::collections::HashMap<String, BodyGeometry>> {
    let session = ducad_engine::Session::from_file(path)
        .map_err(|e| anyhow::anyhow!("gagal me-replay oplog {}: {}", path.display(), e.message))?;
    let mut model = session.into_model();
    let names: Vec<_> = model
        .doc
        .bodies
        .iter()
        .map(|(id, b)| (id, b.name.clone()))
        .collect();
    Ok(names
        .into_iter()
        .filter_map(|(id, name)| Some((name, model.geometry.remove(id)?)))
        .collect())
}
