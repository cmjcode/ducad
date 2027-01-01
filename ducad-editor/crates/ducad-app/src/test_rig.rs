//! Menjalankan `ui()` utuh tanpa jendela untuk tes interaksi.

use eframe::{egui, App as _};
use egui::Pos2;

use crate::app::DuCADApp;

pub(crate) const SCREEN: egui::Rect =
    egui::Rect { min: Pos2::ZERO, max: Pos2 { x: 1600.0, y: 900.0 } };

/// Menjalankan `ui()` UTUH tanpa GPU, jadi hit-test antar lapisan ikut teruji.
pub(crate) struct Rig {
    pub(crate) app: DuCADApp,
    pub(crate) ctx: egui::Context,
    pub(crate) frame: eframe::Frame,
    pub(crate) time: f64,
    pub(crate) screen: egui::Rect,
    /// Jarak waktu antar frame (detik).
    pub(crate) dt: f64,
}

impl Rig {
    pub(crate) fn new(app: DuCADApp) -> Self {
        Self::with_screen(app, SCREEN)
    }

    pub(crate) fn with_screen(app: DuCADApp, screen: egui::Rect) -> Self {
        let mut r = Self {
            app,
            ctx: egui::Context::default(),
            frame: eframe::Frame::_new_kittest(),
            time: 0.0,
            screen,
            // Jeda besar: ketukan beruntun tidak terbaca sebagai klik ganda.
            dt: 0.2,
        };
        // Font & gaya asli: lebar HUD harus sama dengan di aplikasi.
        ducad_ui::apply_theme(&r.ctx, ducad_ui::ThemeMode::Dark);
        r.settle();
        r
    }

    pub(crate) fn step(&mut self, events: Vec<egui::Event>) {
        self.time += self.dt;
        let mut input = egui::RawInput {
            screen_rect: Some(self.screen),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        self.app.raw_input_hook(&self.ctx, &mut input);
        let (app, frame) = (&mut self.app, &mut self.frame);
        let mut out = self.ctx.run_ui(input, |ui| app.ui(ui, frame));
        out.textures_delta.clear();
    }

    pub(crate) fn settle(&mut self) {
        for _ in 0..3 {
            self.step(vec![]);
        }
    }

    pub(crate) fn click(&mut self, pos: Pos2) {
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

    pub(crate) fn key(&mut self, key: egui::Key, modifiers: egui::Modifiers) {
        self.step(vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }]);
        self.step(vec![]);
    }

    pub(crate) fn area(&self, id: &str) -> egui::Rect {
        self.ctx
            .memory(|m| m.area_rect(egui::Id::unique(id)))
            .unwrap_or_else(|| panic!("area {id} tidak tergambar"))
    }

    /// Klik kisi titik di atas sebuah area.
    pub(crate) fn click_all_over(&mut self, id: &str) {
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
