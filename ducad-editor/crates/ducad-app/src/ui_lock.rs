//! Kunci UI saat ada popup yang harus diselesaikan pengguna.
//!
//! Satu sumber kebenaran: [`DuCADApp::ui_lock`]. Semua chrome (bar, rail,
//! drawer, jendela) memasang `.enabled(self.chrome_enabled())`, sehingga yang
//! terkunci tampil redup dan tidak bisa diklik, sedangkan popup yang harus
//! diselesaikan tetap terang.
//!
//! Prompt di kanvas mengunci hanya selama BENAR-BENAR tergambar
//! ([`UiLockState::hold_prompt`] dipanggil oleh kode yang menggambarnya),
//! bukan dari flag state saja: flag basi tidak boleh mengurung pengguna.

use eframe::egui;

use crate::app::DuCADApp;
use crate::types::ToolKind;

/// Tingkat kunci, makin besar makin ketat.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum UiLock {
    #[default]
    None,
    /// HUD/panel tool terbuka: chrome terkunci, kanvas tetap bisa diklik
    /// (tool perlu memilih sisi/rusuk).
    ToolHud,
    /// Menunggu angka atau centang/silang: seleksi di kanvas ikut terkunci,
    /// kamera tetap bebas untuk memeriksa pratinjau.
    Prompt,
    /// Dialog wajib jawab: semuanya terkunci termasuk kamera.
    Dialog,
}

impl UiLock {
    pub fn locks_chrome(self) -> bool {
        self >= Self::ToolHud
    }

    pub fn locks_selection(self) -> bool {
        self >= Self::Prompt
    }

    pub fn locks_camera(self) -> bool {
        self >= Self::Dialog
    }
}

#[derive(Debug, Clone, Default)]
pub struct UiLockState {
    /// Prompt kanvas tergambar pada frame terakhir yang selesai.
    prompt: bool,
    /// Pengumpul untuk frame yang sedang berjalan.
    held: bool,
    /// Tekanan pointer yang sedang berlangsung dimulai saat seleksi terkunci.
    /// Kotak angka menutup diri saat kehilangan fokus; tanpa ini, pelepasan
    /// klik yang sama akan terbaca sebagai pilih objek.
    press_locked: bool,
    chrome_was_locked: bool,
}

impl UiLockState {
    /// Dipanggil kode yang menggambar popup wajib-isi, setiap frame.
    pub fn hold_prompt(&mut self) {
        self.held = true;
    }
}

impl DuCADApp {
    pub fn ui_lock(&self) -> UiLock {
        let deleting_account =
            self.account_drawer_open && self.account.is_some() && self.cloud.confirm_account_delete;
        if self.alert_modal.is_open
            || self.recovery.open
            || self.save_flow.dialog_open()
            || deleting_account
        {
            return UiLock::Dialog;
        }
        // Layar penuh di atas kanvas: popup kanvas di baliknya tidak terlihat.
        if self.drawing_sheet_state.is_open || self.brief.ui.open {
            return UiLock::None;
        }
        if self.ui_lock.prompt || self.rename_popup_open {
            return UiLock::Prompt;
        }
        if self.tool_hud_open() {
            return UiLock::ToolHud;
        }
        UiLock::None
    }

    /// HUD/panel tool yang harus diselesaikan (Terapkan/Batal) sedang terbuka.
    ///
    /// Tool yang TIDAK bisa memilih objeknya lewat kanvas baru dihitung setelah
    /// punya sasaran; kalau tidak, pengguna terkunci tanpa cara memilih.
    fn tool_hud_open(&self) -> bool {
        let has_face = self.active_face.is_some() || !self.selected_faces.is_empty();
        let has_body = !self.selected_bodies.is_empty();
        let has_sketch = !self.selected.is_empty();
        let by_tool = match self.tool {
            // Sasaran dipilih lewat kanvas, atau tidak butuh sasaran.
            ToolKind::Shell
            | ToolKind::Loft
            | ToolKind::Sweep
            | ToolKind::DatumPlane
            | ToolKind::Text
            | ToolKind::Helix
            | ToolKind::History => true,
            ToolKind::Revolve => has_sketch || self.active_face.is_some(),
            ToolKind::HoleWizard => self.active_face.is_some(),
            ToolKind::DraftAngle => has_face,
            ToolKind::SplitBody => has_body || self.active_face.is_some(),
            ToolKind::Rib => has_body || self.active_face.is_some() || has_sketch,
            ToolKind::Boolean => self.selected_bodies.len() >= 2,
            ToolKind::Pattern if self.is_sketching => has_sketch,
            ToolKind::Pattern => has_body,
            _ => false,
        };
        by_tool || self.body_tools.open.is_some() || self.direct_tools.open.is_some()
    }

    /// Untuk `.enabled(..)` pada bar, rail, drawer, dan jendela.
    pub fn chrome_enabled(&self) -> bool {
        !self.ui_lock().locks_chrome()
    }

    /// Untuk `.enabled(..)` pada kontrol kamera (view cube, zoom).
    pub fn camera_controls_enabled(&self) -> bool {
        !self.ui_lock().locks_camera()
    }

    /// Klik di kanvas tidak boleh menyeleksi atau memulai sesuatu.
    pub fn canvas_selection_locked(&self) -> bool {
        self.ui_lock().locks_selection() || self.ui_lock.press_locked
    }

    /// Widget kanvas (pill, handle, gizmo) terkunci, kecuali miliknya prompt
    /// yang sedang menunggu (`owns_prompt`).
    pub(crate) fn overlay_locked(&self, owns_prompt: bool) -> bool {
        match self.ui_lock() {
            UiLock::Dialog => true,
            UiLock::Prompt => !owns_prompt,
            _ => false,
        }
    }

    /// Gizmo yang memulai operasi sendiri (push-pull, extrude, pindah body)
    /// juga terkunci di tengah tool lain: kalau tidak, dua operasi tertunda.
    pub(crate) fn gizmo_locked(&self, owns_prompt: bool) -> bool {
        self.overlay_locked(owns_prompt) || (!owns_prompt && self.tool_hud_open())
    }

    /// Fillet/chamfer vertex sedang menunggu nilai. Rusuk/sudut yang baru
    /// diklik (radius 0) masih sekadar seleksi.
    pub(crate) fn vertex_round_pending(&self) -> bool {
        self.active_vertex.is_some()
            && (self.vertex_gizmo_dimension_editing
                || self.vertex_gizmo_radius.abs() >= Self::ROUND_SHARP_MM)
    }

    pub(crate) fn edge_round_pending(&self) -> bool {
        self.active_edge.is_some()
            && (self.edge_gizmo_dimension_editing
                || self.edge_gizmo_radius.abs() >= Self::ROUND_SHARP_MM)
    }

    /// Awal frame kanvas: catat apakah tekanan pointer dimulai saat terkunci.
    pub(crate) fn ui_lock_begin_canvas(&mut self, ctx: &egui::Context) {
        let (pressed, active) = ctx.input(|i| {
            (i.pointer.any_pressed(), i.pointer.any_down() || i.pointer.any_released())
        });
        if pressed {
            self.ui_lock.press_locked = self.ui_lock().locks_selection();
        } else if !active {
            self.ui_lock.press_locked = false;
        }
        self.ui_lock.held = false;
    }

    /// Setelah semua popup kanvas tergambar, sebelum chrome digambar.
    pub(crate) fn ui_lock_end_canvas(&mut self, ctx: &egui::Context) {
        let held = self.ui_lock.held;
        // Popup yang ditutup input frame ini masih tercatat; gambar sekali lagi
        // supaya redupnya langsung hilang.
        if held != self.ui_lock.prompt || (held && ctx.input(|i| !i.events.is_empty())) {
            ctx.request_repaint();
        }
        self.ui_lock.prompt = held;
        self.publish_ui_lock(ctx);
        let locked = self.ui_lock().locks_chrome();
        if locked && !self.ui_lock.chrome_was_locked {
            self.plane_menu_open = false;
        }
        self.ui_lock.chrome_was_locked = locked;
    }

    pub(crate) fn publish_ui_lock(&self, ctx: &egui::Context) {
        let lock = self.ui_lock();
        ducad_ui::set_ui_lock(
            ctx,
            ducad_ui::UiLockFlags {
                chrome: lock.locks_chrome(),
                tool_panels: lock.locks_selection(),
            },
        );
    }
}

/// Lapisan widget kanvas yang bisa diredupkan tanpa memengaruhi pemilik prompt.
/// Id-nya eksplisit supaya id handle tetap sama saat keadaan kunci berubah.
pub(crate) fn overlay_layer(
    ui: &mut egui::Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    locked: bool,
) -> egui::Ui {
    let id = ui.scope_id().with(("ducad-overlay-layer", salt));
    let mut layer = ui.new_child(egui::UiBuilder::new().scope_id(id).max_rect(ui.max_rect()));
    if locked {
        layer.disable();
    }
    layer
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::viewport::world_to_screen_pos;
    use ducad_kernel::PickRay;
    use ducad_ui::PrimitiveKind;
    use eframe::App as _;
    use egui::{pos2, Pos2};

    const SCREEN: egui::Rect =
        egui::Rect { min: Pos2::ZERO, max: Pos2 { x: 1600.0, y: 900.0 } };

    /// Menjalankan `ui()` UTUH tanpa GPU, jadi hit-test antar lapisan ikut teruji.
    struct Rig {
        app: DuCADApp,
        ctx: egui::Context,
        frame: eframe::Frame,
        time: f64,
        screen: egui::Rect,
    }

    impl Rig {
        fn new(app: DuCADApp) -> Self {
            Self::with_screen(app, SCREEN)
        }

        fn with_screen(app: DuCADApp, screen: egui::Rect) -> Self {
            let mut r = Self {
                app,
                ctx: egui::Context::default(),
                frame: eframe::Frame::_new_kittest(),
                time: 0.0,
                screen,
            };
            // Font & gaya asli: lebar HUD harus sama dengan di aplikasi.
            ducad_ui::apply_theme(&r.ctx, ducad_ui::ThemeMode::Dark);
            r.settle();
            r
        }

        fn step(&mut self, events: Vec<egui::Event>) {
            // Jeda besar: ketukan beruntun tidak terbaca sebagai klik ganda.
            self.time += 0.2;
            let input = egui::RawInput {
                screen_rect: Some(self.screen),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let (app, frame) = (&mut self.app, &mut self.frame);
            let mut out = self.ctx.run_ui(input, |ui| app.ui(ui, frame));
            out.textures_delta.clear();
        }

        fn settle(&mut self) {
            for _ in 0..3 {
                self.step(vec![]);
            }
        }

        fn click(&mut self, pos: Pos2) {
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            self.step(vec![egui::Event::PointerMoved(pos)]);
            self.step(vec![button(true)]);
            self.step(vec![button(false)]);
            self.step(vec![]);
        }

        fn key(&mut self, key: egui::Key, modifiers: egui::Modifiers) {
            self.step(vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }]);
            self.step(vec![]);
        }

        fn area(&self, id: &str) -> egui::Rect {
            self.ctx
                .memory(|m| m.area_rect(egui::Id::unique(id)))
                .unwrap_or_else(|| panic!("area {id} tidak tergambar"))
        }

        /// Klik kisi titik di atas sebuah area.
        fn click_all_over(&mut self, id: &str) {
            let r = self.area(id).shrink(6.0);
            let (nx, ny) = ((r.width() / 40.0).ceil().max(1.0), (r.height() / 35.0).ceil().max(1.0));
            for iy in 0..ny as usize {
                for ix in 0..nx as usize {
                    let f = egui::vec2((ix as f32 + 0.5) / nx, (iy as f32 + 0.5) / ny);
                    self.click(r.min + r.size() * f);
                }
            }
        }
    }

    fn app_with_face() -> (DuCADApp, ducad_core::BodyId) {
        let mut app = DuCADApp::new_for_test();
        app.sync_kernel_ops = true;
        app.create_primitive(PrimitiveKind::Box, [30.0, 30.0, 30.0], [0.0; 3], true);
        let id = app.model.geometry.iter().next().expect("body").0;
        let ray = PickRay { origin: (0.0, 0.0, 100.0), dir: (0.0, 0.0, -1.0) };
        let hit = ducad_kernel::pick_face_details(&app.model.geometry[id].shape, ray).expect("face");
        app.set_tool(ToolKind::Select);
        app.selected_bodies.clear();
        app.active_face = Some((id, ray, hit));
        (app, id)
    }

    fn staged_face_rig() -> (Rig, ducad_core::BodyId) {
        let (app, id) = app_with_face();
        let mut rig = Rig::new(app);
        assert_eq!(rig.app.ui_lock(), UiLock::None, "seleksi saja tidak mengunci");
        rig.app.extruding_face_from_gizmo = true;
        rig.app.face_gizmo_distance = 10.0;
        rig.app.stage_face_gizmo_extrusion();
        rig.settle();
        assert_eq!(rig.app.ui_lock(), UiLock::Prompt);
        (rig, id)
    }

    fn volume(app: &DuCADApp, id: ducad_core::BodyId) -> f64 {
        app.model.geometry[id].shape.volume()
    }

    #[test]
    fn levels_and_priority() {
        let mut app = DuCADApp::new_for_test();
        assert_eq!(app.ui_lock(), UiLock::None);
        for tool in [ToolKind::Shell, ToolKind::Loft, ToolKind::Sweep, ToolKind::DatumPlane, ToolKind::Text, ToolKind::Helix, ToolKind::History] {
            app.tool = tool;
            assert_eq!(app.ui_lock(), UiLock::ToolHud, "{tool:?}");
        }
        // Tanpa sasaran, tool ini tidak boleh mengurung pengguna.
        for tool in [ToolKind::Boolean, ToolKind::Pattern, ToolKind::SplitBody, ToolKind::DraftAngle, ToolKind::Rib, ToolKind::Revolve, ToolKind::HoleWizard, ToolKind::Select, ToolKind::Line] {
            app.tool = tool;
            assert_eq!(app.ui_lock(), UiLock::None, "{tool:?}");
        }
        app.tool = ToolKind::Shell;
        app.ui_lock.prompt = true;
        assert_eq!(app.ui_lock(), UiLock::Prompt);
        assert!(!app.ui_lock().locks_camera());
        app.alert_modal.is_open = true;
        assert_eq!(app.ui_lock(), UiLock::Dialog);
        assert!(app.ui_lock().locks_camera());

        let mut app = DuCADApp::new_for_test();
        app.rename_popup_open = true;
        assert_eq!(app.ui_lock(), UiLock::Prompt);
        app.rename_popup_open = false;
        app.recovery.open = true;
        assert_eq!(app.ui_lock(), UiLock::Dialog);
    }

    #[test]
    fn target_dependent_tools_lock_once_selected() {
        let (mut app, _) = app_with_face();
        for tool in [ToolKind::SplitBody, ToolKind::DraftAngle, ToolKind::Rib, ToolKind::Revolve, ToolKind::HoleWizard] {
            app.tool = tool;
            assert_eq!(app.ui_lock(), UiLock::ToolHud, "{tool:?}");
        }
    }

    /// Skenario laporan: popup push-pull terbuka, klik bar mana pun tidak berefek.
    #[test]
    fn staged_push_pull_blocks_all_chrome() {
        let (mut rig, id) = staged_face_rig();
        let v0 = volume(&rig.app, id);
        for area in ["ducad-left-toolbar-area", "ducad-right-rail", "ducad-context-action-bar-area", "ducad-topbar-area"] {
            rig.click_all_over(area);
            assert_eq!(rig.app.tool, ToolKind::Select, "{area}");
            assert!(rig.app.face_gizmo_staged, "{area}: operasi harus tetap menunggu");
            assert!(rig.app.active_face.is_some(), "{area}: seleksi tidak boleh hilang (klik tembus)");
            assert_eq!(rig.app.ui_lock(), UiLock::Prompt, "{area}");
        }
        assert!(!rig.app.items_drawer_open && !rig.app.chat.panel.open && !rig.app.account_drawer_open);
        assert_eq!(volume(&rig.app, id), v0);

        // Klik kanvas kosong juga tidak melepas seleksi.
        rig.click(pos2(250.0, 700.0));
        assert!(rig.app.face_gizmo_staged && rig.app.active_face.is_some());
    }

    /// Pembanding: tanpa popup, klik yang sama MEMANG berefek (tes di atas tidak hampa).
    #[test]
    fn chrome_reacts_when_nothing_is_pending() {
        let (app, _) = app_with_face();
        let mut rig = Rig::new(app);
        let r = rig.area("ducad-left-toolbar-area").shrink(6.0);
        let mut reacted = false;
        let mut y = r.top();
        while y < r.bottom() && !reacted {
            rig.click(pos2(r.center().x, y));
            reacted = rig.app.tool != ToolKind::Select || rig.app.is_sketching || rig.app.active_face.is_none()
                || egui::Popup::is_any_open(&rig.ctx);
            y += 12.0;
        }
        assert!(reacted);
    }

    #[test]
    fn enter_commits_and_unlocks() {
        let (mut rig, id) = staged_face_rig();
        let v0 = volume(&rig.app, id);
        rig.key(egui::Key::Enter, egui::Modifiers::NONE);
        rig.settle();
        assert!(!rig.app.face_gizmo_staged);
        assert!(volume(&rig.app, id) > v0 + 1.0, "tarik sisi diterapkan");
        assert_eq!(rig.app.ui_lock(), UiLock::None);
    }

    #[test]
    fn check_button_still_works_while_locked() {
        let (mut rig, id) = staged_face_rig();
        let v0 = volume(&rig.app, id);
        // Centang ada di kanan pill; sapu ke kanan sampai kena (sebelum silang).
        let hit = rig.app.active_face.as_ref().unwrap().2.clone();
        let a = hit.gizmo_anchor();
        let top = glam::Vec3::new(a.0 as f32, a.1 as f32, a.2 as f32 + 10.0);
        let pill = world_to_screen_pos(&rig.app.camera, SCREEN, top).unwrap() + egui::vec2(0.0, -32.0);
        let mut dx = 20.0;
        while rig.app.face_gizmo_staged && dx < 160.0 {
            rig.click(pill + egui::vec2(dx, 0.0));
            dx += 8.0;
        }
        assert!(volume(&rig.app, id) > v0 + 1.0, "centang harus menerapkan, dx={dx}");
        rig.settle();
        assert_eq!(rig.app.ui_lock(), UiLock::None);
    }

    /// Mengetik ukuran lalu mengetuk centang = mengetik lalu Enter.
    #[test]
    fn check_button_applies_the_typed_value() {
        let (mut rig, id) = staged_face_rig();
        // Tinggi 30 ditarik +10; pengguna mengetik ukuran hasil 50.
        rig.app.face_gizmo_dimension_editing = true;
        rig.app.face_gizmo_edit_input = "50".to_string();
        rig.settle();
        let hit = rig.app.active_face.as_ref().unwrap().2.clone();
        let a = hit.gizmo_anchor();
        let top = glam::Vec3::new(a.0 as f32, a.1 as f32, a.2 as f32 + 10.0);
        let pill = world_to_screen_pos(&rig.app.camera, SCREEN, top).unwrap() + egui::vec2(0.0, -32.0);
        let mut dx = 20.0;
        while rig.app.face_gizmo_staged && dx < 160.0 {
            rig.click(pill + egui::vec2(dx, 0.0));
            dx += 8.0;
        }
        let v = volume(&rig.app, id);
        assert!((v - 30.0 * 30.0 * 50.0).abs() < 1.0, "volume {v}, seharusnya tinggi 50");
    }

    /// Sama untuk tombol Terapkan pada HUD fillet rusuk.
    #[test]
    fn edge_apply_button_uses_the_typed_radius() {
        let (mut app, id) = app_with_face();
        app.active_face = None;
        let v0 = volume(&app, id);
        let ray = PickRay { origin: (-40.0, -40.0, 15.0), dir: (1.0, 1.0, 0.0) };
        app.active_edge = Some((id, ray, (-15.0, -15.0, 15.0)));
        app.edge_gizmo_radius = 3.0;
        app.edge_gizmo_dimension_editing = true;
        app.edge_gizmo_edit_input = "5".to_string();
        let mut rig = Rig::new(app);
        assert_eq!(rig.app.ui_lock(), UiLock::Prompt);
        // Sapu dari kanan ke kiri.
        let r = rig.area("ducad-hud-rounding-banner");
        let mut x = r.right() - 4.0;
        // Lewati tombol Batal (membatalkan = volume tetap), cari Terapkan.
        while volume(&rig.app, id) == v0 && x > r.center().x {
            rig.app.active_edge = Some((id, ray, (-15.0, -15.0, 15.0)));
            rig.app.edge_gizmo_radius = 3.0;
            rig.app.edge_gizmo_dimension_editing = true;
            rig.app.edge_gizmo_edit_input = "5".to_string();
            rig.step(vec![]);
            rig.click(pos2(x, r.center().y));
            x -= 10.0;
        }
        let removed = v0 - volume(&rig.app, id);
        let expected = (1.0 - std::f64::consts::FRAC_PI_4) * 25.0 * 30.0;
        assert!((removed - expected).abs() < 1.0, "terbuang {removed}, seharusnya {expected} (r=5)");
    }

    /// Di tengah tool lain, handle push-pull tidak boleh memulai operasi kedua.
    #[test]
    fn push_pull_handle_is_locked_while_tool_hud_is_open() {
        for (tool, starts) in [(ToolKind::Select, true), (ToolKind::Shell, false)] {
            let (mut app, _) = app_with_face();
            app.tool = tool;
            let mut rig = Rig::new(app);
            let hit = rig.app.active_face.as_ref().unwrap().2.clone();
            let a = hit.gizmo_anchor();
            let at = glam::Vec3::new(a.0 as f32, a.1 as f32, a.2 as f32 + 18.0);
            let from = world_to_screen_pos(&rig.app.camera, SCREEN, at).unwrap();
            rig.step(vec![egui::Event::PointerMoved(from)]);
            rig.step(vec![egui::Event::PointerButton {
                pos: from,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }]);
            for i in 1..5 {
                rig.step(vec![egui::Event::PointerMoved(from - egui::vec2(0.0, 12.0 * i as f32))]);
            }
            assert_eq!(rig.app.extruding_face_from_gizmo, starts, "{tool:?}");
        }
    }

    #[test]
    fn escape_cancels_and_unlocks() {
        let (mut rig, id) = staged_face_rig();
        let v0 = volume(&rig.app, id);
        rig.key(egui::Key::Escape, egui::Modifiers::NONE);
        rig.settle();
        assert!(!rig.app.face_gizmo_staged);
        assert_eq!(volume(&rig.app, id), v0);
        assert_eq!(rig.app.ui_lock(), UiLock::None);
    }

    #[test]
    fn camera_free_and_shortcuts_blocked_while_pending() {
        let (mut rig, id) = staged_face_rig();
        let v0 = volume(&rig.app, id);
        let d0 = rig.app.camera.distance;
        rig.step(vec![egui::Event::PointerMoved(pos2(300.0, 650.0))]);
        rig.step(vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, 120.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        }]);
        rig.settle();
        assert_ne!(rig.app.camera.distance, d0, "zoom tetap boleh");
        rig.key(egui::Key::Z, egui::Modifiers::COMMAND);
        rig.key(egui::Key::K, egui::Modifiers::COMMAND);
        assert!(rig.app.model.geometry.get(id).is_some(), "undo terkunci");
        assert_eq!(volume(&rig.app, id), v0);
        assert!(!rig.app.palette.is_open());
        assert!(rig.app.face_gizmo_staged);
    }

    /// Kotak angka kecil: klik di luar menutupnya tanpa sekaligus menekan yang diklik.
    #[test]
    fn value_box_closes_on_outside_click_without_side_effect() {
        use ducad_sketch::Entity;
        let mut app = DuCADApp::new_for_test();
        app.enter_sketching();
        let c = app.sketch_mut().entities.insert(Entity::circle(glam::DVec2::ZERO, 20.0));
        app.selected.insert(c);
        app.editing_dimension_entity = Some(c);
        app.editing_dimension_input = "20".into();
        let mut rig = Rig::new(app);
        assert_eq!(rig.app.ui_lock(), UiLock::Prompt);
        let bar = rig.area("ducad-left-toolbar-area");
        rig.click(bar.center());
        rig.settle();
        assert_eq!(rig.app.tool, ToolKind::Select, "klik penutup tidak memilih tool");
        assert_eq!(rig.app.editing_dimension_entity, None);
        assert_eq!(rig.app.ui_lock(), UiLock::None);

        rig.app.editing_dimension_entity = Some(c);
        rig.settle();
        rig.click(pos2(250.0, 750.0));
        rig.settle();
        assert_eq!(rig.app.editing_dimension_entity, None);
        assert!(rig.app.selected.contains(&c), "klik penutup di kanvas tidak mengubah seleksi");
    }

    /// Flag basi tanpa popup yang tergambar tidak boleh mengurung pengguna.
    #[test]
    fn stale_flag_does_not_lock() {
        let mut app = DuCADApp::new_for_test();
        app.face_gizmo_staged = true;
        app.editing_body_dim_axis = Some(1);
        app.editing_hole_ruler_idx = Some(0);
        let rig = Rig::new(app);
        assert_eq!(rig.app.ui_lock(), UiLock::None);
    }

    /// Shell: toolbar terkunci, tetapi face di kanvas tetap bisa dipilih.
    #[test]
    fn shell_locks_toolbar_but_allows_face_pick() {
        let (mut app, _) = app_with_face();
        app.active_face = None;
        app.set_tool(ToolKind::Shell);
        let mut rig = Rig::new(app);
        assert_eq!(rig.app.ui_lock(), UiLock::ToolHud);
        rig.click_all_over("ducad-left-toolbar-area");
        assert_eq!(rig.app.tool, ToolKind::Shell);
        let p = world_to_screen_pos(&rig.app.camera, SCREEN, glam::Vec3::ZERO).unwrap();
        rig.click(p);
        assert_eq!(rig.app.selected_faces.len(), 1, "face harus bisa dipilih");
    }

    /// iPad tidak punya Esc: tiap HUD tool yang mengunci harus bisa dibatalkan
    /// dengan ketukan pada HUD-nya sendiri.
    #[test]
    fn every_locking_hud_has_a_cancel_button() {
        // Desktop, iPad lanskap, iPad potret.
        for (w, h) in [(1600.0, 900.0), (1180.0, 820.0), (820.0, 1180.0)] {
            check_cancel_buttons(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(w, h)));
        }
    }

    fn check_cancel_buttons(screen: egui::Rect) {
        for (tool, hud, with_face) in [
            (ToolKind::Shell, "ducad-hud-shell-banner", false),
            (ToolKind::Shell, "ducad-hud-shell-banner", true),
            (ToolKind::Rib, "ducad-hud-rib-banner", true),
            (ToolKind::DraftAngle, "ducad-hud-draft-banner", true),
            (ToolKind::SplitBody, "ducad-hud-split-banner", true),
            (ToolKind::Revolve, "ducad-hud-revolve-banner", true),
            (ToolKind::Loft, "ducad-hud-loft-banner", false),
            (ToolKind::Sweep, "ducad-hud-sweep-banner", false),
            (ToolKind::DatumPlane, "ducad-hud-datum-plane-banner", false),
            (ToolKind::Pattern, "ducad-hud-pattern-banner", true),
            (ToolKind::Boolean, "ducad-hud-boolean-banner", true),
        ] {
            let (mut app, id) = app_with_face();
            let face = app.active_face.take();
            app.set_tool(tool);
            if with_face {
                app.active_face = face;
                app.selected_bodies.insert(id);
            }
            // Sasaran Pattern di mode sketsa adalah entitas, bukan body.
            if tool == ToolKind::Pattern {
                app.is_sketching = false;
            }
            // Boolean baru mengunci setelah dua body terpilih.
            if tool == ToolKind::Boolean {
                app.create_primitive(PrimitiveKind::Box, [10.0, 10.0, 10.0], [60.0, 0.0, 0.0], true);
                app.set_tool(tool);
                app.selected_bodies = app.model.geometry.iter().map(|(b, _)| b).collect();
            }
            let bodies = app.model.geometry.len();
            let mut rig = Rig::with_screen(app, screen);
            assert_eq!(rig.app.ui_lock(), UiLock::ToolHud, "{tool:?}");
            let r = rig.area(hud);
            assert!(screen.contains_rect(r), "{tool:?}: HUD keluar layar {r:?}");
            // HUD yang tidak muat: geser isinya sampai ujung kanan.
            rig.step(vec![egui::Event::PointerMoved(r.center())]);
            for _ in 0..4 {
                rig.step(vec![egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(-400.0, 0.0),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                    modifiers: egui::Modifiers::NONE,
                }]);
            }
            rig.settle();
            // Batal adalah tombol paling kanan.
            let mut x = r.right() - 4.0;
            while rig.app.tool == tool && x > r.left() {
                rig.click(pos2(x, r.center().y));
                x -= 10.0;
            }
            assert_eq!(rig.app.tool, ToolKind::Select, "{tool:?} harus bisa dibatalkan di {screen:?}");
            assert!(rig.app.model.geometry.get(id).is_some());
            assert_eq!(rig.app.model.geometry.len(), bodies, "{tool:?}: tidak ada yang dieksekusi");
        }
    }

    #[test]
    fn alert_blocks_everything_until_dismissed() {
        let (app, _) = app_with_face();
        let mut rig = Rig::new(app);
        rig.app.alert_modal.show_error("Judul", "Pesan", vec![]);
        rig.settle();
        rig.click_all_over("ducad-left-toolbar-area");
        rig.click(pos2(250.0, 750.0));
        assert!(rig.app.alert_modal.is_open);
        assert_eq!(rig.app.tool, ToolKind::Select);
        assert!(rig.app.active_face.is_some());
        rig.key(egui::Key::Escape, egui::Modifiers::NONE);
        assert!(!rig.app.alert_modal.is_open);
        assert_eq!(rig.app.ui_lock(), UiLock::None);
    }
}
