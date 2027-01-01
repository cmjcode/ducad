use ducad_core::BodyId;
use ducad_ui::TapResponse;
use ducad_render::sketch::TransformGizmoPart;
use ducad_render::SketchPlane;
use ducad_sketch::{
    detect_rectangle, find_region_containing_entity, find_snap, find_snap_with_exclude_set, Entity,
    EntityId, RectAnchor, ResizeRectangle, UpdateEntity,
};

use ducad_i18n::t;
use ducad_ui::{
    CanvasHud, GizmoConfirmAction, MateHudAction, RoundingHudAction, RoundingHudStyle, ToolGuides,
};
use eframe::egui;
use glam::{DVec2, Vec3};
use slotmap::Key;

use crate::app::DuCADApp;
use crate::overlay::GIZMO_IDLE_HEIGHT_MM;
use crate::types::{RoundKind, ToolKind};
use crate::viewport::{pixel_tolerance_to_world, screen_to_plane_point, world_to_screen_pos};

/// Hasil satu frame popup angka gizmo (`DuCADApp::show_gizmo_value_popup`).
#[derive(Debug, Clone, Copy, PartialEq)]
enum GizmoPopupOutcome {
    /// Popup masih terbuka, belum ada keputusan.
    Open,
    /// Enter dengan angka valid (satuan tampilan).
    Commit(f64),
    /// Enter tetapi teks bukan angka.
    Invalid,
    /// Esc ditekan.
    Cancel,
    /// Fokus hilang (klik di luar) — tutup popup saja.
    Dismiss,
}

impl DuCADApp {
    pub fn screen_line_angle(&self, rect: egui::Rect, a: DVec2, b: DVec2) -> f32 {
        let a_3d = self.active_plane.to_world(a, 0.0);
        let b_3d = self.active_plane.to_world(b, 0.0);
        self.screen_angle_between_world_points(rect, a_3d, b_3d)
    }

    pub fn screen_angle_between_world_points(&self, rect: egui::Rect, a_3d: Vec3, b_3d: Vec3) -> f32 {
        match (
            world_to_screen_pos(&self.camera, rect, a_3d),
            world_to_screen_pos(&self.camera, rect, b_3d),
        ) {
            (Some(pa), Some(pb)) => {
                let mut angle = (pb - pa).angle();
                if angle > std::f32::consts::FRAC_PI_2 {
                    angle -= std::f32::consts::PI;
                } else if angle < -std::f32::consts::FRAC_PI_2 {
                    angle += std::f32::consts::PI;
                }
                angle
            }
            _ => 0.0,
        }
    }

    /// Garis penunjuk tipis dari posisi bawaan label ke label yang sudah
    /// digeser pengguna (Paritas 1.17). Tidak menggambar apa pun bila label
    /// belum pernah dipindah.
    fn paint_dim_leader(
        &self,
        ui: &egui::Ui,
        rect: egui::Rect,
        anchor: DVec2,
        offset: DVec2,
        label_2d: egui::Pos2,
    ) {
        if offset.length() < 1e-9 {
            return;
        }
        let Some(a) = world_to_screen_pos(&self.camera, rect, self.active_plane.to_world(anchor, 0.0)) else {
            return;
        };
        ui.painter().line_segment(
            [a, label_2d],
            egui::Stroke::new(1.0, egui::Color32::from_rgba_unmultiplied(120, 160, 220, 160)),
        );
    }

    /// Terapkan hasil edit satu pill dimensi (Fase 3 — "Tampilkan Semua Ukuran" interaktif).
    /// Line yg jadi bagian dari rectangle tertutup di-resize lewat `ResizeRectangle` (P atau L,
    /// anchor Center) supaya sisi lainnya ikut konsisten, bukan cuma menggeser 1 endpoint sendirian.
    fn commit_dimension_pill_edit(&mut self, id: EntityId, new_value_mm: f64) {
        let new_value_mm = new_value_mm.max(1e-3);
        let Some(entity) = self.sketch().entities.get(id).cloned() else {
            return;
        };
        match entity {
            Entity::Line { start, end, is_construction } => {
                if let Some(region) = find_region_containing_entity(self.sketch(), id) {
                    if let Some(r) = detect_rectangle(self.sketch(), &region.entity_ids) {
                        if let Some(side_idx) = r.entity_ids.iter().position(|&e| e == id) {
                            let new_lines = if side_idx % 2 == 0 {
                                r.resized_lines(new_value_mm, r.length_l, RectAnchor::Center)
                            } else {
                                r.resized_lines(r.length_p, new_value_mm, RectAnchor::Center)
                            };
                            self.execute_sketch_command(Box::new(ResizeRectangle::new(
                                "Ubah Ukuran Rectangle",
                                new_lines,
                            )));
                            return;
                        }
                    }
                }
                let dir = (end - start).normalize_or_zero();
                let new_end = start + dir * new_value_mm;
                self.execute_sketch_command(Box::new(UpdateEntity::new(
                    "Ubah Panjang Garis",
                    id,
                    Entity::line(start, new_end).with_construction(is_construction),
                )));
            }
            Entity::Circle { .. } | Entity::Arc { .. }
                if self.commit_radius_via_constraint(id, new_value_mm) => {}
            Entity::Circle { center, is_construction, .. } => {
                self.execute_sketch_command(Box::new(UpdateEntity::new(
                    "Ubah Radius Lingkaran",
                    id,
                    Entity::circle(center, new_value_mm).with_construction(is_construction),
                )));
            }
            Entity::Arc { center, start_angle, end_angle, is_construction, .. } => {
                self.execute_sketch_command(Box::new(UpdateEntity::new(
                    "Ubah Radius Busur",
                    id,
                    Entity::arc(center, new_value_mm, start_angle, end_angle).with_construction(is_construction),
                )));
            }
            // Ellipse punya 2 angka (Rx/Ry) sekaligus — popup 1-angka tidak pas, jadi
            // sengaja tetap pill statis (non-interaktif), lihat loop render di bawah.
            Entity::Ellipse { .. }
            | Entity::Spline { .. }
            | Entity::Path { .. }
            | Entity::Point { .. } => {}
        }
    }

    /// Popup kecil "ketik angka baru" di bawah pill dimensi yg sedang diedit — persis pola
    /// popup gizmo fillet/extrude di bawah (`gizmo_dimension_editing` dkk.), cuma generik utk
    /// entity sketch mana pun lewat `commit` (di-set, bukan langsung dieksekusi, supaya
    /// `render_all_element_dimensions` tetap satu titik yg memanggil `commit_dimension_pill_edit`).
    fn show_dimension_pill_edit_popup(
        &mut self,
        ui: &mut egui::Ui,
        id: EntityId,
        pos_2d: egui::Pos2,
        commit: &mut Option<(EntityId, f64)>,
    ) {
        let popup_rect =
            egui::Rect::from_center_size(pos_2d + egui::vec2(0.0, 28.0), egui::vec2(100.0, 32.0));
        self.ui_lock.hold_prompt();
        egui::Area::new(egui::Id::unique(("ducad-dim-pill-edit-popup", id.data().as_ffi())))
            .fixed_pos(popup_rect.min)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    let resp = ui.text_edit_singleline(&mut self.editing_dimension_input);
                    // Hanya minta fokus bila belum fokus: `request_focus()` tiap frame memaksa egui-winit
                    // me-restart IME setiap frame (keyboard virtual iPad muncul-hilang berulang).
                    // Dibaca SEBELUM meminta fokus: `request_focus()` menghapus tanda ini
                    // sehingga klik di luar dulu tidak pernah menutup kotak.
                    let closed_outside = resp.lost_focus();
                    if !resp.has_focus() && !closed_outside {
                        resp.request_focus();
                    }
                    if let Some(err) = &self.dimension_input_error {
                        ui.colored_label(egui::Color32::from_rgb(255, 99, 88), err);
                    }
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        self.editing_dimension_entity = None;
                        self.dimension_input_error = None;
                    } else if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        // Satuan eksplisit/ekspresi diterima; input tidak valid
                        // tidak menutup popup diam-diam (Step 2).
                        match self.unit.parse_input_mm(&self.editing_dimension_input) {
                            Ok(mm) => {
                                *commit = Some((id, mm));
                                self.editing_dimension_entity = None;
                                self.dimension_input_error = None;
                            }
                            Err(e) => self.dimension_input_error = Some(e),
                        }
                    } else if closed_outside {
                        self.editing_dimension_entity = None;
                        self.dimension_input_error = None;
                    }
                });
            });
    }

    /// Radius klik (px) di sekitar pusat pill dimensi bbox body 3D — dipakai gating raycast
    /// pick vertex/edge/face (`input/sketch.rs`) supaya klik di pill tidak "diserobot" jadi
    /// pilih rusuk/sudut utk fillet/chamfer. Posisi pill SENGAJA persis di tengah rusuk bbox,
    /// yg pada body axis-aligned sederhana sering berhimpit persis dgn rusuk asli objek —
    /// akar bug "klik ukuran malah muncul gizmo rounded".
    const BODY_DIM_PILL_HIT_RADIUS_PX: f32 = 28.0;

    /// Posisi layar + panjang (mm) tiap pill dimensi bbox X/Y/Z body 3D yg SEDANG ditampilkan
    /// — kosong kalau checkbox "Tampilkan Semua Ukuran" nonaktif, sedang mode sketch, atau
    /// tidak ada tepat 1 body terpilih. Dipakai render pill itu sendiri DAN guard klik di
    /// `input/sketch.rs`, supaya logika bbox/gating cuma ada di satu tempat.
    pub fn body_dim_pill_screen_hits(&self, rect: egui::Rect) -> Vec<(usize, egui::Pos2, f64)> {
        if !self.show_all_dimensions || self.is_sketching {
            return Vec::new();
        }
        let Some((body_id, _)) = self.selected_single_body_center() else {
            return Vec::new();
        };
        let Some(geo) = self.model.geometry.get(body_id) else {
            return Vec::new();
        };
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for p in &geo.mesh.positions {
            for k in 0..3 {
                min[k] = min[k].min(p[k]);
                max[k] = max[k].max(p[k]);
            }
        }
        let world_positions = [
            Vec3::new((min[0] + max[0]) * 0.5, min[1], min[2]),
            Vec3::new(min[0], (min[1] + max[1]) * 0.5, min[2]),
            Vec3::new(min[0], min[1], (min[2] + max[2]) * 0.5),
        ];
        let lengths = [
            (max[0] - min[0]).abs() as f64,
            (max[1] - min[1]).abs() as f64,
            (max[2] - min[2]).abs() as f64,
        ];
        (0..3)
            .filter_map(|axis| {
                world_to_screen_pos(&self.camera, rect, world_positions[axis])
                    .map(|pos_2d| (axis, pos_2d, lengths[axis]))
            })
            .collect()
    }

    /// True kalau `screen_pos` (posisi klik) jatuh di dekat salah satu pill dimensi bbox body
    /// 3D yg sedang tampil — dipakai `input/sketch.rs` utk skip raycast pick vertex/edge/face
    /// SEBELUM dieksekusi, bukan sesudahnya (klik tunggal cuma boleh berarti SATU hal: edit
    /// ukuran ATAU pilih rusuk/sudut, tidak dua-duanya sekaligus).
    pub fn body_dim_pill_hit_at(&self, rect: egui::Rect, screen_pos: egui::Pos2) -> bool {
        if !self.show_all_dimensions || self.is_sketching {
            return false;
        }
        if self.body_dim_pill_screen_hits(rect)
            .iter()
            .any(|(_, pos_2d, _)| pos_2d.distance(screen_pos) < Self::BODY_DIM_PILL_HIT_RADIUS_PX)
        {
            return true;
        }
        for (id, geo) in self.model.geometry.iter() {
            let visible = self.model.doc.bodies.get(id).is_some_and(|b| b.visible);
            if !visible {
                continue;
            }
            for (mid, _, _, _) in &geo.edge_dims {
                let world_pt = Vec3::new(mid.0 as f32, mid.1 as f32, mid.2 as f32);
                if let Some(pos_2d) = world_to_screen_pos(&self.camera, rect, world_pt) {
                    if pos_2d.distance(screen_pos) < Self::BODY_DIM_PILL_HIT_RADIUS_PX {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Dimensi radius lingkaran yang SELALU tampil di mode sketch (tidak bergantung
    /// "Tampilkan Semua Ukuran"), digambar dengan gaya garis ukur gambar teknik agar
    /// jelas ini ukuran dan bukan geometri: garis radius kuning (warna sama dengan
    /// ruler/measure) dari pusat ke keliling searah sumbu-U bidang aktif, titik kecil
    /// di pusat, panah di ujung menunjuk ke keliling, dan pill "R nilai" sejajar garis
    /// dengan offset tegak lurus supaya tidak menutupi garisnya. Untuk lingkaran yang
    /// tampak kecil di layar, pill dibawa ke luar lingkaran lewat garis leader. Klik
    /// pill → ketik radius baru → lingkaran di-update presisi lewat
    /// `commit_dimension_pill_edit`.
    pub fn render_circle_radius_dimensions(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        if !self.is_sketching {
            return;
        }
        let circles: Vec<(EntityId, DVec2, f64)> = self
            .sketch()
            .entities
            .iter()
            .filter(|(id, _)| !self.sketch().is_hidden(*id))
            .filter_map(|(id, e)| match e {
                Entity::Circle { center, radius, .. } => Some((id, *center, *radius)),
                _ => None,
            })
            .collect();
        if circles.is_empty() {
            return;
        }

        // Warna identik dengan garis ruler/measure (`COLOR_MEASURE` di ducad-render).
        let line_color = egui::Color32::from_rgba_premultiplied(255, 242, 90, 230);
        let stroke = egui::Stroke::new(1.2, line_color);
        const ARROW_LEN: f32 = 9.0;
        const ARROW_HALF_W: f32 = 3.5;
        const PILL_OFFSET: f32 = 16.0;
        const LEADER_LEN: f32 = 34.0;
        const MIN_INLINE_RADIUS_PX: f32 = 60.0;
        let mut commit: Option<(EntityId, f64)> = None;

        for (id, center, radius) in circles {
            let edge = center + DVec2::new(radius, 0.0);
            let c_3d = self.active_plane.to_world(center, 0.0);
            let e_3d = self.active_plane.to_world(edge, 0.0);
            let (Some(c_2d), Some(e_2d)) = (
                world_to_screen_pos(&self.camera, rect, c_3d),
                world_to_screen_pos(&self.camera, rect, e_3d),
            ) else {
                continue;
            };
            let delta = e_2d - c_2d;
            if !delta.x.is_finite() || !delta.y.is_finite() || delta.length() < 1.0 {
                continue;
            }
            let dir = delta.normalized();
            let normal = egui::vec2(-dir.y, dir.x);

            let painter = ui.painter();
            painter.line_segment([c_2d, e_2d], stroke);
            painter.circle_filled(c_2d, 2.0, line_color);
            // Panah di ujung menunjuk KELUAR ke keliling lingkaran.
            let base = e_2d - dir * ARROW_LEN;
            painter.add(egui::Shape::convex_polygon(
                vec![e_2d, base + normal * ARROW_HALF_W, base - normal * ARROW_HALF_W],
                line_color,
                egui::Stroke::NONE,
            ));

            // Pill: sejajar garis, digeser tegak lurus (ke arah "atas" layar) dari titik
            // tengah; bila radius kecil di layar, ditarik keluar lewat leader.
            let up_normal = if normal.y <= 0.0 { normal } else { -normal };
            let mid = c_2d.lerp(e_2d, 0.5);
            let pos_2d = if delta.length() >= MIN_INLINE_RADIUS_PX {
                mid + up_normal * PILL_OFFSET
            } else {
                let leader_end = e_2d + dir * LEADER_LEN;
                painter.line_segment([e_2d, leader_end], stroke);
                leader_end + dir * 8.0
            };
            let angle = self.screen_line_angle(rect, center, edge);

            let diameter = self.sketch_dims.show_diameter;
            let shown = if diameter { radius * 2.0 } else { radius };
            let text = format!("{} {}", if diameter { "Ø" } else { "R" }, self.unit.format_precise(shown));
            let is_editing = self.editing_dimension_entity == Some(id);
            let resp = ui
                .push_id(("ducad-dim-pill-circle-radius", id.data().as_ffi()), |ui| {
                    CanvasHud::render_interactive_dimension_pill_aligned(
                        ui, pos_2d, angle, &text, is_editing,
                    )
                })
                .inner
                .on_hover_text(t!("dim-toggle-diameter-tip"));
            // Klik kanan: ganti tampilan R ↔ Ø untuk semua lingkaran.
            if ducad_ui::alt_clicked(&resp) {
                self.sketch_dims.show_diameter = !diameter;
            }
            if resp.tapped() && !is_editing {
                self.editing_dimension_entity = Some(id);
                self.editing_dimension_input = format!("{:.2}", self.unit.to_display_val(shown));
            }
            if is_editing {
                self.show_dimension_pill_edit_popup(ui, id, pos_2d, &mut commit);
            }
        }

        if let Some((id, value_mm)) = commit {
            let radius_mm = if self.sketch_dims.show_diameter { value_mm * 0.5 } else { value_mm };
            self.commit_dimension_pill_edit(id, radius_mm);
        }
    }

    pub fn render_all_element_dimensions(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        const COINCIDENCE_POS_EPS: f32 = 1e-3;
        const COINCIDENCE_LEN_EPS: f64 = 1e-3;

        let mut line_anchors_2d: Vec<(Vec3, f64)> = Vec::new();
        let mut shown_3d_edges: Vec<(Vec3, f64)> = Vec::new();
        let mut edge_dim_commit: Option<(BodyId, usize, f64)> = None;

        // 1. Jika di Mode 3D (!is_sketching): gambar dimensi rusuk 3D INTERAKTIF terlebih dahulu.
        // Seluruh rusuk body (termasuk rusuk bawah yang berhimpit dengan sketch profil awal)
        // diprioritaskan sebagai dimensi 3D interaktif yang bisa langsung diedit.
        if !self.is_sketching {
            for (id, geo) in self.model.geometry.iter() {
                let visible = self.model.doc.bodies.get(id).is_some_and(|b| b.visible);
                if !visible {
                    continue;
                }
                let bid_raw = id.data().as_ffi();
                for (edge_idx, (mid, start, end, length)) in geo.edge_dims.iter().enumerate() {
                    let world_pt = Vec3::new(mid.0 as f32, mid.1 as f32, mid.2 as f32);
                    shown_3d_edges.push((world_pt, *length));

                    if let Some(pos_2d) = world_to_screen_pos(&self.camera, rect, world_pt) {
                        let start_pt = Vec3::new(start.0 as f32, start.1 as f32, start.2 as f32);
                        let end_pt = Vec3::new(end.0 as f32, end.1 as f32, end.2 as f32);
                        let angle = self.screen_angle_between_world_points(rect, start_pt, end_pt);
                        let is_editing = self.editing_edge_dim == Some((id, edge_idx));
                        let text = self.unit.format_precise(*length);
                        let resp = ui
                            .push_id(("ducad-edge-dim-pill", bid_raw, edge_idx), |ui| {
                                CanvasHud::render_interactive_dimension_pill_aligned(
                                    ui,
                                    pos_2d,
                                    angle,
                                    &text,
                                    is_editing,
                                )
                            })
                            .inner;
                        if resp.tapped() && !is_editing {
                            self.editing_edge_dim = Some((id, edge_idx));
                            self.editing_edge_dim_input =
                                format!("{:.2}", self.unit.to_display_val(*length));
                            self.selected_bodies.clear();
                            self.selected_bodies.insert(id);
                        }
                        if is_editing {
                            let popup_rect = egui::Rect::from_center_size(
                                pos_2d + egui::vec2(0.0, 28.0),
                                egui::vec2(100.0, 32.0),
                            );
                            self.ui_lock.hold_prompt();
                            egui::Area::new(egui::Id::unique((
                                "ducad-edge-dim-edit-popup",
                                bid_raw,
                                edge_idx,
                            )))
                            .fixed_pos(popup_rect.min)
                            .order(egui::Order::Foreground)
                            .show(ui.ctx(), |ui| {
                                egui::Frame::popup(ui.style()).show(ui, |ui| {
                                    let resp =
                                        ui.text_edit_singleline(&mut self.editing_edge_dim_input);
                                    // Hanya minta fokus bila belum fokus: `request_focus()` tiap frame memaksa egui-winit
                                    // me-restart IME setiap frame (keyboard virtual iPad muncul-hilang berulang).
                                    // Dibaca SEBELUM meminta fokus: `request_focus()` menghapus tanda ini
                                    // sehingga klik di luar dulu tidak pernah menutup kotak.
                                    let closed_outside = resp.lost_focus();
                                    if !resp.has_focus() && !closed_outside {
                                        resp.request_focus();
                                    }
                                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                        self.editing_edge_dim = None;
                                    } else if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                        if let Ok(new_len_mm) =
                                            self.unit.parse_input_mm(&self.editing_edge_dim_input)
                                        {
                                            edge_dim_commit = Some((id, edge_idx, new_len_mm));
                                        }
                                        self.editing_edge_dim = None;
                                    } else if closed_outside {
                                        self.editing_edge_dim = None;
                                    }
                                });
                            });
                        }
                    }
                }
            }

            if let Some((b_id, e_idx, new_len_mm)) = edge_dim_commit {
                self.scale_body_by_edge(b_id, e_idx, new_len_mm);
                self.editing_edge_dim = None;
            }
        }

        // 2. Render entitas sketch 2D:
        // - Di mode sketch (`is_sketching`): interaktif & bebas diedit.
        // - Di mode 3D (`!is_sketching`): hanya digambar jika TIDAK berhimpit dengan rusuk 3D solid body.
        let entities: Vec<(EntityId, Entity)> = self
            .sketch()
            .entities
            .iter()
            .filter(|(id, _)| !self.sketch().is_hidden(*id))
            .map(|(id, e)| (id, e.clone()))
            .collect();
        let mut commit: Option<(EntityId, f64)> = None;

        for (id, entity) in &entities {
            let id = *id;
            match entity {
                Entity::Line { start, end, .. } => {
                    let len = (*end - *start).length();
                    let mid = (*start + *end) * 0.5;
                    let label_3d = self.active_plane.to_world(mid, 0.0);
                    line_anchors_2d.push((label_3d, len));

                    // Di mode 3D, jika garis sketch sudah terwakili oleh rusuk 3D solid body, jangan gambar duplikatnya
                    if !self.is_sketching {
                        let already_covered_by_3d = shown_3d_edges.iter().any(|(anchor, elen)| {
                            (label_3d - *anchor).length() < COINCIDENCE_POS_EPS
                                && (len - elen).abs() < COINCIDENCE_LEN_EPS
                        });
                        if already_covered_by_3d {
                            continue;
                        }
                    }

                    // Paritas 1.17: label boleh digeser pengguna (offset tersimpan di sketch).
                    let text_key = ducad_sketch::DimKey::Entity(id);
                    let text_off = if self.is_sketching {
                        self.sketch().dim_text_offset(&text_key)
                    } else {
                        DVec2::ZERO
                    };
                    let label_3d_shown = self.active_plane.to_world(mid + text_off, 0.0);
                    if let Some(pos_2d) = world_to_screen_pos(&self.camera, rect, label_3d_shown) {
                        if self.is_sketching {
                            let is_editing = self.editing_dimension_entity == Some(id);
                            let text = self.unit.format_precise(len);
                            self.paint_dim_leader(ui, rect, mid, text_off, pos_2d);
                            let resp = ui
                                .push_id(("ducad-dim-pill-line", id.data().as_ffi()), |ui| {
                                    CanvasHud::render_interactive_dimension_pill(
                                        ui, pos_2d, &text, is_editing,
                                    )
                                })
                                .inner;
                            self.handle_dim_text_drag(&resp, rect, text_key, mid);
                            if resp.tapped() && !is_editing {
                                self.editing_dimension_entity = Some(id);
                                self.editing_dimension_input =
                                    format!("{:.2}", self.unit.to_display_val(len));
                            }
                            if is_editing {
                                self.show_dimension_pill_edit_popup(ui, id, pos_2d, &mut commit);
                            }
                        } else {
                            let angle = self.screen_line_angle(rect, *start, *end);
                            CanvasHud::render_dimension_pill_aligned(
                                ui,
                                pos_2d,
                                angle,
                                &self.unit.format_precise(len),
                            );
                        }
                    }
                }
                // Di mode sketch, lingkaran sudah punya dimensi radius permanen
                // (`render_circle_radius_dimensions`) — jangan gambar pill R ganda.
                Entity::Circle { .. } if self.is_sketching => {}
                Entity::Circle { center, radius, .. } => {
                    let edge_pt = *center + DVec2::new(*radius, 0.0);
                    let label_3d = self.active_plane.to_world(edge_pt, 0.0);

                    if !self.is_sketching {
                        let already_covered_by_3d = shown_3d_edges.iter().any(|(anchor, _)| {
                            (label_3d - *anchor).length() < COINCIDENCE_POS_EPS
                        });
                        if already_covered_by_3d {
                            continue;
                        }
                    }

                    if let Some(pos_2d) = world_to_screen_pos(&self.camera, rect, label_3d) {
                        let text = format!("R {}", self.unit.format_precise(*radius));
                        if self.is_sketching {
                            let is_editing = self.editing_dimension_entity == Some(id);
                            let resp = ui
                                .push_id(("ducad-dim-pill-circle", id.data().as_ffi()), |ui| {
                                    CanvasHud::render_interactive_dimension_pill(
                                        ui, pos_2d, &text, is_editing,
                                    )
                                })
                                .inner;
                            if resp.tapped() && !is_editing {
                                self.editing_dimension_entity = Some(id);
                                self.editing_dimension_input =
                                    format!("{:.2}", self.unit.to_display_val(*radius));
                            }
                            if is_editing {
                                self.show_dimension_pill_edit_popup(ui, id, pos_2d, &mut commit);
                            }
                        } else {
                            CanvasHud::render_dimension_pill(ui, pos_2d, &text, false);
                        }
                    }
                }
                Entity::Arc {
                    center,
                    radius,
                    start_angle,
                    end_angle,
                    ..
                } => {
                    let mid_angle = (start_angle + end_angle) * 0.5;
                    let mid_pt =
                        *center + DVec2::new(radius * mid_angle.cos(), radius * mid_angle.sin());
                    let label_3d = self.active_plane.to_world(mid_pt, 0.0);

                    if !self.is_sketching {
                        let already_covered_by_3d = shown_3d_edges.iter().any(|(anchor, _)| {
                            (label_3d - *anchor).length() < COINCIDENCE_POS_EPS
                        });
                        if already_covered_by_3d {
                            continue;
                        }
                    }

                    if let Some(pos_2d) = world_to_screen_pos(&self.camera, rect, label_3d) {
                        let text = format!("R {}", self.unit.format_precise(*radius));
                        if self.is_sketching {
                            let is_editing = self.editing_dimension_entity == Some(id);
                            let resp = ui
                                .push_id(("ducad-dim-pill-arc", id.data().as_ffi()), |ui| {
                                    CanvasHud::render_interactive_dimension_pill(
                                        ui, pos_2d, &text, is_editing,
                                    )
                                })
                                .inner;
                            if resp.tapped() && !is_editing {
                                self.editing_dimension_entity = Some(id);
                                self.editing_dimension_input =
                                    format!("{:.2}", self.unit.to_display_val(*radius));
                            }
                            if is_editing {
                                self.show_dimension_pill_edit_popup(ui, id, pos_2d, &mut commit);
                            }
                        } else {
                            CanvasHud::render_dimension_pill(ui, pos_2d, &text, false);
                        }
                    }
                }
                Entity::Ellipse {
                    center,
                    radius_x,
                    radius_y,
                    ..
                } => {
                    let label_3d = self.active_plane.to_world(*center, 0.0);
                    if let Some(pos_2d) = world_to_screen_pos(&self.camera, rect, label_3d) {
                        let text = format!(
                            "Rx {} Ry {}",
                            self.unit.format_precise(*radius_x),
                            self.unit.format_precise(*radius_y)
                        );
                        CanvasHud::render_dimension_pill(ui, pos_2d, &text, false);
                    }
                }
                Entity::Spline { .. } | Entity::Path { .. } | Entity::Point { .. } => {}
            }
        }

        if let Some((id, new_value_mm)) = commit {
            self.commit_dimension_pill_edit(id, new_value_mm);
            self.editing_dimension_entity = None;
        }

        // 2b. Render dimensi constraint (misal Constraint::Distance pada titik/node path)
        let constraints = self.sketch().constraints.clone();
        let mut constraint_commit: Option<(usize, ducad_sketch::constraint::Constraint, Option<String>)> = None;

        let mut toggle_driven: Option<usize> = None;
        for (c_idx, c) in constraints.iter().enumerate() {
            if let ducad_sketch::constraint::Constraint::Distance { a, b, value, driven } = c {
                let pos_a = ducad_sketch::constraint::point_ref_position(self.sketch(), a);
                let pos_b = ducad_sketch::constraint::point_ref_position(self.sketch(), b);
                if let (Some(pa), Some(pb)) = (pos_a, pos_b) {
                    let mid = (pa + pb) * 0.5;
                    // Paritas 1.17: offset teks dimensi tersimpan di sketch.
                    let text_key = ducad_sketch::DimKey::Distance(*a, *b);
                    let text_off = self.sketch().dim_text_offset(&text_key);
                    let label_3d = self.active_plane.to_world(mid + text_off, 0.0);
                    if let Some(pos_2d) = world_to_screen_pos(&self.camera, rect, label_3d) {
                        // Paritas 1.16: dimensi driven menampilkan nilai terukur, dalam kurung.
                        let shown = if *driven { (pb - pa).length() } else { *value };
                        let text = crate::sketch_dims::dim_label(self.unit.format_precise(shown), *driven);
                        let is_editing = self.editing_constraint_idx == Some(c_idx);
                        self.paint_dim_leader(ui, rect, mid, text_off, pos_2d);
                        let resp = ui
                            .push_id(("ducad-dim-pill-constraint", c_idx), |ui| {
                                CanvasHud::render_interactive_dimension_pill(
                                    ui, pos_2d, &text, is_editing,
                                )
                            })
                            .inner;
                        self.handle_dim_text_drag(&resp, rect, text_key, mid);
                        let resp = resp.on_hover_text(ducad_i18n::t!("dim-pill-hint"));
                        if ducad_ui::alt_clicked(&resp) {
                            toggle_driven = Some(c_idx);
                        }
                        // Dimensi driven tidak bisa diketik nilainya.
                        if resp.tapped() && !is_editing && !*driven {
                            self.editing_constraint_idx = Some(c_idx);
                            self.editing_dimension_input =
                                format!("{:.2}", self.unit.to_display_val(*value));
                        }
                        if is_editing {
                            let popup_rect = egui::Rect::from_center_size(
                                pos_2d + egui::vec2(0.0, 28.0),
                                egui::vec2(100.0, 32.0),
                            );
                            self.ui_lock.hold_prompt();
                            egui::Area::new(egui::Id::unique(("ducad-constraint-dim-popup", c_idx)))
                                .fixed_pos(popup_rect.min)
                                .order(egui::Order::Foreground)
                                .show(ui.ctx(), |ui| {
                                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                                        let r = ui.text_edit_singleline(&mut self.editing_dimension_input);
                                        // Hanya minta fokus bila belum fokus: `request_focus()` tiap frame memaksa egui-winit
                                        // me-restart IME setiap frame (keyboard virtual iPad muncul-hilang berulang).
                                        // Dibaca SEBELUM meminta fokus: `request_focus()` menghapus tanda ini
                                        // sehingga klik di luar dulu tidak pernah menutup kotak.
                                        let closed_outside = r.lost_focus();
                                        if !r.has_focus() && !closed_outside {
                                            r.request_focus();
                                        }
                                        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                            self.editing_constraint_idx = None;
                                        } else if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                            // Angka/satuan, atau `$param` untuk mengikat
                                            // dimensi ke parameter dokumen (Step 2).
                                            match self.eval_dim_input(&self.editing_dimension_input) {
                                                Ok((new_val_mm, expr)) => {
                                                    constraint_commit = Some((
                                                        c_idx,
                                                        ducad_sketch::constraint::Constraint::Distance {
                                                            a: *a,
                                                            b: *b,
                                                            value: new_val_mm,
                                                            driven: false,
                                                        },
                                                        expr,
                                                    ));
                                                    self.editing_constraint_idx = None;
                                                    self.dimension_input_error = None;
                                                }
                                                Err(e) => self.dimension_input_error = Some(e),
                                            }
                                        } else if closed_outside {
                                            self.editing_constraint_idx = None;
                                        }
                                    });
                                });
                        }
                    }
                }
            }
        }

        if let Some((c_idx, new_c, expr)) = constraint_commit {
            self.update_dimension(c_idx, new_c, expr);
            self.editing_constraint_idx = None;
        }
        if let Some(c_idx) = toggle_driven {
            self.toggle_dimension_driven(c_idx);
        }

        // 3. Jika di mode sketch (`is_sketching`), render dimensi rusuk 3D yang TIDAK berhimpit dengan sketch

        if self.is_sketching {
            for (id, geo) in self.model.geometry.iter() {
                let visible = self.model.doc.bodies.get(id).is_some_and(|b| b.visible);
                if !visible {
                    continue;
                }
                for (mid, start, end, length) in &geo.edge_dims {
                    let world_pt = Vec3::new(mid.0 as f32, mid.1 as f32, mid.2 as f32);
                    let already_shown_by_sketch = line_anchors_2d.iter().any(|(anchor, len)| {
                        (world_pt - *anchor).length() < COINCIDENCE_POS_EPS
                            && (length - len).abs() < COINCIDENCE_LEN_EPS
                    });
                    if already_shown_by_sketch {
                        continue;
                    }
                    if let Some(pos_2d) = world_to_screen_pos(&self.camera, rect, world_pt) {
                        let start_pt = Vec3::new(start.0 as f32, start.1 as f32, start.2 as f32);
                        let end_pt = Vec3::new(end.0 as f32, end.1 as f32, end.2 as f32);
                        let angle = self.screen_angle_between_world_points(rect, start_pt, end_pt);
                        CanvasHud::render_dimension_pill_aligned(
                            ui,
                            pos_2d,
                            angle,
                            &self.unit.format_precise(*length),
                        );
                    }
                }
            }
        }
    }

    /// Render panel konfigurasi Mate di luar CentralPanel menggunakan `egui::Context` langsung.
    /// Harus dipanggil setelah CentralPanel selesai di-render agar tidak terblokir oleh
    /// `Sense::click_and_drag` pada area canvas viewport.
    pub fn show_mate_hud_ctx(&mut self, ctx: &egui::Context, screen_rect: egui::Rect) {
        if self.drawing_sheet_state.is_open {
            return;
        }
        let Some(mate_kind) = self.staged_mate_kind.clone() else {
            return;
        };

        let (name, is_dist, is_ang, is_conc) = match &mate_kind {
            ducad_core::MateKind::Concentric { .. } => (
                t!("assembly-mate-concentric"),
                false,
                false,
                true,
            ),
            ducad_core::MateKind::Coincident { .. } => (
                t!("assembly-mate-coincident"),
                false,
                false,
                false,
            ),
            ducad_core::MateKind::Distance { .. } => (
                t!("assembly-mate-distance"),
                true,
                false,
                false,
            ),
            ducad_core::MateKind::Angle { .. } => (
                t!("assembly-mate-angle"),
                false,
                true,
                false,
            ),
        };

        // Panggil langsung dengan ctx — tidak perlu wrapper Area tambahan.
        // render_header_hud_container_ctx sudah membuat Area-nya sendiri di Order::Foreground.
        if let Some(action) = CanvasHud::show_mate_config_panel_ctx(
            ctx,
            screen_rect,
            &name,
            &mut self.mate_offset_distance,
            &mut self.mate_angle_deg,
            &mut self.mate_flip_alignment,
            &mut self.mate_lock_rotation,
            is_dist,
            is_ang,
            is_conc,
        ) {
            match action {
                MateHudAction::SetOffset(d) => self.mate_offset_distance = d,
                MateHudAction::SetAngle(a) => self.mate_angle_deg = a,
                MateHudAction::ToggleFlip => {}
                MateHudAction::ToggleLockRotation => {}
                MateHudAction::Commit => {
                    match &mate_kind {
                        ducad_core::MateKind::Concentric { .. } => {
                            self.staged_mate_kind = Some(ducad_core::MateKind::Concentric {
                                aligned: !self.mate_flip_alignment,
                                lock_rotation: self.mate_lock_rotation,
                            });
                        }
                        ducad_core::MateKind::Coincident { .. } => {
                            self.staged_mate_kind =
                                Some(ducad_core::MateKind::Coincident {
                                    opposite_normal: !self.mate_flip_alignment,
                                });
                        }
                        ducad_core::MateKind::Distance { .. } => {
                            self.staged_mate_kind = Some(ducad_core::MateKind::Distance {
                                offset: self.mate_offset_distance,
                                opposite_normal: !self.mate_flip_alignment,
                            });
                        }
                        ducad_core::MateKind::Angle { .. } => {
                            self.staged_mate_kind = Some(ducad_core::MateKind::Angle {
                                angle_deg: self.mate_angle_deg,
                                opposite_normal: !self.mate_flip_alignment,
                            });
                        }
                    }
                    self.apply_staged_mate();
                }
                MateHudAction::Cancel => {
                    self.staged_mate_kind = None;
                    self.staged_mate_targets.clear();
                }
            }
        }


        // Keyboard shortcuts: Enter untuk commit, Escape untuk cancel
        if ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
            match &mate_kind {
                ducad_core::MateKind::Concentric { .. } => {
                    self.staged_mate_kind = Some(ducad_core::MateKind::Concentric {
                        aligned: !self.mate_flip_alignment,
                        lock_rotation: self.mate_lock_rotation,
                    });
                }
                ducad_core::MateKind::Coincident { .. } => {
                    self.staged_mate_kind = Some(ducad_core::MateKind::Coincident {
                        opposite_normal: !self.mate_flip_alignment,
                    });
                }
                ducad_core::MateKind::Distance { .. } => {
                    self.staged_mate_kind = Some(ducad_core::MateKind::Distance {
                        offset: self.mate_offset_distance,
                        opposite_normal: !self.mate_flip_alignment,
                    });
                }
                ducad_core::MateKind::Angle { .. } => {
                    self.staged_mate_kind = Some(ducad_core::MateKind::Angle {
                        angle_deg: self.mate_angle_deg,
                        opposite_normal: !self.mate_flip_alignment,
                    });
                }
            }
            self.apply_staged_mate();
        } else if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.staged_mate_kind = None;
            self.staged_mate_targets.clear();
        }
        if self.staged_mate_kind.is_some() {
            self.ui_lock.hold_prompt();
        }
    }

    /// Popup kotak angka presisi di bawah pill gizmo (extrude profil, tarik
    /// sisi, fillet/chamfer vertex/edge/sudut sketsa). Satu implementasi untuk
    /// semua gizmo agar perilakunya seragam: fokus otomatis, teks terseleksi
    /// penuh bila `select_all` (sekali), Enter = `Commit(nilai_tampilan)`,
    /// Esc = `Cancel`, klik di luar = `Dismiss` (popup tertutup, operasi tetap
    /// menunggu). Nilai dikembalikan dalam satuan tampilan; pemanggil yang
    /// mengubahnya ke mm internal.
    fn show_gizmo_value_popup(
        ui: &mut egui::Ui,
        id_salt: &'static str,
        pill_pos: egui::Pos2,
        input: &mut String,
        select_all: &mut bool,
        confirm: bool,
    ) -> GizmoPopupOutcome {
        let popup_rect = egui::Rect::from_center_size(
            pill_pos + egui::vec2(0.0, 28.0),
            egui::vec2(100.0, 32.0),
        );
        let mut outcome = GizmoPopupOutcome::Open;
        egui::Area::new(egui::Id::unique(id_salt))
            .fixed_pos(popup_rect.min)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    let output = egui::TextEdit::singleline(input)
                        .desired_width(84.0)
                        .show(ui);
                    let resp = output.response;
                    // Hanya minta fokus bila belum fokus: `request_focus()` tiap frame memaksa egui-winit
                    // me-restart IME setiap frame (keyboard virtual iPad muncul-hilang berulang).
                    if !resp.has_focus() {
                        resp.request_focus();
                    }
                    if *select_all {
                        *select_all = false;
                        let mut state = output.state;
                        let len = input.chars().count();
                        state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                            egui::text::CCursor::new(0),
                            egui::text::CCursor::new(len),
                        )));
                        state.store(ui.ctx(), resp.id);
                    }
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        outcome = GizmoPopupOutcome::Cancel;
                    } else if confirm || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        // `confirm`: centang diklik. Harus memakai angka yang
                        // terketik, sama seperti Enter.
                        outcome = match Self::parse_gizmo_input(input) {
                            Some(v) => GizmoPopupOutcome::Commit(v),
                            None => GizmoPopupOutcome::Invalid,
                        };
                    } else if resp.lost_focus() {
                        outcome = GizmoPopupOutcome::Dismiss;
                    }
                });
            });
        outcome
    }

    /// Terapkan radius/jarak yang diketik (satuan tampilan) pada vertex aktif.
    fn commit_typed_vertex_radius(&mut self, val: f64) {
        let mag = self.unit.to_internal_mm(val).abs();
        let signed_r = match self.round_gizmo_style {
            crate::types::RoundStyle::Chamfer => -mag,
            crate::types::RoundStyle::Fillet => mag,
        };
        self.vertex_gizmo_dimension_editing = false;
        if mag < Self::ROUND_SHARP_MM {
            self.clear_round_gizmo(RoundKind::Vertex);
        } else if self.update_round_preview_cache(RoundKind::Vertex, signed_r) {
            self.vertex_gizmo_radius = signed_r;
            self.commit_vertex_fillet();
        } else {
            self.model_status =
                Some("Radius itu tidak bisa diterapkan pada vertex ini".to_string());
        }
        self.filleting_vertex_from_gizmo = false;
    }

    /// Terapkan radius/jarak yang diketik (satuan tampilan) pada edge aktif.
    fn commit_typed_edge_radius(&mut self, val: f64) {
        let mag = self.unit.to_internal_mm(val).abs();
        let signed_r = match self.round_gizmo_style {
            crate::types::RoundStyle::Chamfer => -mag,
            crate::types::RoundStyle::Fillet => mag,
        };
        self.edge_gizmo_dimension_editing = false;
        if mag < Self::ROUND_SHARP_MM {
            self.clear_round_gizmo(RoundKind::Edge);
        } else if self.update_round_preview_cache(RoundKind::Edge, signed_r) {
            self.edge_gizmo_radius = signed_r;
            self.commit_edge_fillet_single();
        } else {
            self.model_status =
                Some("Radius itu tidak bisa diterapkan pada tepi ini".to_string());
        }
        self.filleting_edge_from_gizmo = false;
    }

    fn parse_gizmo_input(text: &str) -> Option<f64> {
        text.trim().replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite())
    }

    /// Bila pengguna mulai mengetik angka saat sebuah gizmo menunggu konfirmasi
    /// dan tidak ada widget yang fokus, kembalikan teks itu agar popup dibuka
    /// dengan karakter pertama sudah terisi (ketik langsung tanpa klik pill).
    fn typed_number_prefix(ui: &egui::Ui) -> Option<String> {
        if ui.ctx().memory(|m| m.focused().is_some()) {
            return None;
        }
        ui.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Text(t)
                    if !t.is_empty()
                        && t.chars().all(|c| c.is_ascii_digit() || c == '.' || c == '-' || c == ',') =>
                {
                    Some(t.clone())
                }
                _ => None,
            })
        })
    }

    pub fn dynamic_input_ui(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        raw_cursor: Option<DVec2>,
    ) {
        if self.drawing_sheet_state.is_open {
            return;
        }
        if !self.measurements.is_empty() {
            for m in &self.measurements {
                let Some(value) = m.inline_value(self.unit) else {
                    continue;
                };
                let pts = m.points();
                let (Some(&a), Some(&b)) = (pts.first(), pts.last()) else {
                    continue;
                };
                let mid = (a + b) * 0.5;
                let label_3d = self.active_plane.to_world(mid, 0.0);
                if let Some(pos_2d) = world_to_screen_pos(&self.camera, rect, label_3d) {
                    let angle = self.screen_line_angle(rect, a, b);
                    CanvasHud::render_dimension_pill_aligned(ui, pos_2d, angle, &value);
                }
            }
        }

        // Selama ada popup yang harus diselesaikan, pill/handle/gizmo lain di
        // kanvas redup dan tidak bisa diklik. Kotak angka sendiri adalah `Area`
        // terpisah sehingga tetap aktif.
        let others_locked = self.overlay_locked(false);
        let mut dims_ui = crate::ui_lock::overlay_layer(ui, "dims", others_locked);
        if self.show_all_dimensions {
            self.render_all_element_dimensions(&mut dims_ui, rect);
        }
        // Lingkaran: garis + ukuran radius selalu tampil saat sketching.
        self.render_circle_radius_dimensions(&mut dims_ui, rect);
        self.render_sketch_angle_dimension(&mut dims_ui, rect);
        self.paint_sim_overlay(ui, rect);
        self.paint_mass_marker(ui, rect);
        self.paint_loose_ends(ui, rect);
        self.paint_motion_trace(ui, rect);
        self.paint_inspect_overlay(ui, rect);
        self.paint_linked_entities(ui, rect);
        self.show_constraint_glyphs(&mut dims_ui, rect);
        self.paint_datum_labels(ui, rect);

        // Mate HUD sekarang di-render oleh show_mate_hud_ctx() di luar CentralPanel
        // agar klik tombol Apply tidak terblokir oleh Sense::click_and_drag canvas.

        if self.tool == ToolKind::Revolve {
            let is_staged = self.revolve_staged_axis.is_some();
            let has_selection = !self.selected.is_empty() || self.active_face.is_some();
            if let Some(action) = CanvasHud::render_revolve_animated_guide(
                ui,
                rect,
                self.pending_points.len(),
                has_selection,
                self.revolve_angle_setting,
                &mut self.revolve_dialog.angle_input,
                self.revolve_reverse,
                is_staged,
                ui.input(|i| i.time),
            ) {
                match action {
                    ducad_ui::RevolveHudAction::SetAngle(angle) => {
                        self.revolve_angle_setting = angle;
                        self.revolve_dialog.angle_deg = angle;
                    }
                    ducad_ui::RevolveHudAction::ToggleReverse => {
                        self.revolve_reverse = !self.revolve_reverse;
                    }
                    ducad_ui::RevolveHudAction::Commit => {
                        self.commit_staged_revolve();
                    }
                    ducad_ui::RevolveHudAction::Cancel => {
                        self.cancel_staged_revolve();
                    }
                }
            }

            if is_staged {
                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    self.commit_staged_revolve();
                } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.cancel_staged_revolve();
                }
            }
            if self.revolve_staged_axis.is_some() {
                self.ui_lock.hold_prompt();
            }
        } else if self.tool == ToolKind::Loft {
            let all_regions = ducad_sketch::region::find_closed_regions(self.sketch());
            let selected_regions: Vec<ducad_sketch::region::ClosedRegion> = all_regions
                .into_iter()
                .filter(|r| {
                    !r.entity_ids.is_empty()
                        && r.entity_ids.iter().all(|id| self.selected.contains(id))
                })
                .collect();
            let regions_count = selected_regions.len();
            let centroids_offset = if regions_count == 2 {
                Some((selected_regions[0].centroid - selected_regions[1].centroid).length())
            } else {
                None
            };
            let current_height = self.loft_height_input.trim().parse::<f64>().unwrap_or(20.0);
            let is_staged = self.loft_staged_body_id.is_some();

            if let Some(action) = CanvasHud::render_loft_top_bar_hud(
                ui,
                rect,
                regions_count,
                current_height,
                &mut self.loft_height_input,
                centroids_offset,
                self.loft_alignment_dismissed,
                self.loft_is_flipped,
                is_staged,
            ) {
                match action {
                    ducad_ui::LoftHudAction::SetHeight(h) => {
                        self.loft_height_input = format!("{:.1}", h);
                        if self.loft_staged_body_id.is_some() && regions_count == 2 {
                            self.update_staged_loft(&selected_regions);
                        }
                    }
                    ducad_ui::LoftHudAction::AlignCentroids => {
                        if regions_count == 2 {
                            let c1 = selected_regions[0].centroid;
                            let c2 = selected_regions[1].centroid;
                            let delta = c1 - c2;
                            let ids: Vec<ducad_sketch::EntityId> =
                                selected_regions[1].entity_ids.iter().copied().collect();
                            self.execute_sketch_command(Box::new(
                                ducad_sketch::TranslateEntities::new(
                                    "Satukan Titik Tengah Loft",
                                    ids,
                                    delta,
                                ),
                            ));
                            self.loft_alignment_dismissed = false;

                            let new_all = ducad_sketch::region::find_closed_regions(self.sketch());
                            let new_regions: Vec<ducad_sketch::region::ClosedRegion> = new_all
                                .into_iter()
                                .filter(|r| {
                                    !r.entity_ids.is_empty()
                                        && r.entity_ids.iter().all(|id| self.selected.contains(id))
                                })
                                .collect();
                            if self.loft_staged_body_id.is_some() && new_regions.len() == 2 {
                                self.update_staged_loft(&new_regions);
                            }
                        }
                    }
                    ducad_ui::LoftHudAction::DismissAlignmentDialog => {
                        self.loft_alignment_dismissed = true;
                    }
                    ducad_ui::LoftHudAction::ToggleFlip => {
                        self.loft_is_flipped = !self.loft_is_flipped;
                        if regions_count == 2 {
                            self.update_staged_loft(&selected_regions);
                        }
                    }
                    ducad_ui::LoftHudAction::Commit => {
                        if is_staged {
                            self.commit_staged_loft(&selected_regions);
                        } else if regions_count == 2 {
                            self.update_staged_loft(&selected_regions);
                            self.model_status = Some("✔ Loft 3D terbentuk — Anda bisa ubah tinggi, klik flip, atau tekan Selesai".to_string());
                        }
                    }
                    ducad_ui::LoftHudAction::Cancel => {
                        self.cancel_staged_loft();
                    }
                }
            }

            if regions_count == 2 {
                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    if is_staged {
                        self.commit_staged_loft(&selected_regions);
                    } else {
                        self.update_staged_loft(&selected_regions);
                        self.model_status = Some("✔ Loft 3D terbentuk — Anda bisa ubah tinggi, klik flip, atau tekan Selesai".to_string());
                    }
                } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.cancel_staged_loft();
                }
            }
            if self.loft_staged_body_id.is_some() {
                self.ui_lock.hold_prompt();
            }

            ToolGuides::render_tool_guide(
                ui,
                rect,
                self.tool.to_toolbar_tool(),
                self.pending_points.len(),
                !self.selected.is_empty(),
                ui.input(|i| i.time),
            );
        } else if self.tool == ToolKind::Shell {
            // Siap dieksekusi bila ada sisi yang diklik ATAU persis satu body
            // terpilih (sisi dibuka lewat tombol arah HUD).
            let faces_count = if self.selected_faces.is_empty() {
                usize::from(self.active_face.is_some())
            } else {
                self.selected_faces.len()
            };
            let has_target = faces_count > 0 || self.selected_bodies.len() == 1;
            let current_thickness = self.shell_thickness_input.trim().parse::<f64>().unwrap_or(2.0);

            if let Some(action) = CanvasHud::render_shell_top_bar_hud(
                ui,
                rect,
                has_target,
                faces_count,
                self.shell_direction,
                current_thickness,
                &mut self.shell_thickness_input,
                &mut self.shell_depth_input,
            ) {
                match action {
                    ducad_ui::ShellHudAction::SetThickness(t) => {
                        self.shell_thickness_input = format!("{:.1}", t);
                    }
                    ducad_ui::ShellHudAction::SetDirection(dir) => {
                        self.shell_direction = dir;
                    }
                    ducad_ui::ShellHudAction::ToggleVariableMode => {
                        self.shell_is_variable_mode = !self.shell_is_variable_mode;
                    }
                    ducad_ui::ShellHudAction::Commit => self.commit_shell(),
                    ducad_ui::ShellHudAction::Cancel => {
                        self.set_tool(ToolKind::Select);
                    }
                }
            }

            let typing = ui.ctx().memory(|m| m.focused().is_some());
            if has_target && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                self.commit_shell();
            } else if !typing && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.set_tool(ToolKind::Select);
            }
        } else if self.tool == ToolKind::Rib {
            let has_target = !self.selected_bodies.is_empty() || self.active_face.is_some() || !self.selected.is_empty();

            if let Some(action) = CanvasHud::render_rib_top_bar_hud(
                ui,
                rect,
                has_target,
                &mut self.rib_angle_input,
                &mut self.rib_thickness_input,
                &mut self.rib_depth_input,
                &mut self.rib_draft_input,
            ) {
                match action {
                    ducad_ui::RibHudAction::SetThickness(t) => {
                        self.rib_thickness_input = format!("{:.1}", t);
                    }
                    ducad_ui::RibHudAction::SetDepth(d) => {
                        self.rib_depth_input = format!("{:.1}", d);
                    }
                    ducad_ui::RibHudAction::SetDraftAngle(a) => {
                        self.rib_draft_input = format!("{:.1}", a);
                    }
                    ducad_ui::RibHudAction::SetAngle(a) => {
                        self.rib_angle_input = format!("{:.1}", a);
                    }
                    ducad_ui::RibHudAction::Commit => {
                        self.apply_rib_to_body();
                    }
                    ducad_ui::RibHudAction::Cancel => {
                        self.set_tool(ToolKind::Select);
                    }
                }
            }

            if has_target {
                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    self.apply_rib_to_body();
                } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.set_tool(ToolKind::Select);
                }
            } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.set_tool(ToolKind::Select);
            }
        } else if self.tool == ToolKind::DraftAngle {
            let selected_count = if !self.selected_faces.is_empty() {
                self.selected_faces.len()
            } else if self.active_face.is_some() {
                1
            } else {
                0
            };
            let current_angle = self.draft_angle_input.trim().parse::<f64>().unwrap_or(3.0);

            if let Some(action) = CanvasHud::render_draft_top_bar_hud(
                ui,
                rect,
                selected_count,
                current_angle,
                &mut self.draft_angle_input,
                &mut self.draft_pull_dir,
            ) {
                match action {
                    ducad_ui::DraftHudAction::SetAngle(a) => {
                        self.draft_angle_input = format!("{:.1}", a);
                    }
                    ducad_ui::DraftHudAction::SetPullDir(dir) => {
                        self.draft_pull_dir = dir;
                    }
                    ducad_ui::DraftHudAction::Commit => {
                        let (px, py, pz) = self.draft_pull_dir.to_vec();
                        self.apply_draft_angle(current_angle, (px, py, pz));
                    }
                    ducad_ui::DraftHudAction::Cancel => {
                        self.set_tool(ToolKind::Select);
                    }
                }
            }

            if selected_count > 0 {
                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    let (px, py, pz) = self.draft_pull_dir.to_vec();
                    self.apply_draft_angle(current_angle, (px, py, pz));
                } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.set_tool(ToolKind::Select);
                }
            }
        } else if self.tool == ToolKind::SplitBody {
            let has_target_body = !self.selected_bodies.is_empty() || self.active_face.is_some();
            let current_offset = self.split_offset_input.trim().parse::<f64>().unwrap_or(0.0);

            if let Some(action) = CanvasHud::render_split_top_bar_hud(
                ui,
                rect,
                has_target_body,
                &mut self.split_mode,
                &mut self.split_plane,
                current_offset,
                &mut self.split_offset_input,
            ) {
                match action {
                    ducad_ui::SplitHudAction::SetMode(m) => {
                        self.split_mode = m;
                    }
                    ducad_ui::SplitHudAction::SetPlane(pln) => {
                        self.split_plane = pln;
                    }
                    ducad_ui::SplitHudAction::SetOffset(off) => {
                        self.split_offset_input = format!("{:.1}", off);
                    }
                    ducad_ui::SplitHudAction::Commit => {
                        self.apply_split(self.split_mode, self.split_plane, current_offset);
                    }
                    ducad_ui::SplitHudAction::Cancel => {
                        self.set_tool(ToolKind::Select);
                    }
                }
            }

            if has_target_body {
                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    self.apply_split(self.split_mode, self.split_plane, current_offset);
                } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.set_tool(ToolKind::Select);
                }
            } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.set_tool(ToolKind::Select);
            }

            // Visual 3D Preview Bidang Pemotong (Cutting Plane)
            let target_body_id = self.selected_bodies.iter().next().copied()
                .or_else(|| self.active_face.as_ref().map(|(id, _, _)| *id));

            if let Some(target_id) = target_body_id {
                if let Some(geo) = self.model.geometry.get(target_id) {
                    let center = geo.mesh.center();
                    let (min, max) = geo.mesh.bounding_box().unwrap_or(([-30.0, -30.0, -30.0], [30.0, 30.0, 30.0]));
                    let span_x = (max[0] - min[0]).abs().max(40.0) * 0.75;
                    let span_y = (max[1] - min[1]).abs().max(40.0) * 0.75;
                    let span_z = (max[2] - min[2]).abs().max(40.0) * 0.75;
                    let span = span_x.max(span_y).max(span_z);

                    let off = current_offset as f32;
                    let (corners_3d, plane_center_3d) = match self.split_plane {
                        ducad_ui::SplitPlaneKind::XY => {
                            let z = center[2] + off;
                            let p1 = glam::vec3(center[0] - span, center[1] - span, z);
                            let p2 = glam::vec3(center[0] + span, center[1] - span, z);
                            let p3 = glam::vec3(center[0] + span, center[1] + span, z);
                            let p4 = glam::vec3(center[0] - span, center[1] + span, z);
                            ([p1, p2, p3, p4], glam::vec3(center[0], center[1], z))
                        }
                        ducad_ui::SplitPlaneKind::XZ => {
                            let y = center[1] + off;
                            let p1 = glam::vec3(center[0] - span, y, center[2] - span);
                            let p2 = glam::vec3(center[0] + span, y, center[2] - span);
                            let p3 = glam::vec3(center[0] + span, y, center[2] + span);
                            let p4 = glam::vec3(center[0] - span, y, center[2] + span);
                            ([p1, p2, p3, p4], glam::vec3(center[0], y, center[2]))
                        }
                        ducad_ui::SplitPlaneKind::YZ => {
                            let x = center[0] + off;
                            let p1 = glam::vec3(x, center[1] - span, center[2] - span);
                            let p2 = glam::vec3(x, center[1] + span, center[2] - span);
                            let p3 = glam::vec3(x, center[1] + span, center[2] + span);
                            let p4 = glam::vec3(x, center[1] - span, center[2] + span);
                            ([p1, p2, p3, p4], glam::vec3(x, center[1], center[2]))
                        }
                        ducad_ui::SplitPlaneKind::PickedFace => {
                            let normal = if let Some((_, _, hit)) = &self.active_face {
                                glam::vec3(hit.normal.0 as f32, hit.normal.1 as f32, hit.normal.2 as f32).normalize()
                            } else {
                                glam::vec3(0.0, 0.0, 1.0)
                            };
                            let c_pos = glam::vec3(center[0], center[1], center[2]) + normal * off;
                            let up = if normal.z.abs() < 0.9 { glam::Vec3::Z } else { glam::Vec3::Y };
                            let u_axis = normal.cross(up).normalize() * span;
                            let v_axis = normal.cross(u_axis).normalize() * span;
                            let p1 = c_pos - u_axis - v_axis;
                            let p2 = c_pos + u_axis - v_axis;
                            let p3 = c_pos + u_axis + v_axis;
                            let p4 = c_pos - u_axis + v_axis;
                            ([p1, p2, p3, p4], c_pos)
                        }
                    };

                    let s1 = world_to_screen_pos(&self.camera, rect, corners_3d[0]);
                    let s2 = world_to_screen_pos(&self.camera, rect, corners_3d[1]);
                    let s3 = world_to_screen_pos(&self.camera, rect, corners_3d[2]);
                    let s4 = world_to_screen_pos(&self.camera, rect, corners_3d[3]);

                    if let (Some(p1), Some(p2), Some(p3), Some(p4)) = (s1, s2, s3, s4) {
                        let painter = ui.painter();
                        let poly = vec![p1, p2, p3, p4];
                        painter.add(egui::Shape::convex_polygon(
                            poly,
                            egui::Color32::from_rgba_premultiplied(0, 140, 255, 45),
                            egui::Stroke::new(1.8, egui::Color32::from_rgb(0, 160, 255)),
                        ));

                        // Diagonal cross grid
                        painter.line_segment([p1, p3], egui::Stroke::new(0.8, egui::Color32::from_rgba_premultiplied(0, 160, 255, 80)));
                        painter.line_segment([p2, p4], egui::Stroke::new(0.8, egui::Color32::from_rgba_premultiplied(0, 160, 255, 80)));

                        if let Some(s_center) = world_to_screen_pos(&self.camera, rect, plane_center_3d) {
                            let action_name = match self.split_mode {
                                ducad_ui::SplitMode::SplitBody => ducad_i18n::t!("popup-split-apply"),
                                ducad_ui::SplitMode::SplitFace => ducad_i18n::t!("popup-split-apply-face"),
                            };
                            let label = format!("✂ {} ({:+0.1} mm)", action_name, current_offset);
                            let gal = painter.layout_no_wrap(
                                label,
                                egui::FontId::proportional(11.0),
                                egui::Color32::WHITE,
                            );
                            let bg_r = egui::Rect::from_center_size(s_center, gal.size() + egui::vec2(12.0, 6.0));
                            painter.rect_filled(bg_r, 4.0, egui::Color32::from_rgba_premultiplied(10, 20, 35, 230));
                            painter.rect_stroke(bg_r, 4.0, egui::Stroke::new(1.0, egui::Color32::from_rgb(0, 160, 255)), egui::StrokeKind::Inside);
                            painter.galley(bg_r.min + egui::vec2(6.0, 3.0), gal, egui::Color32::WHITE);
                        }
                    }
                }
            }
        } else if self.tool == ToolKind::DatumPlane && self.datums.kind != ducad_ui::DatumKind::Plane {
            // Sumbu / titik datum (Paritas 1.2/1.3).
            self.show_datum_ref_hud(ui, rect);
        } else if self.tool == ToolKind::DatumPlane {
            let offset_val = self.datum_offset_input.trim().parse::<f64>().unwrap_or(20.0);
            let angle_val = self.datum_angle_input.trim().parse::<f64>().unwrap_or(45.0);
            let plane_names: Vec<(usize, String)> = self.all_planes().into_iter().map(|(i, _, n)| (i, n)).collect();
            let points_count = self.datum_selected_points.len();
            let has_edge = !self.selected_edges.is_empty();
            let has_face = self.active_face.is_some();
            let (pick_status, picks_ready) = self.datum_pick_status();
            let picks = ducad_ui::DatumPlanePicks {
                status: &pick_status,
                ready: picks_ready,
                has_picks: !self.datums.picks.is_empty(),
            };

            if let Some(action) = CanvasHud::render_datum_plane_hud(
                ui,
                rect,
                &mut self.datum_mode,
                &mut self.datum_base_plane_idx,
                &plane_names,
                offset_val,
                &mut self.datum_offset_input,
                angle_val,
                &mut self.datum_angle_input,
                self.datum_flip,
                points_count,
                has_edge,
                has_face,
                &picks,
                &mut self.datums.fraction_input,
            ) {
                match action {
                    ducad_ui::DatumPlaneHudAction::SetMode(m) => {
                        self.datum_mode = m;
                        self.datums.picks.clear();
                    }
                    ducad_ui::DatumPlaneHudAction::SwitchKind(k) => {
                        self.datums.kind = k;
                        self.datums.picks.clear();
                    }
                    ducad_ui::DatumPlaneHudAction::AddPlane(idx) => {
                        self.datum_add_plane_pick(idx);
                    }
                    ducad_ui::DatumPlaneHudAction::SetFraction(f) => {
                        self.datums.fraction_input = format!("{f}");
                    }
                    ducad_ui::DatumPlaneHudAction::SetBasePlane(idx) => {
                        self.datum_base_plane_idx = idx;
                    }
                    ducad_ui::DatumPlaneHudAction::SetOffset(off) => {
                        self.datum_offset_input = format!("{:.1}", off);
                    }
                    ducad_ui::DatumPlaneHudAction::SetAngle(ang) => {
                        self.datum_angle_input = format!("{:.1}", ang);
                    }
                    ducad_ui::DatumPlaneHudAction::ToggleFlip => {
                        self.datum_flip = !self.datum_flip;
                    }
                    ducad_ui::DatumPlaneHudAction::ClearPoints => {
                        self.datum_selected_points.clear();
                        self.datums.picks.clear();
                    }
                    ducad_ui::DatumPlaneHudAction::Commit => {
                        self.apply_create_datum_plane();
                    }
                    ducad_ui::DatumPlaneHudAction::Cancel => {
                        self.set_tool(ToolKind::Select);
                    }
                }
            }

            if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                self.apply_create_datum_plane();
            } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.set_tool(ToolKind::Select);
            }

            // Visual 3D Preview of candidate plane
            let candidate_plane: Option<SketchPlane> = match self.datum_mode {
                ducad_ui::DatumPlaneMode::Offset => {
                    let dist = if self.datum_flip { -offset_val } else { offset_val } as f32;
                    if let Some((_, _, hit)) = &self.active_face {
                        let origin = glam::vec3(hit.hit_point.0 as f32, hit.hit_point.1 as f32, hit.hit_point.2 as f32);
                        let norm = glam::vec3(hit.normal.0 as f32, hit.normal.1 as f32, hit.normal.2 as f32);
                        Some(SketchPlane::from_face_offset(origin, norm, dist))
                    } else {
                        let base = self.plane_for_index(self.datum_base_plane_idx);
                        Some(base.offset(dist))
                    }
                }
                ducad_ui::DatumPlaneMode::Angled => {
                    let ang = if self.datum_flip { -angle_val } else { angle_val } as f32;
                    if let Some(edge) = self.selected_edges.first() {
                        let p1 = edge.polyline.first().map(|&(x, y, z)| glam::vec3(x as f32, y as f32, z as f32)).unwrap_or(glam::Vec3::ZERO);
                        let p2 = edge.polyline.last().map(|&(x, y, z)| glam::vec3(x as f32, y as f32, z as f32)).unwrap_or(glam::Vec3::new(50.0, 0.0, 0.0));
                        let ref_norm = glam::Vec3::Z;
                        Some(SketchPlane::from_angle_and_edge(p1, p2, ref_norm, ang))
                    } else {
                        Some(SketchPlane::from_angle_and_edge(glam::Vec3::ZERO, glam::Vec3::new(50.0, 0.0, 0.0), glam::Vec3::Z, ang))
                    }
                }
                ducad_ui::DatumPlaneMode::ThreePoints => {
                    if self.datum_selected_points.len() >= 3 {
                        SketchPlane::from_3_points(
                            self.datum_selected_points[0],
                            self.datum_selected_points[1],
                            self.datum_selected_points[2],
                        )
                    } else {
                        None
                    }
                }
                // Mode Paritas 1.4: pratinjau dari pilihan geometri.
                _ => self.datum_pick_plane_preview(),
            };

            if self.datum_mode == ducad_ui::DatumPlaneMode::ThreePoints {
                let painter = ui.painter();
                let mut screen_pts = Vec::new();
                for (i, pt) in self.datum_selected_points.iter().enumerate() {
                    if let Some(sp) = crate::viewport::world_to_screen_pos(&self.camera, rect, *pt) {
                        screen_pts.push(sp);
                        // Glowing outer pin
                        painter.circle_stroke(sp, 11.0, egui::Stroke::new(2.5, egui::Color32::from_rgb(0, 180, 255)));
                        painter.circle_filled(sp, 8.5, egui::Color32::from_rgb(15, 25, 45));
                        let label = format!("P{}", i + 1);
                        let gal = painter.layout_no_wrap(label, egui::FontId::proportional(11.0), egui::Color32::WHITE);
                        painter.galley(sp - gal.size() * 0.5, gal, egui::Color32::WHITE);
                    }
                }
                if screen_pts.len() >= 2 {
                    for w in screen_pts.windows(2) {
                        painter.line_segment([w[0], w[1]], egui::Stroke::new(2.0, egui::Color32::from_rgba_unmultiplied(0, 200, 255, 200)));
                    }
                    if screen_pts.len() == 3 {
                        painter.line_segment([screen_pts[2], screen_pts[0]], egui::Stroke::new(2.0, egui::Color32::from_rgba_unmultiplied(0, 200, 255, 200)));
                    }
                }
            }

            if let Some(plane) = candidate_plane {
                let half_extent = ducad_render::grid::INACTIVE_PLANE_HALF_EXTENT;
                let c_top_left = plane.to_world(glam::DVec2::new(-half_extent as f64, -half_extent as f64), 0.0);
                let c_top_right = plane.to_world(glam::DVec2::new(half_extent as f64, -half_extent as f64), 0.0);
                let c_bot_right = plane.to_world(glam::DVec2::new(half_extent as f64, half_extent as f64), 0.0);
                let c_bot_left = plane.to_world(glam::DVec2::new(-half_extent as f64, half_extent as f64), 0.0);

                let scr1 = crate::viewport::world_to_screen_pos(&self.camera, rect, c_top_left);
                let scr2 = crate::viewport::world_to_screen_pos(&self.camera, rect, c_top_right);
                let scr3 = crate::viewport::world_to_screen_pos(&self.camera, rect, c_bot_right);
                let scr4 = crate::viewport::world_to_screen_pos(&self.camera, rect, c_bot_left);

                if let (Some(s1), Some(s2), Some(s3), Some(s4)) = (scr1, scr2, scr3, scr4) {
                    let painter = ui.painter();
                    // Semi-transparent quad fill
                    painter.add(egui::Shape::convex_polygon(
                        vec![s1, s2, s3, s4],
                        egui::Color32::from_rgba_unmultiplied(0, 180, 255, 35),
                        egui::Stroke::new(1.5, egui::Color32::from_rgb(0, 200, 255)),
                    ));

                    // Label badge interaktif dengan dukungan drag
                    let center_pos = egui::pos2((s1.x + s2.x + s3.x + s4.x) * 0.25, (s1.y + s2.y + s3.y + s4.y) * 0.25);
                    // Teks polos tanpa glyph Unicode (aturan ikon global).
                    let label_text = match self.datum_mode {
                        ducad_ui::DatumPlaneMode::Offset => {
                            t!("datum-preview-offset", value = format!("{offset_val:+0.1}"))
                        }
                        ducad_ui::DatumPlaneMode::Angled => {
                            t!("datum-preview-angled", value = format!("{angle_val:0.1}"))
                        }
                        m => t!("datum-preview-mode", mode = m.label()),
                    };
                    let gal = painter.layout_no_wrap(label_text, egui::FontId::proportional(11.0), egui::Color32::WHITE);
                    let bg_r = egui::Rect::from_center_size(center_pos, gal.size() + egui::vec2(14.0, 8.0));
                    painter.rect_filled(bg_r, 4.0, egui::Color32::from_rgba_unmultiplied(15, 25, 40, 230));
                    painter.rect_stroke(bg_r, 4.0, egui::Stroke::new(1.0, egui::Color32::from_rgb(0, 180, 255)), egui::StrokeKind::Inside);
                    painter.galley(bg_r.min + egui::vec2(7.0, 4.0), gal, egui::Color32::WHITE);

                    // Dukungan Drag Langsung pada Viewport
                    if self.datum_mode == ducad_ui::DatumPlaneMode::Offset {
                        let handle_id = egui::Id::unique("datum_offset_viewport_drag");
                        let handle_resp = ui.interact(bg_r, handle_id, egui::Sense::drag());
                        if handle_resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
                        }
                        if handle_resp.dragged() {
                            let delta = -handle_resp.drag_delta().y as f64 * 0.3;
                            let mut cur = self.datum_offset_input.trim().parse::<f64>().unwrap_or(20.0);
                            cur = (cur + delta).clamp(-500.0, 500.0);
                            self.datum_offset_input = format!("{:.1}", cur);
                        }
                    } else if self.datum_mode == ducad_ui::DatumPlaneMode::Angled {
                        let handle_id = egui::Id::unique("datum_angle_viewport_drag");
                        let handle_resp = ui.interact(bg_r, handle_id, egui::Sense::drag());
                        if handle_resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
                        }
                        if handle_resp.dragged() {
                            let delta = -handle_resp.drag_delta().y as f64 * 0.5;
                            let mut cur = self.datum_angle_input.trim().parse::<f64>().unwrap_or(45.0);
                            cur = (cur + delta).clamp(-360.0, 360.0);
                            self.datum_angle_input = format!("{:.1}", cur);
                        }
                    }
                }
            }

            ToolGuides::render_datum_plane_guide(
                ui,
                rect,
                self.datum_mode,
                self.datum_selected_points.len(),
                self.active_face.is_some() || !self.selected_edges.is_empty(),
                ui.input(|i| i.time),
            );
        } else if self.tool == ToolKind::Boolean {
            let selected_count = self.selected_bodies.len();

            if let Some(action) = CanvasHud::render_boolean_top_bar_hud(
                ui,
                rect,
                selected_count,
                self.boolean_op,
            ) {
                match action {
                    ducad_ui::BooleanHudAction::SelectOp(op) => {
                        self.boolean_op = op;
                    }
                    ducad_ui::BooleanHudAction::Commit => {
                        self.apply_current_boolean_op();
                    }
                    ducad_ui::BooleanHudAction::Cancel => {
                        self.set_tool(ToolKind::Select);
                    }
                }
            }

            if selected_count >= 2 {
                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    self.apply_current_boolean_op();
                } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.set_tool(ToolKind::Select);
                }
            } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.set_tool(ToolKind::Select);
            }
        } else if self.tool == ToolKind::Pattern {
            let is_3d = !self.is_sketching;
            let has_selection = if is_3d {
                !self.selected_bodies.is_empty()
            } else {
                !self.selected.is_empty()
            };

            if let Some(action) = CanvasHud::render_pattern_top_bar_hud(
                ui,
                rect,
                is_3d,
                has_selection,
                &mut self.pattern_kind,
                &mut self.pattern_count_x,
                &mut self.pattern_pitch_x,
                &mut self.pattern_count_y,
                &mut self.pattern_pitch_y,
                &mut self.pattern_count_z,
                &mut self.pattern_pitch_z,
                &mut self.pattern_circ_count,
                &mut self.pattern_circ_angle_deg,
                &mut self.pattern_circ_radius,
                &mut self.pattern_circ_axis,
            ) {
                match action {
                    ducad_ui::PatternHudAction::SetKind(k) => {
                        self.pattern_kind = k;
                    }
                    ducad_ui::PatternHudAction::SetAxis(ax) => {
                        self.pattern_circ_axis = ax;
                    }
                    ducad_ui::PatternHudAction::Commit => {
                        if is_3d {
                            self.apply_pattern_3d();
                        } else {
                            self.apply_pattern_2d();
                        }
                    }
                    ducad_ui::PatternHudAction::Cancel => {
                        self.set_tool(ToolKind::Select);
                    }
                }
            }

            if has_selection {
                let mut layer = crate::ui_lock::overlay_layer(ui, "pattern", others_locked);
                let ui = &mut layer;
                // Compute Centroid
                let centroid_3d = if is_3d {
                    let mut sum_c = Vec3::ZERO;
                    let mut count = 0;
                    for &bid in &self.selected_bodies {
                        if let Some(geo) = self.model.geometry.get(bid) {
                            let c = geo.mesh.center();
                            sum_c += Vec3::new(c[0], c[1], c[2]);
                            count += 1;
                        }
                    }
                    if count > 0 { sum_c / (count as f32) } else { Vec3::ZERO }
                } else {
                    let entities: Vec<ducad_sketch::Entity> = self
                        .selected
                        .iter()
                        .filter_map(|id| self.sketch().entities.get(*id).cloned())
                        .collect();
                    let c2d = ducad_sketch::compute_entities_centroid(&entities).unwrap_or(glam::DVec2::ZERO);
                    self.active_plane.to_world(c2d, 0.0)
                };

                match self.pattern_kind {
                    ducad_ui::PatternKind::Linear => {
                        // 1. AXIS X HANDLE & STEPPER
                        let dir_x = if is_3d { Vec3::X } else { self.active_plane.u_axis };
                        let handle_x_3d = centroid_3d + dir_x * (self.pattern_pitch_x as f32);
                        if let Some(handle_x_2d) = world_to_screen_pos(&self.camera, rect, handle_x_3d) {
                            let (_, arrow_vec_opt) = self.project_screen_drag_to_world_axis(rect, centroid_3d, dir_x, egui::Vec2::ZERO);
                            let resp_x = CanvasHud::render_draggable_double_arrow_handle(ui, "pattern-pitch-x", handle_x_2d, false, arrow_vec_opt);
                            if resp_x.dragged() {
                                let (delta_mm, _) = self.project_screen_drag_to_world_axis(rect, centroid_3d, dir_x, resp_x.drag_delta());
                                self.pattern_pitch_x = (self.pattern_pitch_x + delta_mm).max(1.0);
                                self.pattern_dimension_edit_input = format!("{:.1}", self.unit.to_display_val(self.pattern_pitch_x));
                            }

                            // Stepper X (Atas)
                            let (_, new_cx) = CanvasHud::render_stepper_pill(ui, handle_x_2d + egui::vec2(0.0, -32.0), "X Qty", self.pattern_count_x, 1, 50);
                            if let Some(val) = new_cx {
                                self.pattern_count_x = val;
                            }

                            // Distance Pill X (Bawah)
                            let pill_pos_x = handle_x_2d + egui::vec2(0.0, 32.0);
                            let pill_resp_x = CanvasHud::render_interactive_dimension_pill(
                                ui,
                                pill_pos_x,
                                &format!("X: {}", self.unit.format(self.pattern_pitch_x)),
                                self.pattern_dimension_editing_x,
                            );
                            if pill_resp_x.tapped() {
                                self.pattern_dimension_editing_x = !self.pattern_dimension_editing_x;
                                self.pattern_dimension_editing_y = false;
                                self.pattern_dimension_editing_z = false;
                                self.pattern_dimension_editing_angle = false;
                                self.pattern_dimension_editing_radius = false;
                                self.pattern_dimension_edit_input = format!("{:.1}", self.unit.to_display_val(self.pattern_pitch_x));
                            }
                            if self.pattern_dimension_editing_x {
                                let popup_rect = egui::Rect::from_center_size(pill_pos_x + egui::vec2(0.0, 28.0), egui::vec2(100.0, 32.0));
                                self.ui_lock.hold_prompt();
                                egui::Area::new(egui::Id::unique("ducad-pattern-edit-popup-x"))
                                    .fixed_pos(popup_rect.min)
                                    .order(egui::Order::Foreground)
                                    .show(ui.ctx(), |ui| {
                                        egui::Frame::popup(ui.style()).show(ui, |ui| {
                                            let resp = ui.text_edit_singleline(&mut self.pattern_dimension_edit_input);
                                            // Hanya minta fokus bila belum fokus: `request_focus()` tiap frame memaksa egui-winit
                                            // me-restart IME setiap frame (keyboard virtual iPad muncul-hilang berulang).
                                            // Dibaca SEBELUM meminta fokus: `request_focus()` menghapus tanda ini
                                            // sehingga klik di luar dulu tidak pernah menutup kotak.
                                            let closed_outside = resp.lost_focus();
                                            if !resp.has_focus() && !closed_outside {
                                                resp.request_focus();
                                            }
                                            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                                self.pattern_dimension_editing_x = false;
                                            } else if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                                if let Ok(val) = self.pattern_dimension_edit_input.trim().parse::<f64>() {
                                                    self.pattern_pitch_x = self.unit.to_internal_mm(val).max(1.0);
                                                }
                                                self.pattern_dimension_editing_x = false;
                                            } else if closed_outside {
                                                self.pattern_dimension_editing_x = false;
                                            }
                                        });
                                    });
                            }
                        }

                        // 2. AXIS Y HANDLE & STEPPER
                        let dir_y = if is_3d { Vec3::Y } else { self.active_plane.v_axis };
                        let handle_y_3d = centroid_3d + dir_y * (self.pattern_pitch_y as f32);
                        if let Some(handle_y_2d) = world_to_screen_pos(&self.camera, rect, handle_y_3d) {
                            let (_, arrow_vec_opt) = self.project_screen_drag_to_world_axis(rect, centroid_3d, dir_y, egui::Vec2::ZERO);
                            let resp_y = CanvasHud::render_draggable_double_arrow_handle(ui, "pattern-pitch-y", handle_y_2d, false, arrow_vec_opt);
                            if resp_y.dragged() {
                                let (delta_mm, _) = self.project_screen_drag_to_world_axis(rect, centroid_3d, dir_y, resp_y.drag_delta());
                                self.pattern_pitch_y = (self.pattern_pitch_y + delta_mm).max(1.0);
                                self.pattern_dimension_edit_input = format!("{:.1}", self.unit.to_display_val(self.pattern_pitch_y));
                            }

                            // Stepper Y (Atas)
                            let (_, new_cy) = CanvasHud::render_stepper_pill(ui, handle_y_2d + egui::vec2(0.0, -32.0), "Y Qty", self.pattern_count_y, 1, 50);
                            if let Some(val) = new_cy {
                                self.pattern_count_y = val;
                            }

                            // Distance Pill Y (Bawah)
                            let pill_pos_y = handle_y_2d + egui::vec2(0.0, 32.0);
                            let pill_resp_y = CanvasHud::render_interactive_dimension_pill(
                                ui,
                                pill_pos_y,
                                &format!("Y: {}", self.unit.format(self.pattern_pitch_y)),
                                self.pattern_dimension_editing_y,
                            );
                            if pill_resp_y.tapped() {
                                self.pattern_dimension_editing_y = !self.pattern_dimension_editing_y;
                                self.pattern_dimension_editing_x = false;
                                self.pattern_dimension_editing_z = false;
                                self.pattern_dimension_editing_angle = false;
                                self.pattern_dimension_editing_radius = false;
                                self.pattern_dimension_edit_input = format!("{:.1}", self.unit.to_display_val(self.pattern_pitch_y));
                            }
                            if self.pattern_dimension_editing_y {
                                let popup_rect = egui::Rect::from_center_size(pill_pos_y + egui::vec2(0.0, 28.0), egui::vec2(100.0, 32.0));
                                self.ui_lock.hold_prompt();
                                egui::Area::new(egui::Id::unique("ducad-pattern-edit-popup-y"))
                                    .fixed_pos(popup_rect.min)
                                    .order(egui::Order::Foreground)
                                    .show(ui.ctx(), |ui| {
                                        egui::Frame::popup(ui.style()).show(ui, |ui| {
                                            let resp = ui.text_edit_singleline(&mut self.pattern_dimension_edit_input);
                                            // Hanya minta fokus bila belum fokus: `request_focus()` tiap frame memaksa egui-winit
                                            // me-restart IME setiap frame (keyboard virtual iPad muncul-hilang berulang).
                                            // Dibaca SEBELUM meminta fokus: `request_focus()` menghapus tanda ini
                                            // sehingga klik di luar dulu tidak pernah menutup kotak.
                                            let closed_outside = resp.lost_focus();
                                            if !resp.has_focus() && !closed_outside {
                                                resp.request_focus();
                                            }
                                            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                                self.pattern_dimension_editing_y = false;
                                            } else if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                                if let Ok(val) = self.pattern_dimension_edit_input.trim().parse::<f64>() {
                                                    self.pattern_pitch_y = self.unit.to_internal_mm(val).max(1.0);
                                                }
                                                self.pattern_dimension_editing_y = false;
                                            } else if closed_outside {
                                                self.pattern_dimension_editing_y = false;
                                            }
                                        });
                                    });
                            }
                        }

                        // 3. AXIS Z HANDLE & STEPPER (Hanya jika 3D)
                        if is_3d {
                            let dir_z = Vec3::Z;
                            let handle_z_3d = centroid_3d + dir_z * (self.pattern_pitch_z as f32);
                            if let Some(handle_z_2d) = world_to_screen_pos(&self.camera, rect, handle_z_3d) {
                                let (_, arrow_vec_opt) = self.project_screen_drag_to_world_axis(rect, centroid_3d, dir_z, egui::Vec2::ZERO);
                                let resp_z = CanvasHud::render_draggable_double_arrow_handle(ui, "pattern-pitch-z", handle_z_2d, false, arrow_vec_opt);
                                if resp_z.dragged() {
                                    let (delta_mm, _) = self.project_screen_drag_to_world_axis(rect, centroid_3d, dir_z, resp_z.drag_delta());
                                    self.pattern_pitch_z = (self.pattern_pitch_z + delta_mm).max(1.0);
                                    self.pattern_dimension_edit_input = format!("{:.1}", self.unit.to_display_val(self.pattern_pitch_z));
                                }

                                // Stepper Z (Atas)
                                let (_, new_cz) = CanvasHud::render_stepper_pill(ui, handle_z_2d + egui::vec2(0.0, -32.0), "Z Qty", self.pattern_count_z, 1, 50);
                                if let Some(val) = new_cz {
                                    self.pattern_count_z = val;
                                }

                                // Distance Pill Z (Bawah)
                                let pill_pos_z = handle_z_2d + egui::vec2(0.0, 32.0);
                                let pill_resp_z = CanvasHud::render_interactive_dimension_pill(
                                    ui,
                                    pill_pos_z,
                                    &format!("Z: {}", self.unit.format(self.pattern_pitch_z)),
                                    self.pattern_dimension_editing_z,
                                );
                                if pill_resp_z.tapped() {
                                    self.pattern_dimension_editing_z = !self.pattern_dimension_editing_z;
                                    self.pattern_dimension_editing_x = false;
                                    self.pattern_dimension_editing_y = false;
                                    self.pattern_dimension_editing_angle = false;
                                    self.pattern_dimension_editing_radius = false;
                                    self.pattern_dimension_edit_input = format!("{:.1}", self.unit.to_display_val(self.pattern_pitch_z));
                                }
                                if self.pattern_dimension_editing_z {
                                    let popup_rect = egui::Rect::from_center_size(pill_pos_z + egui::vec2(0.0, 28.0), egui::vec2(100.0, 32.0));
                                    self.ui_lock.hold_prompt();
                                    egui::Area::new(egui::Id::unique("ducad-pattern-edit-popup-z"))
                                        .fixed_pos(popup_rect.min)
                                        .order(egui::Order::Foreground)
                                        .show(ui.ctx(), |ui| {
                                            egui::Frame::popup(ui.style()).show(ui, |ui| {
                                                let resp = ui.text_edit_singleline(&mut self.pattern_dimension_edit_input);
                                                // Hanya minta fokus bila belum fokus: `request_focus()` tiap frame memaksa egui-winit
                                                // me-restart IME setiap frame (keyboard virtual iPad muncul-hilang berulang).
                                                // Dibaca SEBELUM meminta fokus: `request_focus()` menghapus tanda ini
                                                // sehingga klik di luar dulu tidak pernah menutup kotak.
                                                let closed_outside = resp.lost_focus();
                                                if !resp.has_focus() && !closed_outside {
                                                    resp.request_focus();
                                                }
                                                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                                    self.pattern_dimension_editing_z = false;
                                                } else if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                                    if let Ok(val) = self.pattern_dimension_edit_input.trim().parse::<f64>() {
                                                        self.pattern_pitch_z = self.unit.to_internal_mm(val).max(1.0);
                                                    }
                                                    self.pattern_dimension_editing_z = false;
                                                } else if closed_outside {
                                                    self.pattern_dimension_editing_z = false;
                                                }
                                            });
                                        });
                                }
                            }
                        }
                    }
                    ducad_ui::PatternKind::Circular => {
                        // 1. PIVOT PIN GIZMO (Draggable)
                        let pivot_3d = if is_3d {
                            self.pattern_custom_pivot_3d.unwrap_or(Vec3::ZERO)
                        } else {
                            let p2d = self.pattern_custom_pivot_2d.unwrap_or(glam::DVec2::ZERO);
                            self.active_plane.to_world(p2d, 0.0)
                        };

                        if let Some(pivot_screen) = world_to_screen_pos(&self.camera, rect, pivot_3d) {
                            let is_custom = self.pattern_custom_pivot_2d.is_some() || self.pattern_custom_pivot_3d.is_some();
                            let pivot_resp = CanvasHud::render_circular_pivot_pin(ui, pivot_screen, is_custom);

                            if pivot_resp.dragged() {
                                if !is_3d {
                                    if let Some(pointer_pos) = pivot_resp.interact_pointer_pos() {
                                        if let Some(mut pt_uv) = screen_to_plane_point(
                                            &self.camera,
                                            rect,
                                            pointer_pos,
                                            &self.active_plane,
                                        ) {
                                            let tol = pixel_tolerance_to_world(&self.camera, rect) * 14.0;
                                            if let Some(hit) = find_snap(self.sketch(), pt_uv, tol, 10.0, None) {
                                                pt_uv = hit.point;
                                                self.last_snap = Some(hit);
                                            } else {
                                                self.last_snap = None;
                                            }
                                            self.pattern_custom_pivot_2d = Some(pt_uv);
                                        }
                                    }
                                } else {
                                    let ground_plane = SketchPlane {
                                        origin: pivot_3d,
                                        ..SketchPlane::top()
                                    };
                                    if let Some(pointer_pos) = pivot_resp.interact_pointer_pos() {
                                        if let Some(mut pt_uv) = screen_to_plane_point(
                                            &self.camera,
                                            rect,
                                            pointer_pos,
                                            &ground_plane,
                                        ) {
                                            let tol = pixel_tolerance_to_world(&self.camera, rect) * 14.0;
                                            if let Some(hit) = find_snap(self.sketch(), pt_uv, tol, 10.0, None) {
                                                pt_uv = hit.point;
                                                self.last_snap = Some(hit);
                                            } else {
                                                self.last_snap = None;
                                            }
                                            self.pattern_custom_pivot_3d = Some(Vec3::new(pt_uv.x as f32, pt_uv.y as f32, pivot_3d.z));
                                        }
                                    }
                                }
                            }
                            if pivot_resp.drag_stopped() {
                                self.last_snap = None;
                            }

                            // Stepper Qty (Atas Pivot)
                            let (_, new_cc) = CanvasHud::render_stepper_pill(ui, pivot_screen + egui::vec2(0.0, -34.0), "Qty", self.pattern_circ_count, 2, 120);
                            if let Some(val) = new_cc {
                                self.pattern_circ_count = val;
                            }

                            // Sudut Pill (Bawah Pivot)
                            let pill_pos_ang = pivot_screen + egui::vec2(0.0, 34.0);
                            let pill_resp_ang = CanvasHud::render_interactive_dimension_pill(
                                ui,
                                pill_pos_ang,
                                &format!("Sudut: {:.0}°", self.pattern_circ_angle_deg),
                                self.pattern_dimension_editing_angle,
                            );
                            if pill_resp_ang.tapped() {
                                self.pattern_dimension_editing_angle = !self.pattern_dimension_editing_angle;
                                self.pattern_dimension_editing_x = false;
                                self.pattern_dimension_editing_y = false;
                                self.pattern_dimension_editing_z = false;
                                self.pattern_dimension_editing_radius = false;
                                self.pattern_dimension_edit_input = format!("{:.0}", self.pattern_circ_angle_deg);
                            }
                            if self.pattern_dimension_editing_angle {
                                let popup_rect = egui::Rect::from_center_size(pill_pos_ang + egui::vec2(0.0, 28.0), egui::vec2(100.0, 32.0));
                                self.ui_lock.hold_prompt();
                                egui::Area::new(egui::Id::unique("ducad-pattern-edit-popup-ang"))
                                    .fixed_pos(popup_rect.min)
                                    .order(egui::Order::Foreground)
                                    .show(ui.ctx(), |ui| {
                                        egui::Frame::popup(ui.style()).show(ui, |ui| {
                                            let resp = ui.text_edit_singleline(&mut self.pattern_dimension_edit_input);
                                            // Hanya minta fokus bila belum fokus: `request_focus()` tiap frame memaksa egui-winit
                                            // me-restart IME setiap frame (keyboard virtual iPad muncul-hilang berulang).
                                            // Dibaca SEBELUM meminta fokus: `request_focus()` menghapus tanda ini
                                            // sehingga klik di luar dulu tidak pernah menutup kotak.
                                            let closed_outside = resp.lost_focus();
                                            if !resp.has_focus() && !closed_outside {
                                                resp.request_focus();
                                            }
                                            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                                self.pattern_dimension_editing_angle = false;
                                            } else if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                                if let Ok(val) = self.pattern_dimension_edit_input.trim().parse::<f64>() {
                                                    self.pattern_circ_angle_deg = val.clamp(-360.0, 360.0);
                                                }
                                                self.pattern_dimension_editing_angle = false;
                                            } else if closed_outside {
                                                self.pattern_dimension_editing_angle = false;
                                            }
                                        });
                                    });
                            }
                        }

                        // 2. RADIUS DRAG HANDLE & PILL (Pada Orbit Ring)
                        let rad_vec = centroid_3d - pivot_3d;
                        let rad_dir = if rad_vec.length_squared() > 1e-4 {
                            rad_vec.normalize()
                        } else if is_3d {
                            Vec3::X
                        } else {
                            self.active_plane.u_axis
                        };
                        let rad_handle_3d = pivot_3d + rad_dir * (self.pattern_circ_radius as f32);
                        if let Some(rad_handle_2d) = world_to_screen_pos(&self.camera, rect, rad_handle_3d) {
                            let (_, arrow_vec_opt) = self.project_screen_drag_to_world_axis(rect, pivot_3d, rad_dir, egui::Vec2::ZERO);
                            let resp_rad = CanvasHud::render_draggable_double_arrow_handle(ui, "pattern-circ-radius", rad_handle_2d, false, arrow_vec_opt);
                            if resp_rad.dragged() {
                                let (delta_mm, _) = self.project_screen_drag_to_world_axis(rect, pivot_3d, rad_dir, resp_rad.drag_delta());
                                self.pattern_circ_radius = (self.pattern_circ_radius + delta_mm).max(0.5);
                                self.pattern_dimension_edit_input = format!("{:.1}", self.unit.to_display_val(self.pattern_circ_radius));
                            }

                            // Radius Pill (Bawah Handle Radius)
                            let pill_pos_rad = rad_handle_2d + egui::vec2(0.0, 28.0);
                            let pill_resp_rad = CanvasHud::render_interactive_dimension_pill(
                                ui,
                                pill_pos_rad,
                                &format!("Radius: {}", self.unit.format(self.pattern_circ_radius)),
                                self.pattern_dimension_editing_radius,
                            );
                            if pill_resp_rad.tapped() {
                                self.pattern_dimension_editing_radius = !self.pattern_dimension_editing_radius;
                                self.pattern_dimension_editing_x = false;
                                self.pattern_dimension_editing_y = false;
                                self.pattern_dimension_editing_z = false;
                                self.pattern_dimension_editing_angle = false;
                                self.pattern_dimension_edit_input = format!("{:.1}", self.unit.to_display_val(self.pattern_circ_radius));
                            }
                            if self.pattern_dimension_editing_radius {
                                let popup_rect = egui::Rect::from_center_size(pill_pos_rad + egui::vec2(0.0, 28.0), egui::vec2(100.0, 32.0));
                                self.ui_lock.hold_prompt();
                                egui::Area::new(egui::Id::unique("ducad-pattern-edit-popup-rad"))
                                    .fixed_pos(popup_rect.min)
                                    .order(egui::Order::Foreground)
                                    .show(ui.ctx(), |ui| {
                                        egui::Frame::popup(ui.style()).show(ui, |ui| {
                                            let resp = ui.text_edit_singleline(&mut self.pattern_dimension_edit_input);
                                            // Hanya minta fokus bila belum fokus: `request_focus()` tiap frame memaksa egui-winit
                                            // me-restart IME setiap frame (keyboard virtual iPad muncul-hilang berulang).
                                            // Dibaca SEBELUM meminta fokus: `request_focus()` menghapus tanda ini
                                            // sehingga klik di luar dulu tidak pernah menutup kotak.
                                            let closed_outside = resp.lost_focus();
                                            if !resp.has_focus() && !closed_outside {
                                                resp.request_focus();
                                            }
                                            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                                self.pattern_dimension_editing_radius = false;
                                            } else if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                                if let Ok(val) = self.pattern_dimension_edit_input.trim().parse::<f64>() {
                                                    self.pattern_circ_radius = self.unit.to_internal_mm(val).max(0.5);
                                                }
                                                self.pattern_dimension_editing_radius = false;
                                            } else if closed_outside {
                                                self.pattern_dimension_editing_radius = false;
                                            }
                                        });
                                    });
                            }
                        }
                    }
                }

                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    if is_3d {
                        self.apply_pattern_3d();
                    } else {
                        self.apply_pattern_2d();
                    }
                } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.set_tool(ToolKind::Select);
                }
            } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.set_tool(ToolKind::Select);
            }

            ToolGuides::render_tool_guide(
                ui,
                rect,
                self.tool.to_toolbar_tool(),
                self.pending_points.len(),
                !self.selected.is_empty(),
                ui.input(|i| i.time),
            );
        } else if self.tool == ToolKind::Sweep {
            let has_profile = self.pending_sweep_profile.is_some();
            let has_path = self.pending_sweep_path.is_some();

            if let Some(action) = CanvasHud::render_sweep_top_bar_hud(
                ui,
                rect,
                has_profile,
                has_path,
            ) {
                match action {
                    ducad_ui::SweepHudAction::Commit => {
                        self.sweep_selected();
                    }
                    ducad_ui::SweepHudAction::ResetProfile => {
                        self.pending_sweep_profile = None;
                        self.pending_sweep_path = None;
                        self.sweep_path_plane_idx = None;
                        self.selected.clear();
                        self.model_status = Some("Pilih profil 2D tertutup pada bidang manapun di kanvas.".to_string());
                    }
                    ducad_ui::SweepHudAction::Cancel => {
                        self.pending_sweep_profile = None;
                        self.pending_sweep_path = None;
                        self.sweep_path_plane_idx = None;
                        self.hovered_plane_idx = None;
                        self.selected.clear();
                        self.set_tool(ToolKind::Select);
                    }
                }
            }

            if has_profile && has_path {
                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    self.sweep_selected();
                } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.pending_sweep_profile = None;
                    self.pending_sweep_path = None;
                    self.sweep_path_plane_idx = None;
                    self.hovered_plane_idx = None;
                    self.selected.clear();
                    self.set_tool(ToolKind::Select);
                }
            } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.pending_sweep_profile = None;
                self.pending_sweep_path = None;
                self.sweep_path_plane_idx = None;
                self.hovered_plane_idx = None;
                self.selected.clear();
                self.set_tool(ToolKind::Select);
            }

            ToolGuides::render_tool_guide(
                ui,
                rect,
                self.tool.to_toolbar_tool(),
                self.pending_points.len(),
                has_profile || has_path,
                ui.input(|i| i.time),
            );
        } else if self.tool == ToolKind::Helix {
            if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                let (params, profile) = self.helix_popup_state.to_kernel_params([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
                self.create_helix_coil_with_params(params, profile);
            } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.set_tool(ToolKind::Select);
            }

            ToolGuides::render_tool_guide(
                ui,
                rect,
                self.tool.to_toolbar_tool(),
                self.pending_points.len(),
                true,
                ui.input(|i| i.time),
            );
        } else if matches!(self.tool, ToolKind::Spline | ToolKind::Line)
            && self.is_sketching
            && !self.pending_points.is_empty()
        {
            // HUD Selesai/Batal baru tampil setelah titik pertama: memilih tool
            // Garis saja tidak boleh menyembunyikan top bar di tablet.
            let is_spline = self.tool == ToolKind::Spline;
            let can_finish = !is_spline || self.pending_points.len() >= 2;
            if let Some(action) = CanvasHud::render_chain_top_bar_hud(
                ui,
                rect,
                is_spline,
                self.pending_points.len(),
                can_finish,
            ) {
                match action {
                    ducad_ui::ChainHudAction::Finish => self.finish_chain(),
                    ducad_ui::ChainHudAction::Cancel => self.cancel_pending_points(),
                }
            }

            ToolGuides::render_tool_guide(
                ui,
                rect,
                self.tool.to_toolbar_tool(),
                self.pending_points.len(),
                false,
                ui.input(|i| i.time),
            );
        } else if self.tool == ToolKind::Polygon {
            if let Some(action) = CanvasHud::render_polygon_top_bar_hud(
                ui,
                rect,
                self.pending_points.len(),
                self.polygon_sides,
                self.polygon_mode,
            ) {
                match action {
                    ducad_ui::PolygonHudAction::SetSides(sides) => {
                        self.polygon_sides = sides.clamp(3, 64);
                    }
                    ducad_ui::PolygonHudAction::SetMode(mode) => {
                        if mode != self.polygon_mode {
                            self.cancel_pending_points();
                        }
                        self.polygon_mode = mode;
                    }
                }
            }

            ToolGuides::render_tool_guide(
                ui,
                rect,
                self.tool.to_toolbar_tool(),
                self.pending_points.len(),
                false,
                ui.input(|i| i.time),
            );
        } else if self.tool == ToolKind::Slot {
            if let Some(action) = CanvasHud::render_slot_top_bar_hud(
                ui,
                rect,
                self.pending_points.len(),
                self.slot_mode,
                self.slot_width,
            ) {
                match action {
                    ducad_ui::SlotHudAction::SetMode(mode) => {
                        if mode != self.slot_mode {
                            self.cancel_pending_points();
                        }
                        self.slot_mode = mode;
                    }
                    ducad_ui::SlotHudAction::SetWidth(w) => {
                        self.slot_width = w.max(0.1);
                    }
                }
            }

            ToolGuides::render_tool_guide(
                ui,
                rect,
                self.tool.to_toolbar_tool(),
                self.pending_points.len(),
                false,
                ui.input(|i| i.time),
            );
        } else {
            if self.is_sketching {
                self.render_draw_mode_hud(ui, rect);
            }
            ToolGuides::render_tool_guide(
                ui,
                rect,
                self.tool.to_toolbar_tool(),
                self.pending_points.len(),
                !self.selected.is_empty(),
                ui.input(|i| i.time),
            );
        }

        if let Some(raw) = raw_cursor {
            let effective = self.snapped_or(raw);
            let world_scale = pixel_tolerance_to_world(&self.camera, rect);
            let offset_dist = (14.0 * world_scale).max(8.0);

            match self.tool {
                // Mode gambar Fase 1B: pill bawaan tool tidak berlaku.
                _ if self.custom_draw_mode_active() => {}
                ToolKind::Line if self.pending_points.len() == 1 => {
                    let start = self.pending_points[0];
                    let len = (effective - start).length();
                    let mid = (start + effective) * 0.5;
                    let dir = (effective - start).normalize_or_zero();
                    let normal = DVec2::new(-dir.y, dir.x);
                    let label_pos = mid + normal * offset_dist;
                    let label_3d = self.active_plane.to_world(label_pos, 0.0);
                    if let Some(pos_2d) = world_to_screen_pos(&self.camera, rect, label_3d) {
                        CanvasHud::render_dimension_pill(
                            ui,
                            pos_2d,
                            &self.unit.format_precise(len),
                            false,
                        );
                    }
                }
                ToolKind::Rectangle if self.pending_points.len() == 1 => {
                    let first = self.rect_first_corner(self.pending_points[0], effective);
                    let min = first.min(effective);
                    let max = first.max(effective);
                    let w = (max.x - min.x).abs();
                    let h = (max.y - min.y).abs();

                    let bot_mid = DVec2::new((min.x + max.x) * 0.5, min.y - offset_dist);
                    let bot_3d = self.active_plane.to_world(bot_mid, 0.0);
                    if let Some(pos_2d) = world_to_screen_pos(&self.camera, rect, bot_3d) {
                        CanvasHud::render_dimension_pill(
                            ui,
                            pos_2d,
                            &self.unit.format_precise(w),
                            false,
                        );
                    }
                    let right_mid = DVec2::new(max.x + offset_dist, (min.y + max.y) * 0.5);
                    let right_3d = self.active_plane.to_world(right_mid, 0.0);
                    if let Some(pos_2d) = world_to_screen_pos(&self.camera, rect, right_3d) {
                        CanvasHud::render_dimension_pill(
                            ui,
                            pos_2d,
                            &self.unit.format_precise(h),
                            false,
                        );
                    }
                }
                ToolKind::Circle if self.pending_points.len() == 1 => {
                    let first = self.pending_points[0];
                    let radius = (effective - first).length();
                    let mid = (first + effective) * 0.5;
                    let mid_3d = self.active_plane.to_world(mid, 0.0);
                    if let Some(pos_2d) = world_to_screen_pos(&self.camera, rect, mid_3d) {
                        CanvasHud::render_dimension_pill(
                            ui,
                            pos_2d,
                            &format!("R {}", self.unit.format_precise(radius)),
                            false,
                        );
                    }
                }
                ToolKind::Polygon if self.pending_points.len() == 1 => {
                    let first = self.pending_points[0];
                    let radius = (effective - first).length();
                    let delta = effective - first;
                    let angle_deg = delta.y.atan2(delta.x).to_degrees();
                    let mid = (first + effective) * 0.5;
                    let mid_3d = self.active_plane.to_world(mid, 0.0);
                    if let Some(pos_2d) = world_to_screen_pos(&self.camera, rect, mid_3d) {
                        let mode_str = match self.polygon_mode {
                            ducad_sketch::PolygonMode::Inscribed => ducad_i18n::t!("dim-polygon-inscribed"),
                            ducad_sketch::PolygonMode::Circumscribed => ducad_i18n::t!("dim-polygon-circumscribed"),
                            ducad_sketch::PolygonMode::Edge => ducad_i18n::t!("dim-polygon-edge"),
                        };
                        CanvasHud::render_dimension_pill(
                            ui,
                            pos_2d,
                            &format!("{} {} · ∠ {:.1}° (N={})", mode_str, self.unit.format_precise(radius), angle_deg, self.polygon_sides),
                            false,
                        );
                    }
                }
                ToolKind::Slot if self.pending_points.len() == 1 => {
                    let first = self.pending_points[0];
                    let len = (effective - first).length();
                    let mid = (first + effective) * 0.5;
                    let mid_3d = self.active_plane.to_world(mid, 0.0);
                    if let Some(pos_2d) = world_to_screen_pos(&self.camera, rect, mid_3d) {
                        let mode_str = match self.slot_mode {
                            ducad_sketch::SlotMode::CenterToCenter => ducad_i18n::t!("dim-slot-c2c"),
                            ducad_sketch::SlotMode::Overall => ducad_i18n::t!("dim-slot-overall"),
                            ducad_sketch::SlotMode::CenterPoint => ducad_i18n::t!("dim-slot-center-point"),
                            ducad_sketch::SlotMode::ArcCenter | ducad_sketch::SlotMode::ArcThreePoint => {
                                ducad_i18n::t!("dim-slot-arc")
                            }
                        };
                        CanvasHud::render_dimension_pill(
                            ui,
                            pos_2d,
                            &format!("{} L {}", mode_str, self.unit.format_precise(len)),
                            false,
                        );
                    }
                }
                ToolKind::Slot if self.pending_points.len() == 2 => {
                    let p1 = self.pending_points[0];
                    let p2 = self.pending_points[1];
                    let len = (p2 - p1).length();
                    let axis_dir = (p2 - p1).normalize_or_zero();
                    if axis_dir != glam::DVec2::ZERO {
                        let normal = glam::DVec2::new(-axis_dir.y, axis_dir.x);
                        let radius = ((effective - p1).dot(normal)).abs();
                        let width = radius * 2.0;
                        let mid = (p1 + p2) * 0.5;
                        let mid_3d = self.active_plane.to_world(mid, 0.0);
                        if let Some(pos_2d) = world_to_screen_pos(&self.camera, rect, mid_3d) {
                            CanvasHud::render_dimension_pill(
                                ui,
                                pos_2d,
                                &format!("Ø {} (R {}) · L {}", self.unit.format_precise(width), self.unit.format_precise(radius), self.unit.format_precise(len)),
                                false,
                            );
                        }
                    }
                }
                ToolKind::Measure if self.pending_points.len() == 1 => {
                    let start = self.pending_points[0];
                    let len = (effective - start).length();
                    let mid = (start + effective) * 0.5;
                    let label_3d = self.active_plane.to_world(mid, 0.0);
                    if let Some(pos_2d) = world_to_screen_pos(&self.camera, rect, label_3d) {
                        let angle = self.screen_line_angle(rect, start, effective);
                        CanvasHud::render_dimension_pill_aligned(
                            ui,
                            pos_2d,
                            angle,
                            &self.unit.format_precise(len),
                        );
                    }
                }
                _ => {}
            }
        }

        if self.tool == ToolKind::Select {
            if let Some(centroid) = self.selected_closed_region_centroid() {
                let mut layer = crate::ui_lock::overlay_layer(ui, "extrude", self.gizmo_locked(self.extruding_from_gizmo || self.gizmo_dimension_editing));
                let ui = &mut layer;
                // Pengaman drag yatim: bila tombol sudah dilepas tetapi
                // `drag_stopped()` tidak pernah sampai (mis. widget handle
                // dibuat ulang dengan id lain), commit/reset agar pointer tidak
                // terkunci di mode geser.
                if self.extruding_from_gizmo
                    && !self.gizmo_staged
                    && !ui.input(|i| i.pointer.any_down())
                {
                    self.stage_gizmo_extrusion();
                }
                let z_pos = if self.extruding_from_gizmo {
                self.gizmo_distance
            } else {
                GIZMO_IDLE_HEIGHT_MM
            };
            let handle_3d = self.active_plane.to_world(centroid, z_pos as f32);

            if let Some(handle_2d) = world_to_screen_pos(&self.camera, rect, handle_3d) {
                let (_, arrow_vec_opt) = self.project_screen_drag_to_extrude_axis(
                    rect,
                    centroid,
                    egui::Vec2::ZERO,
                );

                let handle_resp = CanvasHud::render_draggable_double_arrow_handle(
                    ui,
                    "extrude-profile",
                    handle_2d,
                    self.extruding_from_gizmo,
                    arrow_vec_opt,
                );

                if handle_resp.drag_started() {
                    self.begin_gizmo_drag();
                }

                if handle_resp.dragged() {
                    self.extruding_from_gizmo = true;
                    self.gizmo_staged = false;
                    let (delta_mm, _) = self.project_screen_drag_to_extrude_axis(
                        rect,
                        centroid,
                        handle_resp.drag_delta(),
                    );
                    self.gizmo_distance += delta_mm;
                    self.update_gizmo_boolean_detection();
                }

                // Lepas drag = TAHAN (staged), bukan commit: handle, pratinjau,
                // dan label tinggi tetap tampil untuk input nilai presisi.
                if handle_resp.drag_stopped() {
                    self.stage_gizmo_extrusion();
                }

                let pill_pos = handle_2d + egui::vec2(0.0, -32.0);
                // Label jarak baru muncul setelah handle benar-benar digeser;
                // saat objek baru dipilih belum ada angka yang ditampilkan.
                let show_pill = self.gizmo_dimension_editing
                    || (self.extruding_from_gizmo && self.gizmo_distance.abs() > 1e-4);
                let mut confirm_typed = false;
                if show_pill {
                    let text = self.unit.format(self.gizmo_distance.abs());
                    let pill_resp = CanvasHud::render_interactive_dimension_pill(
                        ui,
                        pill_pos,
                        &text,
                        self.gizmo_dimension_editing,
                    );
                    if pill_resp.tapped() && !self.gizmo_dimension_editing {
                        self.gizmo_dimension_editing = true;
                        self.gizmo_edit_select_all = true;
                        self.gizmo_edit_input =
                            Self::format_gizmo_input(self.unit, self.gizmo_distance);
                    }
                    if self.gizmo_staged {
                        let below = pill_resp.rect.left_bottom() + egui::vec2(0.0, 6.0);
                        self.show_extrude_extent_choice(ui.ctx(), below);
                        match CanvasHud::render_gizmo_confirm_buttons(
                            ui,
                            "extrude-profile",
                            pill_resp.rect,
                        ) {
                            Some(GizmoConfirmAction::Commit) if self.gizmo_dimension_editing => {
                                confirm_typed = true;
                            }
                            Some(GizmoConfirmAction::Commit) => {
                                self.update_gizmo_boolean_detection();
                                self.commit_gizmo_extrusion();
                            }
                            Some(GizmoConfirmAction::Cancel) => self.cancel_gizmo_extrusion(),
                            None => {}
                        }
                    }
                }

                if self.gizmo_staged && !self.gizmo_dimension_editing {
                    if let Some(prefix) = Self::typed_number_prefix(ui) {
                        self.gizmo_dimension_editing = true;
                        self.gizmo_edit_input = prefix;
                        self.gizmo_edit_select_all = false;
                    } else if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        self.update_gizmo_boolean_detection();
                        self.commit_gizmo_extrusion();
                    } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        self.cancel_gizmo_extrusion();
                    }
                }

                if self.gizmo_dimension_editing {
                    match Self::show_gizmo_value_popup(
                        ui,
                        "ducad-gizmo-edit-popup",
                        pill_pos,
                        &mut self.gizmo_edit_input,
                        &mut self.gizmo_edit_select_all,
                        confirm_typed,
                    ) {
                        GizmoPopupOutcome::Commit(val) => {
                            let dist = self.unit.to_internal_mm(val);
                            if dist.abs() <= 0.1 {
                                self.cancel_gizmo_extrusion();
                            } else {
                                // Tanda nilai ketikan mengikuti arah drag: angka
                                // positif = arah handle saat ini.
                                self.gizmo_distance = if dist < 0.0 {
                                    dist
                                } else if self.gizmo_distance < 0.0 {
                                    -dist
                                } else {
                                    dist
                                };
                                self.extruding_from_gizmo = true;
                                self.update_gizmo_boolean_detection();
                                self.commit_gizmo_extrusion();
                            }
                        }
                        GizmoPopupOutcome::Invalid => {
                            self.model_status = Some("Nilai tinggi tidak valid".to_string());
                        }
                        GizmoPopupOutcome::Cancel => {
                            if self.gizmo_staged {
                                self.cancel_gizmo_extrusion();
                            } else {
                                self.gizmo_dimension_editing = false;
                            }
                        }
                        GizmoPopupOutcome::Dismiss => {
                            self.gizmo_dimension_editing = false;
                        }
                        GizmoPopupOutcome::Open => {}
                    }
                }
                if self.gizmo_staged || self.gizmo_dimension_editing {
                    self.ui_lock.hold_prompt();
                }
            }
        }
        }

        if self.active_vertex.is_none() && self.active_edge.is_none() && self.active_sketch_corner.is_none() {
            if let Some((_, _, hit)) = &self.active_face {
                let mut layer = crate::ui_lock::overlay_layer(ui, "face", self.gizmo_locked(self.extruding_face_from_gizmo || self.face_gizmo_dimension_editing));
                let ui = &mut layer;
                let anchor = hit.gizmo_anchor();
                let c_base = Vec3::new(anchor.0 as f32, anchor.1 as f32, anchor.2 as f32);
                let pull_dir = Vec3::new(
                    hit.pull_dir.0 as f32,
                    hit.pull_dir.1 as f32,
                    hit.pull_dir.2 as f32,
                );
                let z_pos = if self.extruding_face_from_gizmo {
                    self.face_gizmo_distance as f32
                } else {
                    18.0
                };
            let handle_3d = c_base + pull_dir * z_pos;

            if let Some(handle_2d) = world_to_screen_pos(&self.camera, rect, handle_3d) {
                let (_, arrow_vec_opt) = self.project_screen_drag_to_world_axis(
                    rect,
                    c_base,
                    pull_dir,
                    egui::Vec2::ZERO,
                );

                let handle_resp = CanvasHud::render_draggable_double_arrow_handle(
                    ui,
                    "extrude-face",
                    handle_2d,
                    self.extruding_face_from_gizmo,
                    arrow_vec_opt,
                );

                if handle_resp.drag_started() {
                    self.begin_face_gizmo_drag();
                }

                if handle_resp.dragged() {
                    self.extruding_face_from_gizmo = true;
                    self.face_gizmo_staged = false;
                    let (delta_mm, _) = self.project_screen_drag_to_world_axis(
                        rect,
                        c_base,
                        pull_dir,
                        handle_resp.drag_delta(),
                    );
                    self.face_gizmo_distance += delta_mm;
                    self.face_gizmo_edit_input = self.face_gizmo_input_text();
                    self.refresh_face_cut_preview();
                    ui.ctx().request_repaint();
                }

                // Lepas drag = tahan (staged) untuk input presisi, bukan commit.
                if handle_resp.drag_stopped() {
                    self.stage_face_gizmo_extrusion();
                }

                let pill_pos = handle_2d + egui::vec2(0.0, -32.0);
                let text = self.face_gizmo_dimension_text();
                let pill_resp = CanvasHud::render_interactive_dimension_pill(
                    ui,
                    pill_pos,
                    &text,
                    self.face_gizmo_dimension_editing,
                );
                if pill_resp.tapped() && !self.face_gizmo_dimension_editing {
                    self.face_gizmo_dimension_editing = true;
                    self.gizmo_edit_select_all = true;
                    self.face_gizmo_edit_input = if self.face_gizmo_distance.abs() < 1e-4
                        && self.face_gizmo_base_dimension().is_none()
                    {
                        String::new()
                    } else {
                        self.face_gizmo_input_text()
                    };
                }
                let mut confirm_typed = false;
                if self.face_gizmo_staged {
                    match CanvasHud::render_gizmo_confirm_buttons(
                        ui,
                        "extrude-face",
                        pill_resp.rect,
                    ) {
                        Some(GizmoConfirmAction::Commit) if self.face_gizmo_dimension_editing => {
                            confirm_typed = true;
                        }
                        Some(GizmoConfirmAction::Commit) => self.commit_face_gizmo_extrusion(),
                        Some(GizmoConfirmAction::Cancel) => self.cancel_face_gizmo_extrusion(),
                        None => {}
                    }
                }
                // Face hasil chamfer/fillet: tombol untuk kembali mengedit
                // op rounding-nya (klik face = pilih face utk extrude).
                if !self.face_gizmo_staged && !self.extruding_face_from_gizmo {
                    let round_op = self
                        .active_face
                        .as_ref()
                        .and_then(|(b, _, h)| self.round_op_for_face(rect, *b, h));
                    if let Some(op_id) = round_op {
                        let label = match self.round_op_info(&op_id).map(|i| i.style) {
                            Some(crate::types::RoundStyle::Chamfer) => "Edit chamfer",
                            _ => "Edit fillet",
                        };
                        let pos = egui::pos2(
                            pill_resp.rect.center().x,
                            pill_resp.rect.top() - 18.0,
                        );
                        let resp = CanvasHud::render_interactive_dimension_pill(ui, pos, label, false)
                            .on_hover_text("Ubah radius/jarak rounding yang membentuk face ini");
                        if resp.tapped() {
                            self.begin_round_op_edit(&op_id);
                            ui.ctx().request_repaint();
                        }
                    }
                }

                if self.face_gizmo_staged && !self.face_gizmo_dimension_editing {
                    if let Some(prefix) = Self::typed_number_prefix(ui) {
                        self.face_gizmo_dimension_editing = true;
                        self.face_gizmo_edit_input = prefix;
                        self.gizmo_edit_select_all = false;
                    } else if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        self.commit_face_gizmo_extrusion();
                    } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        self.cancel_face_gizmo_extrusion();
                    }
                }

                if self.face_gizmo_dimension_editing {
                    match Self::show_gizmo_value_popup(
                        ui,
                        "ducad-face-gizmo-edit-popup",
                        pill_pos,
                        &mut self.face_gizmo_edit_input,
                        &mut self.gizmo_edit_select_all,
                        confirm_typed,
                    ) {
                        GizmoPopupOutcome::Commit(val) => {
                            // Angka = ukuran hasil (tinggi/radius akhir) bila dasar
                            // diketahui; lihat `apply_face_gizmo_typed_value`.
                            match self.apply_face_gizmo_typed_value(val) {
                                Ok(()) => self.commit_face_gizmo_extrusion(),
                                Err(msg) => self.model_status = Some(msg),
                            }
                        }
                        GizmoPopupOutcome::Invalid => {
                            self.model_status = Some("Nilai jarak tidak valid".to_string());
                        }
                        GizmoPopupOutcome::Cancel => {
                            if self.face_gizmo_staged || self.extruding_face_from_gizmo {
                                self.cancel_face_gizmo_extrusion();
                            } else {
                                self.face_gizmo_dimension_editing = false;
                            }
                        }
                        GizmoPopupOutcome::Dismiss => {
                            self.face_gizmo_dimension_editing = false;
                        }
                        GizmoPopupOutcome::Open => {}
                    }
                }
                if self.face_gizmo_staged || self.face_gizmo_dimension_editing {
                    self.ui_lock.hold_prompt();
                }
            }
        }
        }

        if let Some((c_base, pull_dir)) = self.active_vertex_gizmo_dir() {
            let mut layer = crate::ui_lock::overlay_layer(ui, "vertex", self.overlay_locked(self.vertex_round_pending() || self.filleting_vertex_from_gizmo));
            let ui = &mut layer;
            let z_pos = 18.0;
            let handle_3d = c_base + pull_dir * z_pos;

            if let Some(handle_2d) = world_to_screen_pos(&self.camera, rect, handle_3d) {
                let (_, arrow_vec_opt) = self.project_screen_drag_to_world_axis(
                    rect,
                    c_base,
                    pull_dir,
                    egui::Vec2::ZERO,
                );

                let handle_resp = CanvasHud::render_draggable_double_arrow_handle(
                    ui,
                    "fillet-vertex",
                    handle_2d,
                    self.filleting_vertex_from_gizmo,
                    arrow_vec_opt,
                );

                if handle_resp.drag_started() {
                    eprintln!(
                        "[FILLET-CHAMFER][DRAG_START] >>> [FUNCTION: CanvasHud / dimensions.rs] \
                        Start dragging vertex gizmo | current_radius={:.2}mm, style={:?}",
                        self.vertex_gizmo_radius, self.round_gizmo_style
                    );
                    self.filleting_vertex_from_gizmo = true;
                }

                if handle_resp.dragged() {
                    let drag_delta = handle_resp.drag_delta();
                    if drag_delta.length_sq() > 0.01 {
                        self.filleting_vertex_from_gizmo = true;
                        let (raw_delta, _) = self.project_screen_drag_to_world_axis(
                            rect,
                            c_base,
                            pull_dir,
                            drag_delta,
                        );
                        let delta_mm = raw_delta * 0.15;
                        if delta_mm.abs() > 0.0005 {
                            let max_safe = self.active_vertex.and_then(|(b_id, _, _)| {
                                self.model.geometry.get(b_id).map(|geo| {
                                    let mut min = [f32::INFINITY; 3];
                                    let mut max = [f32::NEG_INFINITY; 3];
                                    for p in &geo.mesh.positions {
                                        for k in 0..3 {
                                            min[k] = min[k].min(p[k]);
                                            max[k] = max[k].max(p[k]);
                                        }
                                    }
                                    let d = (max[0] - min[0]).min(max[1] - min[1]).min(max[2] - min[2]);
                                    (d as f64 * 0.85).max(1.0)
                                })
                            }).unwrap_or(50.0);

                            let raw_r = (self.vertex_gizmo_radius + delta_mm).clamp(-max_safe, max_safe);
                            let new_r = (raw_r * 100.0).round() / 100.0;
                            let candidate_radius = if new_r > Self::ROUND_SHARP_MM {
                                self.round_gizmo_style = crate::types::RoundStyle::Fillet;
                                new_r
                            } else if new_r < -Self::ROUND_SHARP_MM {
                                self.round_gizmo_style = crate::types::RoundStyle::Chamfer;
                                new_r
                            } else {
                                0.0
                            };

                            eprintln!(
                                "[FILLET-CHAMFER][DRAGGING] >>> [FUNCTION: CanvasHud / dimensions.rs] \
                                Vertex Drag | mouse_delta=({:.1}, {:.1})px, raw_delta={:.4}, delta_mm={:.4}mm | prev_r={:.2}mm -> candidate_r={:.2}mm, style={:?}",
                                drag_delta.x, drag_delta.y, raw_delta, delta_mm, self.vertex_gizmo_radius, candidate_radius, self.round_gizmo_style
                            );

                            if candidate_radius.abs() < Self::ROUND_SHARP_MM {
                                self.vertex_gizmo_radius = 0.0;
                                self.round_preview_cache = None;
                            } else if self.update_round_preview_cache(RoundKind::Vertex, candidate_radius) {
                                self.vertex_gizmo_radius = candidate_radius;
                            }
                            self.vertex_gizmo_edit_input = format!(
                                "{:.1}",
                                self.unit.to_display_val(self.vertex_gizmo_radius.abs())
                            );
                            ui.ctx().request_repaint();
                        }
                    }
                }

                if handle_resp.drag_stopped() {
                    eprintln!(
                        "[FILLET-CHAMFER][DRAG_STOP] >>> [FUNCTION: CanvasHud / dimensions.rs] \
                        Vertex drag stopped | final_radius={:.2}mm, style={:?}",
                        self.vertex_gizmo_radius, self.round_gizmo_style
                    );
                    self.filleting_vertex_from_gizmo = false;
                }

                // In-situ dimension pill right near the handle
                let pill_pos = handle_2d + egui::vec2(0.0, -26.0);
                let pill_text = if self.vertex_gizmo_radius.abs() < Self::ROUND_SHARP_MM {
                    "0 (Siku)".to_string()
                } else if self.vertex_gizmo_radius > 0.0 {
                    format!("R {}", self.unit.format(self.vertex_gizmo_radius))
                } else {
                    format!("C {}", self.unit.format(-self.vertex_gizmo_radius))
                };
                let pill_resp = CanvasHud::render_interactive_dimension_pill(
                    ui,
                    pill_pos,
                    &pill_text,
                    self.vertex_gizmo_dimension_editing,
                );
                if pill_resp.tapped() && !self.vertex_gizmo_dimension_editing {
                    self.vertex_gizmo_dimension_editing = true;
                    self.gizmo_edit_select_all = true;
                    self.vertex_gizmo_edit_input =
                        Self::format_gizmo_input(self.unit, self.vertex_gizmo_radius.abs());
                }
                if self.vertex_gizmo_dimension_editing {
                    match Self::show_gizmo_value_popup(
                        ui,
                        "ducad-vertex-gizmo-edit-popup",
                        pill_pos,
                        &mut self.vertex_gizmo_edit_input,
                        &mut self.gizmo_edit_select_all,
                        false,
                    ) {
                        GizmoPopupOutcome::Commit(val) => {
                            self.commit_typed_vertex_radius(val);
                        }
                        GizmoPopupOutcome::Invalid => {
                            self.model_status = Some("Nilai radius tidak valid".to_string());
                        }
                        GizmoPopupOutcome::Cancel | GizmoPopupOutcome::Dismiss => {
                            self.vertex_gizmo_dimension_editing = false;
                        }
                        GizmoPopupOutcome::Open => {}
                    }
                }

                if self.vertex_gizmo_dimension_editing {
                    // Enter/Esc sudah ditangani popup.
                } else if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    eprintln!(
                        "[FILLET-CHAMFER][ACTION] >>> [FUNCTION: CanvasHud / dimensions.rs] \
                        Key::Enter pressed for vertex rounding (radius={:.2}mm)",
                        self.vertex_gizmo_radius
                    );
                    if self.vertex_gizmo_radius.abs() >= Self::ROUND_SHARP_MM {
                        self.commit_vertex_fillet();
                    } else {
                        self.clear_round_gizmo(RoundKind::Vertex);
                    }
                    self.filleting_vertex_from_gizmo = false;
                } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    eprintln!(
                        "[FILLET-CHAMFER][ACTION] >>> [FUNCTION: CanvasHud / dimensions.rs] \
                        Key::Escape pressed -> Cancel vertex rounding"
                    );
                    self.clear_round_gizmo(RoundKind::Vertex);
                    self.filleting_vertex_from_gizmo = false;
                    self.model_status = Some("Fillet Vertex dibatalkan".to_string());
                }

                let current_style = match self.round_gizmo_style {
                    crate::types::RoundStyle::Fillet => RoundingHudStyle::Fillet,
                    crate::types::RoundStyle::Chamfer => RoundingHudStyle::Chamfer,
                };

                let hud_action = CanvasHud::render_rounding_top_bar_hud(
                    ui,
                    rect,
                    true,
                    current_style,
                    self.vertex_gizmo_radius.abs(),
                    &mut self.vertex_gizmo_edit_input,
                    self.unit.suffix(),
                );

                if let Some(act) = hud_action {
                    match act {
                        RoundingHudAction::SetStyle(RoundingHudStyle::Fillet) => {
                            self.round_gizmo_style = crate::types::RoundStyle::Fillet;
                            let mag = if self.vertex_gizmo_radius.abs() < Self::ROUND_SHARP_MM {
                                2.0
                            } else {
                                self.vertex_gizmo_radius.abs()
                            };
                            self.vertex_gizmo_radius = mag;
                            self.update_round_preview_cache(RoundKind::Vertex, mag);
                            self.vertex_gizmo_edit_input = format!(
                                "{:.1}",
                                self.unit.to_display_val(self.vertex_gizmo_radius.abs())
                            );
                        }
                        RoundingHudAction::SetStyle(RoundingHudStyle::Chamfer) => {
                            self.round_gizmo_style = crate::types::RoundStyle::Chamfer;
                            let mag = if self.vertex_gizmo_radius.abs() < Self::ROUND_SHARP_MM {
                                2.0
                            } else {
                                self.vertex_gizmo_radius.abs()
                            };
                            let signed_r = -mag;
                            self.vertex_gizmo_radius = signed_r;
                            self.update_round_preview_cache(RoundKind::Vertex, signed_r);
                            self.vertex_gizmo_edit_input = format!(
                                "{:.1}",
                                self.unit.to_display_val(self.vertex_gizmo_radius.abs())
                            );
                        }
                        RoundingHudAction::SetRadius(val) => {
                            let signed_r = if current_style == RoundingHudStyle::Chamfer {
                                -val
                            } else {
                                val
                            };
                            self.vertex_gizmo_radius = signed_r;
                            if signed_r.abs() < Self::ROUND_SHARP_MM {
                                self.round_preview_cache = None;
                            } else {
                                self.update_round_preview_cache(RoundKind::Vertex, signed_r);
                            }
                            self.vertex_gizmo_edit_input = format!(
                                "{:.1}",
                                self.unit.to_display_val(self.vertex_gizmo_radius.abs())
                            );
                        }
                        RoundingHudAction::AdjustRadius(delta) => {
                            let new_mag = (self.vertex_gizmo_radius.abs() + delta).max(0.0);
                            let signed_r = if current_style == RoundingHudStyle::Chamfer {
                                -new_mag
                            } else {
                                new_mag
                            };
                            self.vertex_gizmo_radius = signed_r;
                            if signed_r.abs() < Self::ROUND_SHARP_MM {
                                self.round_preview_cache = None;
                            } else {
                                self.update_round_preview_cache(RoundKind::Vertex, signed_r);
                            }
                            self.vertex_gizmo_edit_input = format!(
                                "{:.1}",
                                self.unit.to_display_val(self.vertex_gizmo_radius.abs())
                            );
                        }
                        // Kotak angka terbuka: pakai yang terketik, sama seperti Enter.
                        RoundingHudAction::Commit if self.vertex_gizmo_dimension_editing => {
                            match Self::parse_gizmo_input(&self.vertex_gizmo_edit_input) {
                                Some(val) => self.commit_typed_vertex_radius(val),
                                None => {
                                    self.model_status = Some("Nilai radius tidak valid".to_string());
                                }
                            }
                        }
                        RoundingHudAction::Commit => {
                            if self.vertex_gizmo_radius.abs() >= Self::ROUND_SHARP_MM {
                                self.commit_vertex_fillet();
                            } else {
                                self.clear_round_gizmo(RoundKind::Vertex);
                            }
                            self.filleting_vertex_from_gizmo = false;
                        }
                        RoundingHudAction::Cancel => {
                            self.clear_round_gizmo(RoundKind::Vertex);
                            self.filleting_vertex_from_gizmo = false;
                            self.model_status = Some("Fillet Vertex dibatalkan".to_string());
                        }
                    }
                }
                if self.vertex_round_pending() {
                    self.ui_lock.hold_prompt();
                }
            }
        }

        if let Some((c_base, pull_dir)) = self.active_edge_gizmo_dir() {
            let mut layer = crate::ui_lock::overlay_layer(ui, "edge", self.overlay_locked(self.edge_round_pending() || self.filleting_edge_from_gizmo));
            let ui = &mut layer;
            let z_pos = 18.0;
            let handle_3d = c_base + pull_dir * z_pos;

            if let Some(handle_2d) = world_to_screen_pos(&self.camera, rect, handle_3d) {
                let (_, arrow_vec_opt) = self.project_screen_drag_to_world_axis(
                    rect,
                    c_base,
                    pull_dir,
                    egui::Vec2::ZERO,
                );

                let handle_resp = CanvasHud::render_draggable_double_arrow_handle(
                    ui,
                    "fillet-edge",
                    handle_2d,
                    self.filleting_edge_from_gizmo,
                    arrow_vec_opt,
                );

                if handle_resp.drag_started() {
                    eprintln!(
                        "[FILLET-CHAMFER][DRAG_START] >>> [FUNCTION: CanvasHud / dimensions.rs] \
                        Start dragging edge gizmo | current_radius={:.2}mm, style={:?}",
                        self.edge_gizmo_radius, self.round_gizmo_style
                    );
                    self.filleting_edge_from_gizmo = true;
                }

                if handle_resp.dragged() {
                    let drag_delta = handle_resp.drag_delta();
                    if drag_delta.length_sq() > 0.01 {
                        self.filleting_edge_from_gizmo = true;
                        let (raw_delta, _) = self.project_screen_drag_to_world_axis(
                            rect,
                            c_base,
                            pull_dir,
                            drag_delta,
                        );
                        let delta_mm = raw_delta * 0.15;
                        if delta_mm.abs() > 0.0005 {
                            let max_safe = self.active_edge.and_then(|(b_id, _, _)| {
                                self.model.geometry.get(b_id).map(|geo| {
                                    let mut min = [f32::INFINITY; 3];
                                    let mut max = [f32::NEG_INFINITY; 3];
                                    for p in &geo.mesh.positions {
                                        for k in 0..3 {
                                            min[k] = min[k].min(p[k]);
                                            max[k] = max[k].max(p[k]);
                                        }
                                    }
                                    let d = (max[0] - min[0]).min(max[1] - min[1]).min(max[2] - min[2]);
                                    (d as f64 * 0.85).max(1.0)
                                })
                            }).unwrap_or(50.0);

                            let raw_r = (self.edge_gizmo_radius + delta_mm).clamp(-max_safe, max_safe);
                            let new_r = (raw_r * 100.0).round() / 100.0;
                            let candidate_radius = if new_r > Self::ROUND_SHARP_MM {
                                self.round_gizmo_style = crate::types::RoundStyle::Fillet;
                                new_r
                            } else if new_r < -Self::ROUND_SHARP_MM {
                                self.round_gizmo_style = crate::types::RoundStyle::Chamfer;
                                new_r
                            } else {
                                0.0
                            };

                            eprintln!(
                                "[FILLET-CHAMFER][DRAGGING] >>> [FUNCTION: CanvasHud / dimensions.rs] \
                                Edge Drag | mouse_delta=({:.1}, {:.1})px, raw_delta={:.4}, delta_mm={:.4}mm | prev_r={:.2}mm -> candidate_r={:.2}mm, style={:?}",
                                drag_delta.x, drag_delta.y, raw_delta, delta_mm, self.edge_gizmo_radius, candidate_radius, self.round_gizmo_style
                            );

                            if candidate_radius.abs() < Self::ROUND_SHARP_MM {
                                self.edge_gizmo_radius = 0.0;
                                self.round_preview_cache = None;
                            } else if self.update_round_preview_cache(RoundKind::Edge, candidate_radius) {
                                self.edge_gizmo_radius = candidate_radius;
                            }
                            self.edge_gizmo_edit_input = format!(
                                "{:.1}",
                                self.unit.to_display_val(self.edge_gizmo_radius.abs())
                            );
                            ui.ctx().request_repaint();
                        }
                    }
                }

                if handle_resp.drag_stopped() {
                    eprintln!(
                        "[FILLET-CHAMFER][DRAG_STOP] >>> [FUNCTION: CanvasHud / dimensions.rs] \
                        Edge drag stopped | final_radius={:.2}mm, style={:?}",
                        self.edge_gizmo_radius, self.round_gizmo_style
                    );
                    self.filleting_edge_from_gizmo = false;
                }

                // In-situ dimension pill right near the handle
                let pill_pos = handle_2d + egui::vec2(0.0, -26.0);
                let pill_text = if self.edge_gizmo_radius.abs() < Self::ROUND_SHARP_MM {
                    "0 (Siku)".to_string()
                } else if self.edge_gizmo_radius > 0.0 {
                    format!("R {}", self.unit.format(self.edge_gizmo_radius))
                } else {
                    format!("C {}", self.unit.format(-self.edge_gizmo_radius))
                };
                let pill_resp = CanvasHud::render_interactive_dimension_pill(
                    ui,
                    pill_pos,
                    &pill_text,
                    self.edge_gizmo_dimension_editing,
                );
                if pill_resp.tapped() && !self.edge_gizmo_dimension_editing {
                    self.edge_gizmo_dimension_editing = true;
                    self.gizmo_edit_select_all = true;
                    self.edge_gizmo_edit_input =
                        Self::format_gizmo_input(self.unit, self.edge_gizmo_radius.abs());
                }
                if self.edge_gizmo_dimension_editing {
                    match Self::show_gizmo_value_popup(
                        ui,
                        "ducad-edge-gizmo-edit-popup",
                        pill_pos,
                        &mut self.edge_gizmo_edit_input,
                        &mut self.gizmo_edit_select_all,
                        false,
                    ) {
                        GizmoPopupOutcome::Commit(val) => {
                            self.commit_typed_edge_radius(val);
                        }
                        GizmoPopupOutcome::Invalid => {
                            self.model_status = Some("Nilai radius tidak valid".to_string());
                        }
                        GizmoPopupOutcome::Cancel | GizmoPopupOutcome::Dismiss => {
                            self.edge_gizmo_dimension_editing = false;
                        }
                        GizmoPopupOutcome::Open => {}
                    }
                }

                if self.edge_gizmo_dimension_editing {
                    // Enter/Esc sudah ditangani popup.
                } else if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    eprintln!(
                        "[FILLET-CHAMFER][ACTION] >>> [FUNCTION: CanvasHud / dimensions.rs] \
                        Key::Enter pressed for edge rounding (radius={:.2}mm)",
                        self.edge_gizmo_radius
                    );
                    if self.edge_gizmo_radius.abs() >= Self::ROUND_SHARP_MM {
                        self.commit_edge_fillet_single();
                    } else {
                        self.clear_round_gizmo(RoundKind::Edge);
                    }
                    self.filleting_edge_from_gizmo = false;
                } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    eprintln!(
                        "[FILLET-CHAMFER][ACTION] >>> [FUNCTION: CanvasHud / dimensions.rs] \
                        Key::Escape pressed -> Cancel edge rounding"
                    );
                    self.clear_round_gizmo(RoundKind::Edge);
                    self.filleting_edge_from_gizmo = false;
                    self.model_status = Some("Fillet Edge dibatalkan".to_string());
                }

                let current_style = match self.round_gizmo_style {
                    crate::types::RoundStyle::Fillet => RoundingHudStyle::Fillet,
                    crate::types::RoundStyle::Chamfer => RoundingHudStyle::Chamfer,
                };

                let hud_action = CanvasHud::render_rounding_top_bar_hud(
                    ui,
                    rect,
                    false,
                    current_style,
                    self.edge_gizmo_radius.abs(),
                    &mut self.edge_gizmo_edit_input,
                    self.unit.suffix(),
                );

                if let Some(act) = hud_action {
                    match act {
                        RoundingHudAction::SetStyle(RoundingHudStyle::Fillet) => {
                            self.round_gizmo_style = crate::types::RoundStyle::Fillet;
                            let mag = if self.edge_gizmo_radius.abs() < Self::ROUND_SHARP_MM {
                                2.0
                            } else {
                                self.edge_gizmo_radius.abs()
                            };
                            self.edge_gizmo_radius = mag;
                            self.update_round_preview_cache(RoundKind::Edge, mag);
                            self.edge_gizmo_edit_input = format!(
                                "{:.1}",
                                self.unit.to_display_val(self.edge_gizmo_radius.abs())
                            );
                        }
                        RoundingHudAction::SetStyle(RoundingHudStyle::Chamfer) => {
                            self.round_gizmo_style = crate::types::RoundStyle::Chamfer;
                            let mag = if self.edge_gizmo_radius.abs() < Self::ROUND_SHARP_MM {
                                2.0
                            } else {
                                self.edge_gizmo_radius.abs()
                            };
                            let signed_r = -mag;
                            self.edge_gizmo_radius = signed_r;
                            self.update_round_preview_cache(RoundKind::Edge, signed_r);
                            self.edge_gizmo_edit_input = format!(
                                "{:.1}",
                                self.unit.to_display_val(self.edge_gizmo_radius.abs())
                            );
                        }
                        RoundingHudAction::SetRadius(val) => {
                            let signed_r = if current_style == RoundingHudStyle::Chamfer {
                                -val
                            } else {
                                val
                            };
                            self.edge_gizmo_radius = signed_r;
                            if signed_r.abs() < Self::ROUND_SHARP_MM {
                                self.round_preview_cache = None;
                            } else {
                                self.update_round_preview_cache(RoundKind::Edge, signed_r);
                            }
                            self.edge_gizmo_edit_input = format!(
                                "{:.1}",
                                self.unit.to_display_val(self.edge_gizmo_radius.abs())
                            );
                        }
                        RoundingHudAction::AdjustRadius(delta) => {
                            let new_mag = (self.edge_gizmo_radius.abs() + delta).max(0.0);
                            let signed_r = if current_style == RoundingHudStyle::Chamfer {
                                -new_mag
                            } else {
                                new_mag
                            };
                            self.edge_gizmo_radius = signed_r;
                            if signed_r.abs() < Self::ROUND_SHARP_MM {
                                self.round_preview_cache = None;
                            } else {
                                self.update_round_preview_cache(RoundKind::Edge, signed_r);
                            }
                            self.edge_gizmo_edit_input = format!(
                                "{:.1}",
                                self.unit.to_display_val(self.edge_gizmo_radius.abs())
                            );
                        }
                        // Kotak angka terbuka: pakai yang terketik, sama seperti Enter.
                        RoundingHudAction::Commit if self.edge_gizmo_dimension_editing => {
                            match Self::parse_gizmo_input(&self.edge_gizmo_edit_input) {
                                Some(val) => self.commit_typed_edge_radius(val),
                                None => {
                                    self.model_status = Some("Nilai radius tidak valid".to_string());
                                }
                            }
                        }
                        RoundingHudAction::Commit => {
                            if self.edge_gizmo_radius.abs() >= Self::ROUND_SHARP_MM {
                                self.commit_edge_fillet_single();
                            } else {
                                self.clear_round_gizmo(RoundKind::Edge);
                            }
                            self.filleting_edge_from_gizmo = false;
                        }
                        RoundingHudAction::Cancel => {
                            self.clear_round_gizmo(RoundKind::Edge);
                            self.filleting_edge_from_gizmo = false;
                            self.model_status = Some("Fillet Edge dibatalkan".to_string());
                        }
                    }
                }
                if self.edge_round_pending() {
                    self.ui_lock.hold_prompt();
                }
            }
        }

        if self.selected_bodies.is_empty() {
            let mut layer = crate::ui_lock::overlay_layer(ui, "sketch-move", self.overlay_locked(false));
            let ui = &mut layer;
            for group in self.sketch_move_groups() {
                let Some(centroid) = self.group_centroid(&group) else {
                    continue;
                };
                let is_target = self.sketch_move_target.as_ref() == Some(&group);
                let delta = if is_target {
                    self.sketch_move_delta
                } else {
                    DVec2::ZERO
                };
                let anchor = self.active_plane.to_world(centroid, 0.05);
                let handle_3d = anchor
                    + self.active_plane.u_axis * delta.x as f32
                    + self.active_plane.v_axis * delta.y as f32;
                let Some(handle_2d) = world_to_screen_pos(&self.camera, rect, handle_3d) else {
                    continue;
                };

                let mut key_ids: Vec<u64> = group.iter().map(|id| id.data().as_ffi()).collect();
                key_ids.sort_unstable();
                let handle_id = egui::Id::unique(("ducad_sketch_move_handle", key_ids));

                let is_dragging_this = is_target && self.sketch_move_dragging;
                let is_armed_this = is_target && self.sketch_move_armed;
                let handle_resp = ui
                    .push_id(handle_id, |ui| {
                        CanvasHud::render_draggable_move_handle(
                            ui,
                            handle_2d,
                            is_dragging_this,
                            is_armed_this,
                        )
                    })
                    .inner;

                if handle_resp.drag_started() {
                    self.sketch_move_target = Some(group.clone());
                    self.sketch_move_dragging = true;
                    self.sketch_move_armed = false;
                    self.sketch_move_delta = DVec2::ZERO;
                }
                if is_dragging_this && handle_resp.dragged() {
                    if let Some(pointer_pos) = handle_resp.interact_pointer_pos() {
                        if let Some(mut target_pt) = screen_to_plane_point(
                            &self.camera,
                            rect,
                            pointer_pos,
                            &self.active_plane,
                        ) {
                            let tol = pixel_tolerance_to_world(&self.camera, rect) * 14.0;
                            if let Some(hit) = find_snap_with_exclude_set(
                                self.sketch(),
                                target_pt,
                                tol,
                                10.0,
                                Some(&group),
                                &[],
                            ) {
                                target_pt = hit.point;
                                self.last_snap = Some(hit);
                            } else {
                                self.last_snap = None;
                            }
                            self.sketch_move_delta = target_pt - centroid;
                        }
                    }
                }
                if is_dragging_this && handle_resp.drag_stopped() {
                    self.last_snap = None;
                    self.commit_sketch_move_drag();
                }
                if handle_resp.clicked() {
                    if is_target && self.sketch_move_armed {
                        self.sketch_move_armed = false;
                        self.sketch_move_target = None;
                    } else {
                        self.sketch_move_target = Some(group.clone());
                        self.sketch_move_armed = true;
                        self.sketch_move_dragging = false;
                        self.sketch_move_delta = DVec2::ZERO;
                    }
                }
            }
        }

        if !self.feature_pick_active() {
            if let Some((body_id, center)) = self.selected_single_body_center() {
                let mut layer = crate::ui_lock::overlay_layer(ui, "transform", self.gizmo_locked(false));
                let ui = &mut layer;
                let Some(s_center) = world_to_screen_pos(&self.camera, rect, center) else {
                    return;
                };
                let world_scale = pixel_tolerance_to_world(&self.camera, rect);
                let s = (55.0 * world_scale) as f32;

                // 0. Pill dimensi bbox X/Y/Z langsung di objek (Fase 4 revisi UX — gantikan
                // panel X/Y/Z + tombol "Terapkan" yg gampang bikin nilai non-proporsional yg
                // diam2 ditolak). Sama persis pola pill sketch 2D: klik → popup angka → Enter
                // commit. Hanya muncul di mode 3D (`!is_sketching`, digerbang di dalam
                // `body_dim_pill_screen_hits`) — kalau ikut tampil pas sketching, posisinya
                // sering berhimpit persis dgn pill garis sketch profil (rusuk bbox axis-aligned
                // == rusuk sketch yg di-extrude jadi body itu), dua target klik yg beririsan itu
                // sumber bug "yg berubah malah sketch 2D".
                {
                    let bid_raw = body_id.data().as_ffi();
                    for (axis, pos_2d, length) in self.body_dim_pill_screen_hits(rect) {
                        let is_editing = self.editing_body_dim_axis == Some(axis);
                        let axis_label = ["X", "Y", "Z"][axis];
                        let text = format!("{axis_label} {}", self.unit.format_precise(length));
                        let resp = ui
                            .push_id(("ducad-body-dim-pill", bid_raw, axis), |ui| {
                                CanvasHud::render_interactive_dimension_pill(
                                    ui, pos_2d, &text, is_editing,
                                )
                            })
                            .inner;
                        if resp.tapped() && !is_editing {
                            self.editing_body_dim_axis = Some(axis);
                            self.editing_body_dim_input =
                                format!("{:.2}", self.unit.to_display_val(length));
                        }
                        if is_editing {
                            let popup_rect = egui::Rect::from_center_size(
                                pos_2d + egui::vec2(0.0, 28.0),
                                egui::vec2(100.0, 32.0),
                            );
                            self.ui_lock.hold_prompt();
                            egui::Area::new(egui::Id::unique((
                                "ducad-body-dim-edit-popup",
                                bid_raw,
                                axis,
                            )))
                            .fixed_pos(popup_rect.min)
                            .order(egui::Order::Foreground)
                            .show(ui.ctx(), |ui| {
                                egui::Frame::popup(ui.style()).show(ui, |ui| {
                                    let resp =
                                        ui.text_edit_singleline(&mut self.editing_body_dim_input);
                                    // Hanya minta fokus bila belum fokus: `request_focus()` tiap frame memaksa egui-winit
                                    // me-restart IME setiap frame (keyboard virtual iPad muncul-hilang berulang).
                                    // Dibaca SEBELUM meminta fokus: `request_focus()` menghapus tanda ini
                                    // sehingga klik di luar dulu tidak pernah menutup kotak.
                                    let closed_outside = resp.lost_focus();
                                    if !resp.has_focus() && !closed_outside {
                                        resp.request_focus();
                                    }
                                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                        self.editing_body_dim_axis = None;
                                    } else if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                        if let Ok(new_len_mm) =
                                            self.unit.parse_input_mm(&self.editing_body_dim_input)
                                        {
                                            self.scale_selected_body_by_axis(axis, new_len_mm);
                                        }
                                        self.editing_body_dim_axis = None;
                                    } else if closed_outside {
                                        self.editing_body_dim_axis = None;
                                    }
                                });
                            });
                        }
                    }
                }

                // 1. Tombol Badge "Copy" mengambang di bawah gizmo (bukan center badan,
                // agar sejajar dengan posisi gizmo yang sudah digeser ke atas).
                // s_center dipakai sebagai fallback \u2014 gizmo_center_3d belum dihitung di sini,
                // jadi offset screen-space sederhana cukup: +110px ke bawah dari s_center.
                let s_copy = s_center + egui::vec2(0.0, 110.0);
                let copy_resp = CanvasHud::render_copy_toggle_badge(ui, s_copy, self.body_copy_mode);
                if copy_resp.clicked() {
                    self.body_copy_mode = !self.body_copy_mode;
                    if self.body_copy_mode {
                        self.model_status = Some("Mode Salin Aktif — geser atau putar untuk menduplikasi objek".to_string());
                    } else {
                        self.model_status = Some("Mode Salin Nonaktif".to_string());
                    }
                }

                // 2. Posisi 2D Handle sumbu translasi
                // Gunakan gizmo_center (dengan offset ke atas) dan arah camera-facing
                // agar titik hit 2D cocok dengan posisi panah yang dirender.
                let gizmo_scale = s;
                let gizmo_center_3d = center + Vec3::Z * (gizmo_scale * 0.25);
                let eye = self.camera.eye();
                let to_eye = eye - gizmo_center_3d;
                let dir_x = if to_eye.dot(Vec3::X) >= 0.0 { Vec3::X } else { Vec3::NEG_X };
                let dir_y = if to_eye.dot(Vec3::Y) >= 0.0 { Vec3::Y } else { Vec3::NEG_Y };
                let dir_z = if to_eye.dot(Vec3::Z) >= 0.0 { Vec3::Z } else { Vec3::NEG_Z };

                let p_x = gizmo_center_3d + dir_x * (s * 1.60);
                let p_y = gizmo_center_3d + dir_y * (s * 1.60);
                let p_z = gizmo_center_3d + dir_z * (s * 1.60);

                let s_x = world_to_screen_pos(&self.camera, rect, p_x);
                let s_y = world_to_screen_pos(&self.camera, rect, p_y);
                let s_z = world_to_screen_pos(&self.camera, rect, p_z);

                // 4. Posisi 2D Handle busur rotasi (camera-facing)
                let p_rot_z = gizmo_center_3d + (dir_x + dir_y).normalize() * (s * 1.08);
                let p_rot_x = gizmo_center_3d + (dir_y + dir_z).normalize() * (s * 1.08);
                let p_rot_y = gizmo_center_3d + (dir_z + dir_x).normalize() * (s * 1.08);

                let s_rot_z = world_to_screen_pos(&self.camera, rect, p_rot_z);
                let s_rot_x = world_to_screen_pos(&self.camera, rect, p_rot_x);
                let s_rot_y = world_to_screen_pos(&self.camera, rect, p_rot_y);

                let mut current_hover_part: Option<TransformGizmoPart> = None;

                // Hit rect Translation X — 44px (standar touch target Apple HIG)
                if let Some(sx) = s_x {
                    let rx = egui::Rect::from_center_size(sx, egui::Vec2::splat(44.0));
                    let resp = ui.allocate_rect(rx, egui::Sense::drag());
                    if resp.hovered() || resp.dragged() {
                        current_hover_part = Some(TransformGizmoPart::TranslateX);
                        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                    }
                    if resp.drag_started() {
                        self.body_move_target = Some(body_id);
                        self.body_move_dragging = true;
                        self.body_transform_part = Some(TransformGizmoPart::TranslateX);
                        self.body_move_delta = Vec3::ZERO;
                    }
                    if resp.dragged() {
                        let (dx, _) = self.project_screen_drag_to_world_axis(rect, center, Vec3::X, resp.drag_delta());
                        self.body_move_delta.x += dx as f32;
                        ui.ctx().request_repaint();
                    }
                    if resp.drag_stopped() {
                        if self.body_move_delta.length_squared() > 1e-6 {
                            self.translate_selected_body(self.body_move_delta);
                        }
                        self.body_move_dragging = false;
                        self.body_move_delta = Vec3::ZERO;
                    }
                    if self.body_move_dragging && self.body_transform_part == Some(TransformGizmoPart::TranslateX) {
                        let pill_pos = sx + egui::vec2(0.0, -24.0);
                        let val_str = format!("{:+0.1} mm", self.body_move_delta.x);
                        CanvasHud::render_interactive_dimension_pill(ui, pill_pos, &val_str, true);
                    }
                }

                // Hit rect Translation Y — 44px
                if let Some(sy) = s_y {
                    let ry = egui::Rect::from_center_size(sy, egui::Vec2::splat(44.0));
                    let resp = ui.allocate_rect(ry, egui::Sense::drag());
                    if resp.hovered() || resp.dragged() {
                        current_hover_part = Some(TransformGizmoPart::TranslateY);
                        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
                    }
                    if resp.drag_started() {
                        self.body_move_target = Some(body_id);
                        self.body_move_dragging = true;
                        self.body_transform_part = Some(TransformGizmoPart::TranslateY);
                        self.body_move_delta = Vec3::ZERO;
                    }
                    if resp.dragged() {
                        let (dy, _) = self.project_screen_drag_to_world_axis(rect, center, Vec3::Y, resp.drag_delta());
                        self.body_move_delta.y += dy as f32;
                        ui.ctx().request_repaint();
                    }
                    if resp.drag_stopped() {
                        if self.body_move_delta.length_squared() > 1e-6 {
                            self.translate_selected_body(self.body_move_delta);
                        }
                        self.body_move_dragging = false;
                        self.body_move_delta = Vec3::ZERO;
                    }
                    if self.body_move_dragging && self.body_transform_part == Some(TransformGizmoPart::TranslateY) {
                        let pill_pos = sy + egui::vec2(0.0, -24.0);
                        let val_str = format!("{:+0.1} mm", self.body_move_delta.y);
                        CanvasHud::render_interactive_dimension_pill(ui, pill_pos, &val_str, true);
                    }
                }

                // Hit rect Translation Z — 44px
                if let Some(sz) = s_z {
                    let rz = egui::Rect::from_center_size(sz, egui::Vec2::splat(44.0));
                    let resp = ui.allocate_rect(rz, egui::Sense::drag());
                    if resp.hovered() || resp.dragged() {
                        current_hover_part = Some(TransformGizmoPart::TranslateZ);
                        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
                    }
                    if resp.drag_started() {
                        self.body_move_target = Some(body_id);
                        self.body_move_dragging = true;
                        self.body_transform_part = Some(TransformGizmoPart::TranslateZ);
                        self.body_move_delta = Vec3::ZERO;
                    }
                    if resp.dragged() {
                        let (dz, _) = self.project_screen_drag_to_world_axis(rect, center, Vec3::Z, resp.drag_delta());
                        self.body_move_delta.z += dz as f32;
                        ui.ctx().request_repaint();
                    }
                    if resp.drag_stopped() {
                        if self.body_move_delta.length_squared() > 1e-6 {
                            self.translate_selected_body(self.body_move_delta);
                        }
                        self.body_move_dragging = false;
                        self.body_move_delta = Vec3::ZERO;
                    }
                    if self.body_move_dragging && self.body_transform_part == Some(TransformGizmoPart::TranslateZ) {
                        let pill_pos = sz + egui::vec2(0.0, -24.0);
                        let val_str = format!("{:+0.1} mm", self.body_move_delta.z);
                        CanvasHud::render_interactive_dimension_pill(ui, pill_pos, &val_str, true);
                    }
                }

                // ── Rotation handles dialokasi LEBIH DAHULU (z-order lebih rendah) ────────────
                // Planar tiles akan dialokasi setelahnya, sehingga saat overlap,
                // planar tile menang (egui: widget terakhir = prioritas input tertinggi).

                // Hit rect Rotation Z — 44px
                if let Some(srz) = s_rot_z {
                    let rrz = egui::Rect::from_center_size(srz, egui::Vec2::splat(44.0));
                    let resp = ui.allocate_rect(rrz, egui::Sense::drag());
                    if resp.hovered() || resp.dragged() {
                        current_hover_part = Some(TransformGizmoPart::RotateZ);
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                    }
                    if resp.drag_started() {
                        self.body_move_target = Some(body_id);
                        self.body_rotate_dragging = true;
                        self.body_transform_part = Some(TransformGizmoPart::RotateZ);
                        self.body_rotate_axis = Vec3::Z;
                        self.body_rotate_angle_deg = 0.0;
                    }
                    if resp.dragged() {
                        let delta = resp.drag_delta();
                        let ang_delta = (delta.x - delta.y) * 0.8;
                        self.body_rotate_angle_deg += ang_delta as f64;
                        ui.ctx().request_repaint();
                    }
                    if resp.drag_stopped() {
                        let shift = ducad_ui::angle_held(ui.ctx());
                        let effective_angle = if !shift {
                            (self.body_rotate_angle_deg / 5.0).round() * 5.0
                        } else {
                            self.body_rotate_angle_deg
                        };
                        if effective_angle.abs() > 0.5 {
                            self.rotate_selected_body(Vec3::Z, effective_angle);
                        }
                        self.body_rotate_dragging = false;
                        self.body_rotate_angle_deg = 0.0;
                    }
                    if self.body_rotate_dragging && self.body_transform_part == Some(TransformGizmoPart::RotateZ) {
                        let pill_pos = srz + egui::vec2(0.0, -24.0);
                        let ang_str = format!("{:+0.1}°", self.body_rotate_angle_deg);
                        CanvasHud::render_interactive_angle_pill(ui, pill_pos, &ang_str, true);
                    }
                }

                // Hit rect Rotation X — 44px
                if let Some(srx) = s_rot_x {
                    let rrx = egui::Rect::from_center_size(srx, egui::Vec2::splat(44.0));
                    let resp = ui.allocate_rect(rrx, egui::Sense::drag());
                    if resp.hovered() || resp.dragged() {
                        current_hover_part = Some(TransformGizmoPart::RotateX);
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                    }
                    if resp.drag_started() {
                        self.body_move_target = Some(body_id);
                        self.body_rotate_dragging = true;
                        self.body_transform_part = Some(TransformGizmoPart::RotateX);
                        self.body_rotate_axis = Vec3::X;
                        self.body_rotate_angle_deg = 0.0;
                    }
                    if resp.dragged() {
                        let delta = resp.drag_delta();
                        let ang_delta = (delta.x + delta.y) * 0.8;
                        self.body_rotate_angle_deg += ang_delta as f64;
                        ui.ctx().request_repaint();
                    }
                    if resp.drag_stopped() {
                        let shift = ducad_ui::angle_held(ui.ctx());
                        let effective_angle = if !shift {
                            (self.body_rotate_angle_deg / 5.0).round() * 5.0
                        } else {
                            self.body_rotate_angle_deg
                        };
                        if effective_angle.abs() > 0.5 {
                            self.rotate_selected_body(Vec3::X, effective_angle);
                        }
                        self.body_rotate_dragging = false;
                        self.body_rotate_angle_deg = 0.0;
                    }
                    if self.body_rotate_dragging && self.body_transform_part == Some(TransformGizmoPart::RotateX) {
                        let pill_pos = srx + egui::vec2(0.0, -24.0);
                        let ang_str = format!("{:+0.1}°", self.body_rotate_angle_deg);
                        CanvasHud::render_interactive_angle_pill(ui, pill_pos, &ang_str, true);
                    }
                }

                // Hit rect Rotation Y — 44px
                if let Some(sry) = s_rot_y {
                    let rry = egui::Rect::from_center_size(sry, egui::Vec2::splat(44.0));
                    let resp = ui.allocate_rect(rry, egui::Sense::drag());
                    if resp.hovered() || resp.dragged() {
                        current_hover_part = Some(TransformGizmoPart::RotateY);
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                    }
                    if resp.drag_started() {
                        self.body_move_target = Some(body_id);
                        self.body_rotate_dragging = true;
                        self.body_transform_part = Some(TransformGizmoPart::RotateY);
                        self.body_rotate_axis = Vec3::Y;
                        self.body_rotate_angle_deg = 0.0;
                    }
                    if resp.dragged() {
                        let delta = resp.drag_delta();
                        let ang_delta = (delta.x - delta.y) * 0.8;
                        self.body_rotate_angle_deg += ang_delta as f64;
                        ui.ctx().request_repaint();
                    }
                    if resp.drag_stopped() {
                        let shift = ducad_ui::angle_held(ui.ctx());
                        let effective_angle = if !shift {
                            (self.body_rotate_angle_deg / 5.0).round() * 5.0
                        } else {
                            self.body_rotate_angle_deg
                        };
                        if effective_angle.abs() > 0.5 {
                            self.rotate_selected_body(Vec3::Y, effective_angle);
                        }
                        self.body_rotate_dragging = false;
                        self.body_rotate_angle_deg = 0.0;
                    }
                    if self.body_rotate_dragging && self.body_transform_part == Some(TransformGizmoPart::RotateY) {
                        let pill_pos = sry + egui::vec2(0.0, -24.0);
                        let ang_str = format!("{:+0.1}°", self.body_rotate_angle_deg);
                        CanvasHud::render_interactive_angle_pill(ui, pill_pos, &ang_str, true);
                    }
                }

                // Center Pivot — hit area 36px, selaraskan ke gizmo_center_3d
                let s_gizmo_center = world_to_screen_pos(&self.camera, rect, gizmo_center_3d)
                    .unwrap_or(s_center);
                let r_center = egui::Rect::from_center_size(s_gizmo_center, egui::Vec2::splat(36.0));
                let resp_center = ui.allocate_rect(r_center, egui::Sense::click_and_drag());
                if resp_center.hovered() || resp_center.dragged() {
                    current_hover_part = Some(TransformGizmoPart::CenterPivot);
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Move);
                }
                if resp_center.drag_started() {
                    self.body_move_target = Some(body_id);
                    self.body_move_dragging = true;
                    self.body_transform_part = Some(TransformGizmoPart::CenterPivot);
                    self.body_move_delta = Vec3::ZERO;
                }
                if resp_center.dragged() {
                    let ground_plane = SketchPlane {
                        origin: center,
                        ..SketchPlane::top()
                    };
                    if let Some(target_uv) = screen_to_plane_point(
                        &self.camera,
                        rect,
                        resp_center.interact_pointer_pos().unwrap_or(s_center),
                        &ground_plane,
                    ) {
                        self.body_move_delta.x = target_uv.x as f32;
                        self.body_move_delta.y = target_uv.y as f32;
                    }
                    ui.ctx().request_repaint();
                }
                if resp_center.drag_stopped() {
                    if self.body_move_delta.length_squared() > 1e-6 {
                        self.translate_selected_body(self.body_move_delta);
                    }
                    self.body_move_dragging = false;
                    self.body_move_delta = Vec3::ZERO;
                }

                if !self.body_move_dragging && !self.body_rotate_dragging {
                    self.body_transform_part = current_hover_part;
                }
            }
        }

        // ==========================================
        // 2D SKETCH CORNER FILLET & CHAMFER GIZMOS
        // Tampil di mode Sketsa MAUPUN mode 3D selama tool Select aktif
        // ==========================================
        if self.tool == ToolKind::Select && !self.sketch().entities.is_empty() {
        let all_targets = ducad_sketch::find_all_fillet_targets(self.sketch());
        for target in all_targets {
            let (id1, id2, arc_id_opt, corner_2d, bisector_2d, base_radius) = match target {
                ducad_sketch::FilletTarget::SharpCorner {
                    line1,
                    line2,
                    corner,
                    bisector,
                } => (line1, line2, None, corner, bisector, 5.0),
                ducad_sketch::FilletTarget::ExistingFillet {
                    arc_id,
                    line1,
                    line2,
                    apex,
                    bisector,
                    radius,
                    ..
                } => (line1, line2, Some(arc_id), apex, bisector, radius),
            };

            let is_this_corner_active = self.active_sketch_corner.as_ref().is_some_and(|(a1, a2, pt)| {
                (*a1 == id1 && *a2 == id2 || *a1 == id2 && *a2 == id1) || (*pt - corner_2d).length() < 1e-2
            });

            let is_corner_hovered = self.hovered_corner_2d.is_some_and(|pt| (pt - corner_2d).length() < 1e-2);
            let is_corner_selected = (self.selected.contains(&id1) || self.selected.contains(&id2))
                && self.selected.len() <= 8;

            if !is_this_corner_active && !is_corner_hovered && !is_corner_selected {
                continue;
            }

            let corner_3d = self.active_plane.to_world(corner_2d, 0.0);
            let b_end_3d = self.active_plane.to_world(corner_2d + bisector_2d, 0.0);
            let pull_dir_3d = (b_end_3d - corner_3d).normalize_or_zero();
            if pull_dir_3d == Vec3::ZERO {
                continue;
            }

            let z_pos = if is_this_corner_active && self.sketch_corner_gizmo_active {
                self.sketch_corner_gizmo_radius.abs().max(0.1) as f32
            } else {
                base_radius.abs().max(1.0) as f32
            };
            let handle_3d = corner_3d + pull_dir_3d * z_pos;
            let owns_prompt = is_this_corner_active
                && (self.sketch_corner_gizmo_active || self.sketch_corner_dimension_editing);
            let mut layer = crate::ui_lock::overlay_layer(
                ui,
                ("corner", id1.data().as_ffi(), id2.data().as_ffi()),
                self.overlay_locked(owns_prompt),
            );
            let ui = &mut layer;

            if let Some(handle_2d) = world_to_screen_pos(&self.camera, rect, handle_3d) {
                let (_, arrow_vec_opt) = self.project_screen_drag_to_world_axis(
                    rect,
                    corner_3d,
                    pull_dir_3d,
                    egui::Vec2::ZERO,
                );

                let handle_resp = CanvasHud::render_draggable_double_arrow_handle(
                    ui,
                    ("sketch-corner", id1.data().as_ffi(), id2.data().as_ffi()),
                    handle_2d,
                    is_this_corner_active && self.sketch_corner_gizmo_active,
                    arrow_vec_opt,
                );

                if handle_resp.drag_started() {
                    self.active_sketch_corner = Some((id1, id2, corner_2d));
                    self.active_sketch_fillet_arc = arc_id_opt;
                    self.sketch_corner_gizmo_active = true;
                    if self.sketch_corner_gizmo_radius.abs() < 0.1 {
                        self.sketch_corner_gizmo_radius = base_radius;
                    }
                }

                if is_this_corner_active && handle_resp.dragged() {
                    self.sketch_corner_gizmo_active = true;
                    let (delta_mm, _) = self.project_screen_drag_to_world_axis(
                        rect,
                        corner_3d,
                        pull_dir_3d,
                        handle_resp.drag_delta(),
                    );
                    self.sketch_corner_gizmo_radius += delta_mm;
                    self.sketch_corner_edit_input = format!(
                        "{:.1}",
                        self.unit.to_display_val(self.sketch_corner_gizmo_radius.abs())
                    );
                }

                // Lepas drag = tahan untuk input presisi (Enter/centang commit, Esc/silang batal).
                if is_this_corner_active && handle_resp.drag_stopped() {
                    if self.sketch_corner_gizmo_radius.abs() < 0.1 {
                        self.cancel_sketch_corner_gizmo();
                    } else {
                        self.sketch_corner_gizmo_active = true;
                        self.sketch_corner_dimension_editing = true;
                        self.gizmo_edit_select_all = true;
                        self.sketch_corner_edit_input = Self::format_gizmo_input(
                            self.unit,
                            self.sketch_corner_gizmo_radius.abs(),
                        );
                        let kind = if self.sketch_corner_gizmo_radius >= 0.0 { "Fillet" } else { "Chamfer" };
                        self.model_status = Some(format!(
                            "{kind} 2D {} — ketik nilai presisi lalu Enter untuk terapkan, atau Esc untuk batal",
                            self.unit.format(self.sketch_corner_gizmo_radius.abs())
                        ));
                    }
                }

                if is_this_corner_active && self.sketch_corner_gizmo_active && !self.sketch_corner_dimension_editing {
                    if let Some(prefix) = Self::typed_number_prefix(ui) {
                        self.sketch_corner_dimension_editing = true;
                        self.sketch_corner_edit_input = prefix;
                        self.gizmo_edit_select_all = false;
                    } else if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        self.commit_sketch_corner_fillet_or_chamfer();
                    } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        self.cancel_sketch_corner_gizmo();
                    }
                }

                let pill_pos = handle_2d + egui::vec2(0.0, -30.0);
                let is_hovering_combined = handle_resp.hovered()
                    || (ui.rect_contains_pointer(egui::Rect::from_center_size(
                        pill_pos,
                        egui::vec2(90.0, 32.0),
                    )));

                if is_this_corner_active || is_hovering_combined {
                    let display_r = if is_this_corner_active && self.sketch_corner_gizmo_radius.abs() >= 0.1 {
                        self.sketch_corner_gizmo_radius
                    } else {
                        base_radius
                    };

                    let text = if display_r >= 0.0 {
                        format!("R {}", self.unit.format(display_r))
                    } else {
                        format!("C {}", self.unit.format(-display_r))
                    };

                    let pill_resp = CanvasHud::render_interactive_dimension_pill(
                        ui,
                        pill_pos,
                        &text,
                        is_this_corner_active && self.sketch_corner_dimension_editing,
                    );

                    if pill_resp.tapped() && !(is_this_corner_active && self.sketch_corner_dimension_editing) {
                        self.active_sketch_corner = Some((id1, id2, corner_2d));
                        self.active_sketch_fillet_arc = arc_id_opt;
                        self.sketch_corner_gizmo_radius = display_r;
                        self.sketch_corner_gizmo_active = true;
                        self.sketch_corner_dimension_editing = true;
                        self.gizmo_edit_select_all = true;
                        self.sketch_corner_edit_input =
                            Self::format_gizmo_input(self.unit, display_r.abs());
                    }

                    let mut confirm_typed = false;
                    if is_this_corner_active && self.sketch_corner_gizmo_active {
                        match CanvasHud::render_gizmo_confirm_buttons(
                            ui,
                            "sketch-corner",
                            pill_resp.rect,
                        ) {
                            Some(GizmoConfirmAction::Commit) if self.sketch_corner_dimension_editing => {
                                confirm_typed = true;
                            }
                            Some(GizmoConfirmAction::Commit) => {
                                self.commit_sketch_corner_fillet_or_chamfer();
                            }
                            Some(GizmoConfirmAction::Cancel) => self.cancel_sketch_corner_gizmo(),
                            None => {}
                        }
                    }

                    if is_this_corner_active && self.sketch_corner_dimension_editing {
                        match Self::show_gizmo_value_popup(
                            ui,
                            "ducad-sketch-corner-gizmo-edit-popup",
                            pill_pos,
                            &mut self.sketch_corner_edit_input,
                            &mut self.gizmo_edit_select_all,
                            confirm_typed,
                        ) {
                            GizmoPopupOutcome::Commit(val) => {
                                let target_r = self.unit.to_internal_mm(val).abs();
                                self.sketch_corner_gizmo_radius =
                                    if self.sketch_corner_gizmo_radius < 0.0 {
                                        -target_r
                                    } else {
                                        target_r
                                    };
                                self.commit_sketch_corner_fillet_or_chamfer();
                            }
                            GizmoPopupOutcome::Invalid => {
                                self.model_status = Some("Nilai radius tidak valid".to_string());
                            }
                            GizmoPopupOutcome::Cancel => {
                                if self.sketch_corner_gizmo_active {
                                    self.cancel_sketch_corner_gizmo();
                                } else {
                                    self.sketch_corner_dimension_editing = false;
                                }
                            }
                            GizmoPopupOutcome::Dismiss => {
                                self.sketch_corner_dimension_editing = false;
                            }
                            GizmoPopupOutcome::Open => {}
                        }
                    }
                    if self.active_sketch_corner.is_some()
                        && (self.sketch_corner_gizmo_active || self.sketch_corner_dimension_editing)
                    {
                        self.ui_lock.hold_prompt();
                    }
                }
            }
        }
        } // end if self.is_sketching

        // =========================================================================
        // HOLE WIZARD — RULER DIMENSION PILLS & DRAGGABLE TARGET HANDLE (FASE 9.2)
        // =========================================================================
        if self.tool == ToolKind::HoleWizard {
            if let Some((_, _, hit)) = &self.active_face {
                let mut layer = crate::ui_lock::overlay_layer(ui, "hole", self.overlay_locked(false));
                let ui = &mut layer;
                let (hole_pos, u_axis, v_axis, normal) =
                    self.compute_active_hole_position_and_basis(hit);
                let closest_edges = self.compute_hole_closest_edges(hit, hole_pos);

                // 1. Render label penggaris jarak (ruler distance pills) ke tepi terdekat
                let base_pt = Vec3::new(
                    hit.hit_point.0 as f32,
                    hit.hit_point.1 as f32,
                    hit.hit_point.2 as f32,
                );

                for (idx, (q, dist, _, _)) in closest_edges.iter().enumerate() {
                    if *dist > 0.4 {
                        let mid = (hole_pos + *q) * 0.5;
                        if let Some(pos_2d) = world_to_screen_pos(&self.camera, rect, mid) {
                            let text = format!("📏 {}", self.unit.format(*dist as f64));
                            CanvasHud::render_dimension_pill(ui, pos_2d, &text, false);

                            let pill_rect =
                                egui::Rect::from_center_size(pos_2d, egui::vec2(60.0, 22.0));
                            let pill_resp = ui.interact(
                                pill_rect,
                                ui.make_persistent_id(("hole_ruler_pill_click", idx)),
                                egui::Sense::click(),
                            );

                            if pill_resp.tapped() {
                                self.editing_hole_ruler_idx = Some(idx);
                                self.editing_hole_ruler_input = format!(
                                    "{:.1}",
                                    self.unit.to_display_val(*dist as f64)
                                );
                            }

                            if self.editing_hole_ruler_idx == Some(idx) {
                                let popup_rect = egui::Rect::from_center_size(
                                    pos_2d + egui::vec2(0.0, 26.0),
                                    egui::vec2(90.0, 30.0),
                                );
                                self.ui_lock.hold_prompt();
                                egui::Area::new(egui::Id::unique((
                                    "ducad-hole-ruler-edit-popup",
                                    idx,
                                )))
                                .fixed_pos(popup_rect.min)
                                .order(egui::Order::Foreground)
                                .show(ui.ctx(), |ui| {
                                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                                        let resp = ui.text_edit_singleline(
                                            &mut self.editing_hole_ruler_input,
                                        );
                                        // Hanya minta fokus bila belum fokus: `request_focus()` tiap frame memaksa egui-winit
                                        // me-restart IME setiap frame (keyboard virtual iPad muncul-hilang berulang).
                                        // Dibaca SEBELUM meminta fokus: `request_focus()` menghapus tanda ini
                                        // sehingga klik di luar dulu tidak pernah menutup kotak.
                                        let closed_outside = resp.lost_focus();
                                        if !resp.has_focus() && !closed_outside {
                                            resp.request_focus();
                                        }
                                        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                            self.editing_hole_ruler_idx = None;
                                        } else if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                            if let Ok(val) = self
                                                .editing_hole_ruler_input
                                                .trim()
                                                .parse::<f64>()
                                            {
                                                let target_dist_mm = self
                                                    .unit
                                                    .to_internal_mm(val)
                                                    .max(0.0)
                                                    as f32;
                                                let dir =
                                                    (hole_pos - *q).normalize_or_zero();
                                                let new_hole_pos = *q + dir * target_dist_mm;
                                                self.hole_popup_state.current_pos_3d = Some((
                                                    new_hole_pos.x as f64,
                                                    new_hole_pos.y as f64,
                                                    new_hole_pos.z as f64,
                                                ));
                                                let diff = new_hole_pos - base_pt;
                                                self.hole_popup_state.offset_u = (diff.dot(u_axis)
                                                    as f64
                                                    * 10.0)
                                                    .round()
                                                    / 10.0;
                                                self.hole_popup_state.offset_v = (diff.dot(v_axis)
                                                    as f64
                                                    * 10.0)
                                                    .round()
                                                    / 10.0;
                                            }
                                            self.editing_hole_ruler_idx = None;
                                        } else if closed_outside {
                                            self.editing_hole_ruler_idx = None;
                                        }
                                    });
                                });
                            }
                        }
                    }
                }

                // 2. Render target handle di pusat lubang yang dapat di-drag
                if let Some(hole_2d) = world_to_screen_pos(&self.camera, rect, hole_pos) {
                    let handle_id = ui.make_persistent_id("hole_wizard_target_drag_handle");
                    let handle_rect = egui::Rect::from_center_size(hole_2d, egui::vec2(28.0, 28.0));
                    let handle_resp = ui.interact(handle_rect, handle_id, egui::Sense::drag());

                    let is_hovered = handle_resp.hovered()
                        || handle_resp.dragged()
                        || self.hole_popup_state.is_dragging;
                    let red_color = if is_hovered {
                        egui::Color32::from_rgb(255, 60, 60)
                    } else {
                        egui::Color32::from_rgb(255, 20, 20)
                    };
                    let black_color = egui::Color32::from_rgb(15, 15, 20);

                    // 1. Lingkaran luar hitam tebal (kontras tinggi)
                    ui.painter().circle_filled(hole_2d, 12.0, black_color);
                    // 2. Stroke merah menyala
                    ui.painter().circle_stroke(hole_2d, 10.0, egui::Stroke::new(2.5, red_color));
                    // 3. Ring hitam tengah
                    ui.painter().circle_filled(hole_2d, 5.5, black_color);
                    // 4. Titik bullseye merah menyala di tengah
                    ui.painter().circle_filled(hole_2d, 3.5, red_color);

                    if handle_resp.drag_started() {
                        self.hole_popup_state.is_dragging = true;
                    }

                    if handle_resp.dragged()
                        || (self.hole_popup_state.is_dragging
                            && ui.input(|i| i.pointer.is_decidedly_dragging()))
                    {
                        if let Some(mouse_pos) = ui.input(|i| i.pointer.hover_pos()) {
                            let (ray_origin, ray_dir) =
                                crate::viewport::screen_to_ray(&self.camera, rect, mouse_pos);
                            let denom = ray_dir.dot(normal);
                            if denom.abs() > 1e-4 {
                                let face_center = Vec3::new(
                                    hit.centroid.0 as f32,
                                    hit.centroid.1 as f32,
                                    hit.centroid.2 as f32,
                                );
                                let t = (face_center - ray_origin).dot(normal) / denom;
                                let new_3d = ray_origin + ray_dir * t;
                                self.hole_popup_state.current_pos_3d =
                                    Some((new_3d.x as f64, new_3d.y as f64, new_3d.z as f64));
                                let base_pt = Vec3::new(
                                    hit.hit_point.0 as f32,
                                    hit.hit_point.1 as f32,
                                    hit.hit_point.2 as f32,
                                );
                                let diff = new_3d - base_pt;
                                self.hole_popup_state.offset_u =
                                    (diff.dot(u_axis) as f64 * 10.0).round() / 10.0;
                                self.hole_popup_state.offset_v =
                                    (diff.dot(v_axis) as f64 * 10.0).round() / 10.0;
                            }
                        }
                    }

                    if handle_resp.drag_stopped() {
                        self.hole_popup_state.is_dragging = false;
                    }
                }
            }
        }
    }
}
