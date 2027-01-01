//! Tata letak layar seukuran ponsel: satu lembar untuk semua laci dan panel,
//! dan tempat bilah bawah di antara lembar, strip alat, dan keyboard.

use eframe::egui;
use ducad_ui::{BottomSheet, Detent, LayoutClass, PhoneOverlay};

use crate::app::DuCADApp;

/// Jarak bilah mengambang dari tepi layar dan dari satu sama lain.
const GAP: f32 = 8.0;

/// Laci dan panel yang di ponsel bergantian memakai satu lembar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetKind {
    Items,
    Planes,
    FeatureTree,
    Assembly,
    Draft,
    Cmf,
    Lighting,
    Checks,
    Sim,
    Industry,
    Review,
    Verify,
    Mass,
    Account,
    Chat,
}

impl SheetKind {
    const ALL: [Self; 15] = [
        Self::Items,
        Self::Planes,
        Self::FeatureTree,
        Self::Assembly,
        Self::Draft,
        Self::Cmf,
        Self::Lighting,
        Self::Checks,
        Self::Sim,
        Self::Industry,
        Self::Review,
        Self::Verify,
        Self::Mass,
        Self::Account,
        Self::Chat,
    ];

    /// Laci dibuka setengah supaya kanvas tetap tampak; panel padat penuh.
    fn initial(self) -> Detent {
        match self {
            Self::Items
            | Self::Planes
            | Self::FeatureTree
            | Self::Assembly
            | Self::Draft
            | Self::Cmf
            | Self::Lighting
            | Self::Checks => Detent::Half,
            _ => Detent::Full,
        }
    }
}

/// Tempat chrome frame ini di dalam ruang kerja.
#[derive(Clone, Copy, Debug)]
pub struct PhoneBars {
    /// Ruang di samping lembar lanskap; selebar layar di potret.
    pub work: egui::Rect,
    /// Tepi bawah jendela di bawah header; status turun ke bawahnya.
    pub top: f32,
    /// Lembar memenuhi layar: status dan kubus pandang tidak digambar.
    pub covered: bool,
    /// Tepi bawah strip alat; `None` = disembunyikan.
    pub strip_bottom: Option<f32>,
    /// Tepi bawah bilah konteks dan tumpukan di atasnya; `None` = tertutup.
    pub float_bottom: Option<f32>,
}

/// Menggambar laci sebagai panel mengambang, atau sebagai lembar di ponsel.
pub struct PanelHost {
    pub ctx: egui::Context,
    pub enabled: bool,
}

pub struct PanelOut<R> {
    pub inner: R,
    pub rect: egui::Rect,
}

impl PanelHost {
    pub fn show<R>(
        &self,
        id: &str,
        pos: egui::Pos2,
        pivot: egui::Align2,
        add: impl FnOnce(&mut egui::Ui) -> R,
    ) -> PanelOut<R> {
        if ducad_ui::ChromeLayout::of(&self.ctx).is_phone_sized() {
            let (inner, _) = BottomSheet::show(&self.ctx, id, self.enabled, add);
            return PanelOut { inner, rect: BottomSheet::rect(&self.ctx) };
        }
        let out = egui::Area::new(egui::Id::unique(id))
            .enabled(self.enabled)
            .fixed_pos(pos)
            .pivot(pivot)
            .order(egui::Order::Foreground)
            .show(&self.ctx, add);
        PanelOut { inner: out.inner, rect: out.response.rect }
    }
}

impl DuCADApp {
    fn sheet_flag(&mut self, kind: SheetKind) -> &mut bool {
        match kind {
            SheetKind::Items => &mut self.items_drawer_open,
            SheetKind::Planes => &mut self.planes_drawer_open,
            SheetKind::FeatureTree => &mut self.feature_tree_drawer_open,
            SheetKind::Assembly => &mut self.assembly_drawer_open,
            SheetKind::Draft => &mut self.draft_config.enabled,
            SheetKind::Cmf => &mut self.cmf_drawer_open,
            SheetKind::Lighting => &mut self.lighting_drawer_open,
            SheetKind::Checks => &mut self.checks.panel_open,
            SheetKind::Sim => &mut self.sim.panel_open,
            SheetKind::Industry => &mut self.industry.panel_open,
            SheetKind::Review => &mut self.review.panel_open,
            SheetKind::Verify => &mut self.verify.panel_open,
            SheetKind::Mass => &mut self.mass.panel_open,
            SheetKind::Account => &mut self.account_drawer_open,
            SheetKind::Chat => &mut self.chat.panel.open,
        }
    }

    fn close_sheet(&mut self, kind: SheetKind) {
        *self.sheet_flag(kind) = false;
        if kind == SheetKind::Lighting {
            self.studio_config.enabled = false;
        }
    }

    /// Di ponsel hanya satu laci terbuka: yang terakhir dibuka menang.
    /// Dipanggil sekali di awal frame, jadi semua jalur pembuka (menu, palet,
    /// pintasan, alat) ikut tanpa tahu soal lembar.
    pub fn sync_sheet(&mut self, ctx: &egui::Context) {
        if !self.layout.is_phone_sized() {
            if self.mobile.sheet.take().is_some() {
                BottomSheet::close(ctx);
            }
            return;
        }
        let current = self.mobile.sheet;
        if let Some(kind) = current.filter(|_| BottomSheet::dismissed(ctx)) {
            self.close_sheet(kind);
        }
        let open: Vec<SheetKind> =
            SheetKind::ALL.into_iter().filter(|k| *self.sheet_flag(*k)).collect();
        let active = open.iter().copied().find(|k| Some(*k) != current).or(open.first().copied());
        for kind in open.into_iter().filter(|k| Some(*k) != active) {
            self.close_sheet(kind);
        }
        self.mobile.sheet = active;
        let Some(kind) = active else {
            BottomSheet::close(ctx);
            return;
        };
        BottomSheet::open(ctx, egui::Id::unique(("ducad-sheet", kind as u8)), kind.initial());
        // Menyentuh kanvas berarti ingin melihatnya.
        let canvas_pressed = ctx
            .input(|i| i.pointer.primary_pressed().then(|| i.pointer.interact_pos()).flatten())
            .is_some_and(|p| ctx.layer_id_at(p).is_none_or(|l| l.order == egui::Order::Background));
        if canvas_pressed && BottomSheet::detent(ctx) == Detent::Half {
            BottomSheet::set_detent(ctx, Detent::Peek);
        }
    }

    /// Tinggi strip alat mendatar (tombol + margin bingkai).
    fn strip_height(&self) -> f32 {
        ducad_ui::rail_button_side(self.icon_size, self.layout.touch) + 8.0
    }

    /// Tanda di titik aktif yang digeser dari jari.
    pub fn show_offset_cursor(&self, ctx: &egui::Context) {
        let Some(p) = self.mobile.touches.lifted else { return };
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::unique("ducad-offset-cursor"),
        ));
        let stroke = egui::Stroke::new(1.5, ducad_ui::theme::ACCENT_ORANGE);
        painter.circle_stroke(p, 9.0, stroke);
        for d in [egui::vec2(1.0, 0.0), egui::vec2(0.0, 1.0)] {
            painter.line_segment([p - d * 16.0, p - d * 5.0], stroke);
            painter.line_segment([p + d * 5.0, p + d * 16.0], stroke);
        }
    }

    /// Susunan bilah ponsel; `None` di layar lebar.
    pub fn phone_bars(&self, ctx: &egui::Context) -> Option<PhoneBars> {
        let mut work = self.layout.content;
        let sheet = self.mobile.sheet.map(|_| BottomSheet::rect(ctx));
        let window = PhoneOverlay::last(ctx).window;
        let top = self.layout.sheet.top() - GAP;
        match self.layout.class {
            LayoutClass::Regular => None,
            LayoutClass::CompactHeight => {
                for side in [sheet, window].into_iter().flatten() {
                    work.max.x = work.max.x.min(side.left());
                }
                Some(PhoneBars {
                    work,
                    top,
                    covered: false,
                    strip_bottom: None,
                    float_bottom: Some(work.max.y - GAP),
                })
            }
            LayoutClass::Compact => {
                let top = window.map_or(top, |w| w.bottom());
                if let Some(sheet) = sheet.filter(|s| s.height() > ducad_ui::bottom_sheet::PEEK_HEIGHT) {
                    let covered = sheet.top() < top + 160.0;
                    return Some(PhoneBars { work, top, covered, strip_bottom: None, float_bottom: None });
                }
                let bottom = sheet.map_or(work.max.y, |s| s.top()) - GAP;
                // Saat mengetik ruangnya milik kanvas dan kotak angka.
                let strip_bottom = (!self.layout.keyboard).then_some(bottom);
                let float_bottom = strip_bottom.map_or(bottom, |b| b - self.strip_height() - GAP);
                // Jendela di atas dan dua bilah di bawah bisa menghabiskan layar
                // pendek; status dan kubus mengalah lebih dulu.
                let bars = 2.0 * (self.strip_height() + 2.0 * GAP);
                let covered = window.is_some() && float_bottom - bars - top < 90.0;
                Some(PhoneBars { work, top, covered, strip_bottom, float_bottom: Some(float_bottom) })
            }
        }
    }

    /// Keypad ringkas yang menempel di tepi layar ponsel mengurangi ruang
    /// chrome, sama seperti keyboard sistem.
    pub fn space_beside_keypad(&self, content: egui::Rect, window: egui::Vec2) -> egui::Rect {
        let Some(pad) = self.mobile.keyboard.rect() else { return content };
        let mut area = content;
        match ducad_ui::layout_class(window) {
            LayoutClass::Regular => {}
            LayoutClass::Compact => area.max.y = area.max.y.min(pad.top() - GAP),
            LayoutClass::CompactHeight => area.max.x = area.max.x.min(pad.left() - GAP),
        }
        area
    }

    pub fn open_topbar_panels(&self) -> Vec<ducad_ui::TopBarPanel> {
        use ducad_ui::{ItemsDrawerTab as Tab, TopBarPanel as P};
        let objects = self.items_drawer.active_tab == Tab::Objects || !self.is_sketching;
        [
            (P::Items, self.items_drawer_open && objects),
            (P::Style, self.items_drawer_open && !objects),
            (P::FeatureTree, self.feature_tree_drawer_open),
            (P::Planes, self.planes_drawer_open),
            (P::Assembly, self.assembly_drawer_open),
            (P::Cmf, self.cmf_drawer_open),
            (P::Lighting, self.lighting_drawer_open),
            (P::Draft, self.draft_config.enabled),
        ]
        .into_iter()
        .filter_map(|(p, on)| on.then_some(p))
        .collect()
    }

    pub fn toggle_topbar_panel(&mut self, panel: ducad_ui::TopBarPanel) {
        use ducad_ui::{ItemsDrawerTab as Tab, TopBarPanel as P};
        let open = !self.open_topbar_panels().contains(&panel);
        match panel {
            P::Items | P::Style => {
                self.items_drawer_open = open;
                let tab = if panel == P::Items { Tab::Objects } else { Tab::Properties };
                self.items_drawer.active_tab = tab;
            }
            P::FeatureTree => self.feature_tree_drawer_open = open,
            P::Planes => self.planes_drawer_open = open,
            P::Assembly => self.assembly_drawer_open = open,
            P::Cmf => self.cmf_drawer_open = open,
            P::Lighting => {
                self.lighting_drawer_open = open;
                self.studio_config.enabled = open;
            }
            P::Draft => self.draft_config.enabled = open,
        }
    }
}
