//! In-Canvas HUD & Floating Dimension Pills bergaya Shapr3D dengan Material Icons.
//!
//! Menampilkan widget HUD mengambang langsung di atas kanvas 3D:
//! tombol kapsul "Normal to Sketch", banner peringatan Section View,
//! badge dimensi in-situ, dan status seleksi mengambang di pojok kiri bawah kanvas.

use crate::theme::{
    pill_frame, ACCENT_BLUE, ACCENT_GREEN, ACCENT_ORANGE, BORDER_SUBTLE, TEXT_MUTED, TEXT_PRIMARY,
    TEXT_SECONDARY,
};
use ducad_i18n::t;
use egui::{
    Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Stroke, StrokeKind, Ui, Vec2,
};
use egui_icons::icons::{
    ICON_3D_ROTATION, ICON_CHECK, ICON_CLOSE, ICON_DRIVE_FILE_RENAME_OUTLINE, ICON_FOUNDATION,
    ICON_ERROR, ICON_INFO, ICON_LIGHTBULB_ON, ICON_LOCK, ICON_STRAIGHTEN, ICON_TEXTURE,
    ICON_WARNING,
};
use crate::theme::ACCENT_RED;

/// Tingkat keparahan satu pesan status di kanvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusLevel {
    Info,
    Warning,
    Error,
}

/// Satu pesan status aktif untuk [`CanvasHud::show_status_messages`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusMessage {
    pub id: u64,
    pub level: StatusLevel,
    pub text: String,
}

/// Aksi tombol konfirmasi gizmo yang menunggu nilai presisi (lihat
/// [`CanvasHud::render_gizmo_confirm_buttons`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GizmoConfirmAction {
    /// Terapkan nilai yang tampil.
    Commit,
    /// Batalkan operasi, model tidak berubah.
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StudioLightingPresetUi {
    CleanStudio,
    WarmShowcase,
    CoolTech,
    DramaticDark,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StudioHudAction {
    ToggleStudioMode,
    SetPreset(StudioLightingPresetUi),
    SetKeyIntensity(f32),
    SetFillIntensity(f32),
    SetRimIntensity(f32),
    SetSsaoIntensity(f32),
    ToggleFloorShadow,
    SetFloorShadowIntensity(f32),
    TurnOff,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ZebraHudAction {
    SetFrequency(f32),
    SetAngle(f32),
    SetBlend(f32),
    TurnOff,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DraftInspectionHudAction {
    SetPullDir([f32; 3]),
    SetTargetAngle(f32),
    SetBlend(f32),
    TurnOff,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RevolveHudAction {
    SetAngle(f64),
    ToggleReverse,
    Commit,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SweepHudAction {
    Commit,
    ResetProfile,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LoftHudAction {
    SetHeight(f64),
    AlignCentroids,
    DismissAlignmentDialog,
    ToggleFlip,
    Commit,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ShellHudAction {
    SetThickness(f64),
    /// Arah sisi yang dibuka saat belum ada face yang dipilih.
    SetDirection(ducad_kernel::Direction),
    ToggleVariableMode,
    Commit,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RibHudAction {
    SetThickness(f64),
    SetDepth(f64),
    SetDraftAngle(f64),
    SetAngle(f64),
    Commit,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DraftHudAction {
    SetAngle(f64),
    SetPullDir(DraftPullDir),
    Commit,
    Cancel,
}

/// Preset arah pull cetakan yang umum dipakai.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftPullDir {
    /// Arah +Z (atas) — paling umum untuk cetakan vertikal.
    PosZ,
    /// Arah -Z (bawah).
    NegZ,
    /// Arah +Y (depan).
    PosY,
    /// Arah -Y (belakang).
    NegY,
    /// Arah +X (kanan).
    PosX,
    /// Arah -X (kiri).
    NegX,
}

impl DraftPullDir {
    pub fn label(&self) -> &'static str {
        match self {
            Self::PosZ => "+Z (Atas)",
            Self::NegZ => "-Z (Bawah)",
            Self::PosY => "+Y (Depan)",
            Self::NegY => "-Y (Belakang)",
            Self::PosX => "+X (Kanan)",
            Self::NegX => "-X (Kiri)",
        }
    }

    /// Konversi ke komponen vektor (x, y, z)
    pub fn to_vec(&self) -> (f64, f64, f64) {
        match self {
            Self::PosZ => (0.0, 0.0, 1.0),
            Self::NegZ => (0.0, 0.0, -1.0),
            Self::PosY => (0.0, 1.0, 0.0),
            Self::NegY => (0.0, -1.0, 0.0),
            Self::PosX => (1.0, 0.0, 0.0),
            Self::NegX => (-1.0, 0.0, 0.0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SplitMode {
    #[default]
    SplitBody,
    SplitFace,
}

impl SplitMode {
    pub fn label(&self) -> String {
        match self {
            Self::SplitBody => t!("popup-split-mode-body"),
            Self::SplitFace => t!("popup-split-mode-face"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SplitPlaneKind {
    #[default]
    XY,
    XZ,
    YZ,
    PickedFace,
}

impl SplitPlaneKind {
    pub fn label(&self) -> String {
        match self {
            Self::XY => t!("popup-split-plane-xy"),
            Self::XZ => t!("popup-split-plane-xz"),
            Self::YZ => t!("popup-split-plane-yz"),
            Self::PickedFace => t!("popup-split-plane-face"),
        }
    }

    pub fn default_normal(&self) -> (f64, f64, f64) {
        match self {
            Self::XY => (0.0, 0.0, 1.0),
            Self::XZ => (0.0, 1.0, 0.0),
            Self::YZ => (1.0, 0.0, 0.0),
            Self::PickedFace => (0.0, 0.0, 1.0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SplitHudAction {
    SetMode(SplitMode),
    SetPlane(SplitPlaneKind),
    SetOffset(f64),
    Commit,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DatumPlaneMode {
    #[default]
    Offset,
    Angled,
    ThreePoints,
    /// Paritas 1.4: bidang tengah di antara dua bidang/face datar sejajar.
    Midplane,
    /// Paritas 1.4: tegak lurus edge di titik klik pada edge itu.
    Perpendicular,
    /// Paritas 1.4: singgung face silinder pada sudut tertentu.
    Tangent,
    /// Paritas 1.4: normal terhadap edge pada pecahan panjangnya.
    AlongPath,
    /// Paritas 1.4: melalui dua edge lurus sebidang.
    TwoEdges,
}

impl DatumPlaneMode {
    /// Mode yang datang dari Paritas 1.4 (dipilih lewat combo "lainnya").
    pub const EXTRA: [DatumPlaneMode; 5] = [
        DatumPlaneMode::Midplane,
        DatumPlaneMode::Perpendicular,
        DatumPlaneMode::Tangent,
        DatumPlaneMode::AlongPath,
        DatumPlaneMode::TwoEdges,
    ];

    pub fn label(&self) -> String {
        match self {
            Self::Offset => t!("datum-mode-offset"),
            Self::Angled => t!("datum-mode-angled"),
            Self::ThreePoints => t!("datum-mode-3point"),
            Self::Midplane => t!("datum-mode-midplane"),
            Self::Perpendicular => t!("datum-mode-perpendicular"),
            Self::Tangent => t!("datum-mode-tangent"),
            Self::AlongPath => t!("datum-mode-along-path"),
            Self::TwoEdges => t!("datum-mode-two-edges"),
        }
    }

    /// Mode berbasis pilihan geometri (`ducad_engine::datum`) — bukan tiga
    /// mode lama.
    pub fn is_pick_based(&self) -> bool {
        Self::EXTRA.contains(self)
    }
}

/// Status pilihan untuk mode bidang Paritas 1.4.
#[derive(Debug, Clone, Default)]
pub struct DatumPlanePicks<'a> {
    pub status: &'a str,
    pub ready: bool,
    pub has_picks: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum DatumPlaneHudAction {
    SetMode(DatumPlaneMode),
    /// Ganti jenis datum (bidang/sumbu/titik).
    SwitchKind(crate::datum_hud::DatumKind),
    /// Tambah bidang standar/datum (indeks gaya lama) sebagai pilihan.
    AddPlane(usize),
    SetFraction(f64),
    SetBasePlane(usize),
    SetOffset(f64),
    SetAngle(f64),
    ToggleFlip,
    ClearPoints,
    Commit,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BooleanHudAction {
    SelectOp(BooleanOpKind),
    Commit,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BooleanOpKind {
    Union,
    Subtract,
    Intersect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PatternKind {
    #[default]
    Linear,
    Circular,
}

impl PatternKind {
    pub fn label(&self) -> String {
        match self {
            Self::Linear => t!("pattern-mode-linear"),
            Self::Circular => t!("pattern-mode-circular"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PatternAxisPreset {
    #[default]
    Z,
    Y,
    X,
    Center,
}

impl PatternAxisPreset {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Z => "Sumbu Z (0,0,1)",
            Self::Y => "Sumbu Y (0,1,0)",
            Self::X => "Sumbu X (1,0,0)",
            Self::Center => "Pusat (0,0)",
        }
    }

    pub fn to_dir(&self) -> (f64, f64, f64) {
        match self {
            Self::Z | Self::Center => (0.0, 0.0, 1.0),
            Self::Y => (0.0, 1.0, 0.0),
            Self::X => (1.0, 0.0, 0.0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PatternHudAction {
    SetKind(PatternKind),
    SetAxis(PatternAxisPreset),
    Commit,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolygonHudAction {
    SetSides(usize),
    SetMode(ducad_sketch::PolygonMode),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SlotHudAction {
    SetMode(ducad_sketch::SlotMode),
    SetWidth(f64),
}

/// Aksi HUD rantai titik (Spline, Garis berantai): pengganti Enter/Esc di
/// tablet tanpa keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChainHudAction {
    /// Selesaikan kurva/rantai dengan titik yang sudah ada.
    Finish,
    /// Buang titik yang tertunda, tool tetap aktif.
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoundingHudStyle {
    Fillet,
    Chamfer,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RoundingHudAction {
    SetStyle(RoundingHudStyle),
    SetRadius(f64),
    AdjustRadius(f64),
    Commit,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MateHudAction {
    SetOffset(f64),
    SetAngle(f64),
    ToggleFlip,
    ToggleLockRotation,
    Commit,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasHudEvent {
    OrientNormalToSketch,
    TurnOffSectionView,
    OpenMeasurements,
}

/// Event dari popup rename yang muncul di area top HUD.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenamePopupEvent {
    /// User mengklik Simpan / tekan Enter — berisi nama baru.
    Confirm(String),
    /// User mengklik Batal / tekan Esc.
    Cancel,
}

/// Titik-titik poligon konveks rounded-rect berpusat di origin (belum
/// diputar/digeser) — dipakai `render_dimension_pill_aligned` karena
/// `Painter::rect_filled` (rounded-rect bawaan egui) tidak punya varian
/// berotasi. `segments_per_corner` mengatur kehalusan lengkungan tiap sudut
/// (6 sudah cukup mulus untuk ukuran pill sekecil ini).
fn rounded_rect_local_points(half: Vec2, radius: f32, segments_per_corner: usize) -> Vec<Pos2> {
    let r = radius.min(half.x).min(half.y).max(0.0);
    let centers_and_angles = [
        (
            Vec2::new(-half.x + r, -half.y + r),
            std::f32::consts::PI,
            1.5 * std::f32::consts::PI,
        ), // kiri-atas
        (
            Vec2::new(half.x - r, -half.y + r),
            1.5 * std::f32::consts::PI,
            2.0 * std::f32::consts::PI,
        ), // kanan-atas
        (
            Vec2::new(half.x - r, half.y - r),
            0.0,
            0.5 * std::f32::consts::PI,
        ), // kanan-bawah
        (
            Vec2::new(-half.x + r, half.y - r),
            0.5 * std::f32::consts::PI,
            std::f32::consts::PI,
        ), // kiri-bawah
    ];

    let mut points = Vec::with_capacity((segments_per_corner + 1) * 4);
    for (center, start_angle, end_angle) in centers_and_angles {
        for i in 0..=segments_per_corner {
            let t = i as f32 / segments_per_corner as f32;
            let angle = start_angle + (end_angle - start_angle) * t;
            let p = center + Vec2::new(angle.cos(), angle.sin()) * r;
            points.push(Pos2::new(p.x, p.y));
        }
    }
    points
}

pub struct CanvasHud;

impl CanvasHud {
    pub const HEADER_HUD_HEIGHT: f32 = 24.0;
    pub const HEADER_HUD_CORNER_RADIUS: f32 = 12.0;
    pub const HUD_BG_FILL: Color32 = Color32::from_rgba_premultiplied(10, 14, 22, 150);
    pub const HUD_BTN_INACTIVE_FILL: Color32 = Color32::from_rgba_premultiplied(32, 38, 50, 160);
    pub const HUD_BTN_CANCEL_FILL: Color32 = Color32::from_rgba_premultiplied(40, 46, 58, 150);

    fn header_band_id() -> egui::Id {
        egui::Id::unique("ducad-hud-header-band")
    }

    fn active_header_hud_id() -> egui::Id {
        egui::Id::unique("ducad-hud-header-active")
    }

    /// Umumkan pita header frame ini: rect LUAR top bar (termasuk margin
    /// kaca) bila top bar digambar, atau tempat top bar seharusnya berada bila
    /// disembunyikan. Semua HUD header dipusatkan di pita ini, sehingga posisi
    /// mereka tidak tergantung apakah top bar sedang tampil.
    pub fn set_header_band(ctx: &egui::Context, band: Rect) {
        let frame = ctx.cumulative_frame_nr();
        ctx.data_mut(|d| d.insert_temp(Self::header_band_id(), (frame, band)));
    }

    /// Pita header yang diumumkan pada frame ini, bila ada.
    pub fn header_band(ctx: &egui::Context) -> Option<Rect> {
        let frame = ctx.cumulative_frame_nr();
        ctx.data(|d| d.get_temp::<(u64, Rect)>(Self::header_band_id()))
            .filter(|(f, _)| *f == frame)
            .map(|(_, r)| r)
    }

    /// Catat bahwa sebuah HUD header dirender frame ini dengan lebar `width`.
    /// Bila beberapa HUD tampil sekaligus, lebar terbesar yang disimpan.
    fn publish_active_header_hud(ctx: &egui::Context, width: f32) {
        let frame = ctx.cumulative_frame_nr();
        ctx.data_mut(|d| {
            let prev = d
                .get_temp::<(u64, f32)>(Self::active_header_hud_id())
                .filter(|(f, _)| *f == frame)
                .map(|(_, w)| w)
                .unwrap_or(0.0);
            d.insert_temp(Self::active_header_hud_id(), (frame, width.max(prev)));
        });
    }

    /// Lebar HUD header yang sudah dirender pada frame ini (`None` = tidak
    /// ada HUD aktif). `App` memakainya untuk memutuskan apakah top bar
    /// harus disembunyikan agar HUD tidak menumpuk dengan tombol header.
    pub fn active_header_hud_width(ctx: &egui::Context) -> Option<f32> {
        let frame = ctx.cumulative_frame_nr();
        ctx.data(|d| d.get_temp::<(u64, f32)>(Self::active_header_hud_id()))
            .filter(|(f, _)| *f == frame)
            .map(|(_, w)| w)
    }

    /// Apakah top bar harus disembunyikan frame ini supaya HUD header punya
    /// ruang. `hud_width` = lebar HUD aktif (`None` = tidak ada HUD → top bar
    /// selalu tampil). Di tata letak sentuh (tablet / jendela sempit) HUD
    /// selalu menang; di desktop hanya bila HUD tidak muat di celah antara
    /// kelompok tombol kiri dan kanan top bar (`free_center_width`, diukur
    /// frame sebelumnya; `None` = belum pernah terukur → anggap tidak muat).
    pub fn should_hide_top_bar(
        hud_width: Option<f32>,
        touch_first: bool,
        free_center_width: Option<f32>,
    ) -> bool {
        const GAP: f32 = 24.0;
        match hud_width {
            None => false,
            Some(_) if touch_first => true,
            Some(w) => free_center_width.is_none_or(|free| w + GAP > free),
        }
    }

    /// Standard helper to render commit / apply button in HUDs
    #[inline]
    pub fn hud_commit_btn(ui: &mut Ui, label: impl AsRef<str>) -> egui::Response {
        let btn = egui::Button::new(
            RichText::new(crate::key_hint_text(ui.ctx(), label.as_ref().to_owned()))
                .size(10.5)
                .strong()
                .color(Color32::WHITE),
        )
        .corner_radius(CornerRadius::same(10))
        .fill(ACCENT_BLUE);
        ui.add(btn)
    }

    /// Standard helper to render cancel / turn off button in HUDs
    #[inline]
    pub fn hud_cancel_btn(ui: &mut Ui, label: impl AsRef<str>) -> egui::Response {
        let btn = egui::Button::new(
            RichText::new(crate::key_hint_text(ui.ctx(), label.as_ref().to_owned()))
                .size(10.0)
                .color(TEXT_SECONDARY),
        )
        .corner_radius(CornerRadius::same(10))
        .fill(Self::HUD_BTN_CANCEL_FILL);
        ui.add(btn)
    }

    /// Standard helper to render toggle / preset button in HUDs
    #[inline]
    pub fn hud_toggle_btn(ui: &mut Ui, label: impl AsRef<str>, is_active: bool) -> egui::Response {
        let btn = egui::Button::new(RichText::new(crate::key_hint_text(ui.ctx(), label.as_ref().to_owned())).size(10.0).strong().color(
            if is_active {
                Color32::WHITE
            } else {
                TEXT_PRIMARY
            },
        ))
        .corner_radius(CornerRadius::same(10))
        .fill(if is_active {
            ACCENT_BLUE
        } else {
            Self::HUD_BTN_INACTIVE_FILL
        });
        ui.add(btn)
    }

    /// Helper standar untuk membuat tombol pilihan angka / preset menjadi LINGKARAN PENUH (Full Circle).
    #[inline]
    pub fn hud_circle_btn(ui: &mut Ui, label: impl AsRef<str>, is_active: bool) -> egui::Response {
        let text = label.as_ref();
        let min_w = if text.len() <= 2 { 20.0 } else { 24.0 };
        let btn = egui::Button::new(RichText::new(text).size(10.0).strong().color(if is_active {
            Color32::WHITE
        } else {
            TEXT_PRIMARY
        }))
        .min_size(Vec2::new(
            crate::layout::touch_or(ui.ctx(), min_w),
            crate::layout::touch_or(ui.ctx(), 20.0),
        ))
        .corner_radius(CornerRadius::same(10))
        .fill(if is_active {
            ACCENT_BLUE
        } else {
            Self::HUD_BTN_INACTIVE_FILL
        });
        ui.add(btn)
    }

    /// Standard helper to render title / prompt text in HUDs
    #[inline]
    pub fn hud_title(ui: &mut Ui, text: impl AsRef<str>, is_active: bool) {
        ui.label(
            RichText::new(text.as_ref())
                .size(11.0)
                .strong()
                .color(if is_active {
                    ACCENT_BLUE
                } else {
                    Color32::WHITE
                }),
        );
    }

    /// Helper standar untuk merender semua HUD menu langsung di dalam Top Header Bar
    /// menyatu sepenuhnya dengan background header (tanpa frame/border terpisah) dan terpusat persis di tengah.
    pub fn render_header_hud_container<R>(
        ui: &mut Ui,
        canvas_rect: Rect,
        width: f32,
        _is_ready: bool,
        id_str: &str,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> R {
        Self::render_header_hud_container_ctx(ui.ctx(), canvas_rect, width, id_str, content)
    }

    /// HUD header yang bukan bagian dari tool aktif (ikut terkunci, lihat `ui_lock`).
    const CHROME_HUD_IDS: [&'static str; 4] = [
        "ducad-hud-section-banner",
        "ducad-hud-studio-lighting-panel",
        "ducad-hud-zebra-panel",
        "ducad-hud-draft-heatmap-panel",
    ];

    /// Versi `render_header_hud_container` yang menggunakan `&egui::Context` langsung.
    /// Digunakan saat HUD perlu di-render di luar `CentralPanel` (tanpa parent `Ui`).
    pub fn render_header_hud_container_ctx<R>(
        ctx: &egui::Context,
        canvas_rect: Rect,
        width: f32,
        id_str: &str,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> R {
        // Pita header yang diumumkan `App` frame ini (sudah memperhitungkan
        // safe area iPad dan lebar sidebar). Tanpa pita (tes, pemanggil lama)
        // kembali ke tebakan lama: tengah vertikal top bar y=10..50.
        let band = Self::header_band(ctx);
        let (center_x, center_y, max_w) = match band {
            Some(b) => (b.center().x, b.center().y, (b.width() - 16.0).max(120.0)),
            None => (canvas_rect.center().x, 30.0, canvas_rect.width().max(120.0)),
        };
        let actual_w = width.min(max_w);
        let hud_h = crate::layout::touch_or(ctx, Self::HEADER_HUD_HEIGHT);
        Self::publish_active_header_hud(ctx, actual_w);
        let banner_rect = egui::Rect::from_center_size(
            Pos2::new(center_x, center_y),
            Vec2::new(actual_w, hud_h),
        );

        // Panel inspeksi (section, zebra, …) = chrome; HUD tool adalah hal yang
        // harus diselesaikan, jadi selalu bisa diklik.
        let enabled = !Self::CHROME_HUD_IDS.contains(&id_str) || crate::chrome_enabled(ctx);
        egui::Area::new(egui::Id::unique(id_str))
            .enabled(enabled)
            .fixed_pos(banner_rect.min)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.set_width(actual_w);
                ui.set_height(hud_h);
                if crate::ChromeLayout::of(ctx).is_phone_sized() {
                    // Di ponsel HUD berdiri sendiri di bawah header.
                    crate::theme::glass_frame().paint(ui, ui.max_rect().expand2(Vec2::new(8.0, 2.0)));
                }

                // Spacing standar kompak untuk semua elemen HUD
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 0.0);
                ui.spacing_mut().button_padding = Vec2::new(6.0, 2.0);

                let rect = ui.max_rect();
                let mut child_ui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
                // Isi yang lebih lebar dari pita (layar tablet) dibuat bisa digeser;
                // kalau tidak, tombol di ujung kanan (Batal) tak terjangkau.
                let width_key = egui::Id::unique((id_str, "content-width"));
                let last_w: f32 = ui.data(|d| d.get_temp(width_key)).unwrap_or(0.0);
                let r = if last_w > actual_w + 0.5 {
                    egui::ScrollArea::horizontal()
                        .id_salt(id_str)
                        .auto_shrink([false, false])
                        .show(&mut child_ui, |ui| ui.horizontal_centered(content))
                        .inner
                } else {
                    child_ui.horizontal_centered(content)
                };
                let content_w = r.response.rect.width();
                if (content_w - last_w).abs() > 0.5 {
                    ui.data_mut(|d| d.insert_temp(width_key, content_w));
                    ui.ctx().request_repaint();
                }
                r.inner
            })
            .inner
    }

    /// Render tombol kapsul mengambang "Normal to Sketch" di dalam container UI yang diberikan.
    pub fn show_normal_to_sketch_btn(ui: &mut Ui) -> Option<CanvasHudEvent> {
        let mut event = None;
        pill_frame().show(ui, |ui| {
            let btn = ui.button(
                RichText::new(format!(
                    "{} {}",
                    ICON_3D_ROTATION.codepoint,
                    t!("hud-normal-to-sketch")
                ))
                .size(12.0)
                .strong()
                .color(TEXT_PRIMARY),
            );
            if btn.clicked() {
                event = Some(CanvasHudEvent::OrientNormalToSketch);
            }
        });
        event
    }

    /// Render banner informasi Section View di dalam container UI yang diberikan.
    pub fn show_section_view_banner(ui: &mut Ui, canvas_rect: Rect) -> Option<CanvasHudEvent> {
        let banner_w = 340.0;
        Self::render_header_hud_container(
            ui,
            canvas_rect,
            banner_w,
            true,
            "ducad-hud-section-banner",
            |ui| {
                let mut event = None;
                Self::hud_title(ui, format!("✂ {}", t!("hud-section-banner")), true);
                ui.separator();
                if Self::hud_cancel_btn(ui, format!("✖ {}", t!("hud-turn-off"))).clicked() {
                    event = Some(CanvasHudEvent::TurnOffSectionView);
                }
                event
            },
        )
    }

    /// Render panel kontrol Studio Lighting, SSAO & Bayangan Kontak Lantai (Fase 4.2).
    pub fn show_studio_lighting_panel(
        ui: &mut Ui,
        canvas_rect: Rect,
        preset: &mut StudioLightingPresetUi,
        ssao_intensity: &mut f32,
        floor_shadow_enabled: &mut bool,
        floor_shadow_intensity: &mut f32,
    ) -> Option<StudioHudAction> {
        let banner_w = 820.0;
        Self::render_header_hud_container(
            ui,
            canvas_rect,
            banner_w,
            true,
            "ducad-hud-studio-lighting-panel",
            |ui| {
                let mut action = None;
                Self::hud_title(
                    ui,
                    format!("{} {}", ICON_LIGHTBULB_ON.codepoint, t!("hud-studio-title")),
                    true,
                );

                ui.separator();

                // 1. Preset Selector Chips: [Clean Studio] [Warm Showcase] [Cool Tech] [Dramatic]
                ui.label(
                    RichText::new(format!("{}:", t!("hud-studio-preset")))
                        .size(10.0)
                        .color(TEXT_SECONDARY),
                );
                if Self::hud_toggle_btn(
                    ui,
                    t!("hud-studio-clean"),
                    *preset == StudioLightingPresetUi::CleanStudio,
                )
                .clicked()
                {
                    *preset = StudioLightingPresetUi::CleanStudio;
                    action = Some(StudioHudAction::SetPreset(
                        StudioLightingPresetUi::CleanStudio,
                    ));
                }
                if Self::hud_toggle_btn(
                    ui,
                    t!("hud-studio-warm"),
                    *preset == StudioLightingPresetUi::WarmShowcase,
                )
                .clicked()
                {
                    *preset = StudioLightingPresetUi::WarmShowcase;
                    action = Some(StudioHudAction::SetPreset(
                        StudioLightingPresetUi::WarmShowcase,
                    ));
                }
                if Self::hud_toggle_btn(
                    ui,
                    t!("hud-studio-cool"),
                    *preset == StudioLightingPresetUi::CoolTech,
                )
                .clicked()
                {
                    *preset = StudioLightingPresetUi::CoolTech;
                    action = Some(StudioHudAction::SetPreset(StudioLightingPresetUi::CoolTech));
                }
                if Self::hud_toggle_btn(
                    ui,
                    t!("hud-studio-dramatic"),
                    *preset == StudioLightingPresetUi::DramaticDark,
                )
                .clicked()
                {
                    *preset = StudioLightingPresetUi::DramaticDark;
                    action = Some(StudioHudAction::SetPreset(
                        StudioLightingPresetUi::DramaticDark,
                    ));
                }

                ui.separator();

                // 2. SSAO Slider
                ui.label(
                    RichText::new(format!("{}:", t!("hud-studio-ssao")))
                        .size(10.0)
                        .color(TEXT_SECONDARY),
                );
                let mut ssao_pct = (*ssao_intensity * 100.0).round();
                let ssao_drag = ui.add(
                    egui::DragValue::new(&mut ssao_pct)
                        .range(0.0..=150.0)
                        .speed(1.0)
                        .suffix("%"),
                );
                if ssao_drag.changed() {
                    *ssao_intensity = ssao_pct / 100.0;
                    action = Some(StudioHudAction::SetSsaoIntensity(*ssao_intensity));
                }

                ui.separator();

                // 3. Floor Soft Contact Shadow Toggle & Slider
                let is_floor_active = *floor_shadow_enabled;
                if Self::hud_toggle_btn(
                    ui,
                    format!(
                        "{} {}",
                        egui_icons::icons::ICON_SHADOW.codepoint,
                        t!("hud-studio-floor-shadow")
                    ),
                    is_floor_active,
                )
                .clicked()
                {
                    *floor_shadow_enabled = !*floor_shadow_enabled;
                    action = Some(StudioHudAction::ToggleFloorShadow);
                }

                if *floor_shadow_enabled {
                    let mut shadow_pct = (*floor_shadow_intensity * 100.0).round();
                    let shadow_drag = ui.add(
                        egui::DragValue::new(&mut shadow_pct)
                            .range(10.0..=100.0)
                            .speed(1.0)
                            .suffix("%"),
                    );
                    if shadow_drag.changed() {
                        *floor_shadow_intensity = shadow_pct / 100.0;
                        action = Some(StudioHudAction::SetFloorShadowIntensity(
                            *floor_shadow_intensity,
                        ));
                    }
                }

                ui.separator();

                // 4. Tombol Nonaktifkan
                if Self::hud_cancel_btn(ui, format!("✖ {}", t!("hud-turn-off"))).clicked() {
                    action = Some(StudioHudAction::TurnOff);
                }

                action
            },
        )
    }

    /// Render panel kontrol parameter inspeksi garis zebra (Fase 3.1 Zebra Stripes Reflection).
    pub fn show_zebra_inspection_panel(
        ui: &mut Ui,
        canvas_rect: Rect,
        frequency: &mut f32,
        angle: &mut f32,
        blend: &mut f32,
    ) -> Option<ZebraHudAction> {
        let banner_w = 680.0;
        Self::render_header_hud_container(
            ui,
            canvas_rect,
            banner_w,
            true,
            "ducad-hud-zebra-panel",
            |ui| {
                let mut action = None;
                Self::hud_title(
                    ui,
                    format!("{} {}", ICON_TEXTURE.codepoint, t!("tool-zebra-stripes")),
                    true,
                );

                ui.separator();

                // Preset orientasi sudut garis zebra: [Horizontal] [Vertical] [45°]
                ui.label(
                    RichText::new(format!("{}:", t!("zebra-angle")))
                        .size(10.0)
                        .color(TEXT_SECONDARY),
                );
                let is_horiz = angle.abs() < 1e-2;
                let is_vert = (*angle - std::f32::consts::FRAC_PI_2).abs() < 1e-2;
                let is_45 = (*angle - std::f32::consts::FRAC_PI_4).abs() < 1e-2;

                if Self::hud_toggle_btn(ui, t!("zebra-horiz"), is_horiz).clicked() {
                    *angle = 0.0;
                    action = Some(ZebraHudAction::SetAngle(0.0));
                }

                if Self::hud_toggle_btn(ui, t!("zebra-vert"), is_vert).clicked() {
                    *angle = std::f32::consts::FRAC_PI_2;
                    action = Some(ZebraHudAction::SetAngle(std::f32::consts::FRAC_PI_2));
                }

                if Self::hud_toggle_btn(ui, "45°", is_45).clicked() {
                    *angle = std::f32::consts::FRAC_PI_4;
                    action = Some(ZebraHudAction::SetAngle(std::f32::consts::FRAC_PI_4));
                }

                ui.separator();

                // Slider Kerapatan (Frequency)
                ui.label(
                    RichText::new(format!("{}:", t!("zebra-density")))
                        .size(10.0)
                        .color(TEXT_SECONDARY),
                );
                let freq_drag =
                    ui.add(egui::DragValue::new(frequency).range(5.0..=80.0).speed(0.5));
                if freq_drag.changed() {
                    action = Some(ZebraHudAction::SetFrequency(*frequency));
                }

                ui.separator();

                // Slider Opacity / Blend
                ui.label(
                    RichText::new(format!("{}:", t!("zebra-blend")))
                        .size(10.0)
                        .color(TEXT_SECONDARY),
                );
                let mut blend_pct = (*blend * 100.0).round();
                let blend_drag = ui.add(
                    egui::DragValue::new(&mut blend_pct)
                        .range(10.0..=100.0)
                        .speed(1.0)
                        .suffix("%"),
                );
                if blend_drag.changed() {
                    *blend = blend_pct / 100.0;
                    action = Some(ZebraHudAction::SetBlend(*blend));
                }

                ui.separator();
                // Tombol Nonaktifkan
                if Self::hud_cancel_btn(ui, format!("✖ {}", t!("hud-turn-off"))).clicked() {
                    action = Some(ZebraHudAction::TurnOff);
                }

                action
            },
        )
    }

    /// Render panel kontrol parameter inspeksi sudut lepas cetakan (Fase 3.2 Draft Angle Heatmap Inspector).
    pub fn show_draft_inspection_panel(
        ui: &mut Ui,
        canvas_rect: Rect,
        pull_dir: &mut [f32; 3],
        target_angle_deg: &mut f32,
        blend: &mut f32,
    ) -> Option<DraftInspectionHudAction> {
        let banner_w = 780.0;
        Self::render_header_hud_container(
            ui,
            canvas_rect,
            banner_w,
            true,
            "ducad-hud-draft-heatmap-panel",
            |ui| {
                let mut action = None;
                Self::hud_title(
                    ui,
                    format!("{} {}", ICON_TEXTURE.codepoint, t!("tool-draft-analysis")),
                    true,
                );

                ui.separator();

                // Preset Arah Tarik (Pull Direction)
                ui.label(
                    RichText::new(format!("{}:", t!("draft-pull-dir")))
                        .size(10.0)
                        .color(TEXT_SECONDARY),
                );
                let dirs = [
                    ("+Z", [0.0, 0.0, 1.0]),
                    ("-Z", [0.0, 0.0, -1.0]),
                    ("+Y", [0.0, 1.0, 0.0]),
                    ("-Y", [0.0, -1.0, 0.0]),
                    ("+X", [1.0, 0.0, 0.0]),
                    ("-X", [-1.0, 0.0, 0.0]),
                ];
                for (lbl, dir) in dirs {
                    let is_active = (pull_dir[0] - dir[0]).abs() < 1e-3
                        && (pull_dir[1] - dir[1]).abs() < 1e-3
                        && (pull_dir[2] - dir[2]).abs() < 1e-3;
                    if Self::hud_toggle_btn(ui, lbl, is_active).clicked() {
                        *pull_dir = dir;
                        action = Some(DraftInspectionHudAction::SetPullDir(dir));
                    }
                }

                ui.separator();

                // Slider / Preset Sudut Target
                ui.label(
                    RichText::new(format!("{}:", t!("draft-target-angle")))
                        .size(10.0)
                        .color(TEXT_SECONDARY),
                );
                let mut angle_val = *target_angle_deg;
                let angle_drag = ui.add(
                    egui::DragValue::new(&mut angle_val)
                        .range(0.5..=10.0)
                        .speed(0.1)
                        .suffix("°"),
                );
                if angle_drag.changed() {
                    *target_angle_deg = angle_val;
                    action = Some(DraftInspectionHudAction::SetTargetAngle(angle_val));
                }

                ui.separator();

                // Legend Color Indicators
                let angle_str = format!("{:.1}", *target_angle_deg);
                // Hijau (Safe)
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("●")
                            .size(11.0)
                            .color(Color32::from_rgb(46, 204, 113)),
                    );
                    ui.label(
                        RichText::new(t!("draft-safe-legend", angle = &angle_str))
                            .size(9.5)
                            .color(Color32::from_rgb(180, 240, 200)),
                    );
                });
                // Kuning (Low Draft)
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("●")
                            .size(11.0)
                            .color(Color32::from_rgb(241, 196, 15)),
                    );
                    ui.label(
                        RichText::new(t!("draft-warning-legend", angle = &angle_str))
                            .size(9.5)
                            .color(Color32::from_rgb(255, 235, 160)),
                    );
                });
                // Merah (Undercut)
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("●")
                            .size(11.0)
                            .color(Color32::from_rgb(231, 76, 60)),
                    );
                    ui.label(
                        RichText::new(t!("draft-undercut-legend"))
                            .size(9.5)
                            .color(Color32::from_rgb(255, 180, 180)),
                    );
                });

                ui.separator();

                // Slider Blend
                ui.label(
                    RichText::new(format!("{}:", t!("draft-blend")))
                        .size(10.0)
                        .color(TEXT_SECONDARY),
                );
                let mut blend_pct = (*blend * 100.0).round();
                let blend_drag = ui.add(
                    egui::DragValue::new(&mut blend_pct)
                        .range(10.0..=100.0)
                        .speed(1.0)
                        .suffix("%"),
                );
                if blend_drag.changed() {
                    *blend = blend_pct / 100.0;
                    action = Some(DraftInspectionHudAction::SetBlend(*blend));
                }

                ui.separator();
                // Tombol Nonaktifkan
                if Self::hud_cancel_btn(ui, format!("✖ {}", t!("hud-turn-off"))).clicked() {
                    action = Some(DraftInspectionHudAction::TurnOff);
                }

                action
            },
        )
    }

    /// Render floating HUD Header untuk konfigurasi Mate Constraints — versi Context.
    /// Digunakan di luar CentralPanel agar tidak terblokir oleh Sense::click_and_drag.
    #[allow(clippy::too_many_arguments)]
    pub fn show_mate_config_panel_ctx(
        ctx: &egui::Context,
        canvas_rect: Rect,
        mate_type_name: &str,
        offset_distance: &mut f64,
        angle_deg: &mut f64,
        flip_alignment: &mut bool,
        lock_rotation: &mut bool,
        is_distance: bool,
        is_angle: bool,
        is_concentric: bool,
    ) -> Option<MateHudAction> {
        let banner_w = 560.0;
        Self::render_header_hud_container_ctx(
            ctx,
            canvas_rect,
            banner_w,
            "ducad-hud-mate-config-panel",
            |ui| {
                let mut action = None;
                Self::hud_title(ui, format!("🔗 {}", mate_type_name), true);

                ui.separator();

                if is_distance {
                    ui.label(
                        RichText::new(t!("assembly-mate-distance-label"))
                            .size(10.5)
                            .color(TEXT_SECONDARY),
                    );
                    let mut dist_val = *offset_distance;
                    let drag = ui.add(egui::DragValue::new(&mut dist_val).speed(0.5).suffix(" mm"));
                    if drag.changed() {
                        *offset_distance = dist_val;
                        action = Some(MateHudAction::SetOffset(dist_val));
                    }
                    ui.separator();
                }

                if is_angle {
                    ui.label(
                        RichText::new(t!("assembly-mate-angle-label"))
                            .size(10.5)
                            .color(TEXT_SECONDARY),
                    );
                    let mut ang_val = *angle_deg;
                    let drag = ui.add(egui::DragValue::new(&mut ang_val).speed(1.0).suffix("°"));
                    if drag.changed() {
                        *angle_deg = ang_val;
                        action = Some(MateHudAction::SetAngle(ang_val));
                    }
                    ui.separator();
                }

                if is_concentric {
                    if Self::hud_toggle_btn(ui, t!("assembly-lock-rotation"), *lock_rotation)
                        .clicked()
                    {
                        *lock_rotation = !*lock_rotation;
                        action = Some(MateHudAction::ToggleLockRotation);
                    }
                    ui.separator();
                }

                // Flip Alignment Toggle
                if Self::hud_toggle_btn(ui, t!("assembly-flip-alignment"), *flip_alignment)
                    .clicked()
                {
                    *flip_alignment = !*flip_alignment;
                    action = Some(MateHudAction::ToggleFlip);
                }

                ui.separator();

                // Apply & Cancel Buttons
                if Self::hud_commit_btn(ui, t!("assembly-apply-mate")).clicked() {
                    action = Some(MateHudAction::Commit);
                }

                if Self::hud_cancel_btn(ui, t!("assembly-cancel-mate")).clicked() {
                    action = Some(MateHudAction::Cancel);
                }

                action
            },
        )
    }

    /// Render floating HUD Header untuk konfigurasi Mate Constraints (Concentric, Coincident, Distance, Angle).
    #[allow(clippy::too_many_arguments)]
    pub fn show_mate_config_panel(
        ui: &mut Ui,
        canvas_rect: Rect,
        mate_type_name: &str,
        offset_distance: &mut f64,
        angle_deg: &mut f64,
        flip_alignment: &mut bool,
        lock_rotation: &mut bool,
        is_distance: bool,
        is_angle: bool,
        is_concentric: bool,
    ) -> Option<MateHudAction> {
        Self::show_mate_config_panel_ctx(
            ui.ctx(),
            canvas_rect,
            mate_type_name,
            offset_distance,
            angle_deg,
            flip_alignment,
            lock_rotation,
            is_distance,
            is_angle,
            is_concentric,
        )
    }

    /// Teks HUD polos tanpa frame: putih dengan bayangan gelap 1 px supaya tetap
    /// terbaca di atas kanvas terang maupun gelap.
    fn hud_plain_text(ui: &mut Ui, text: &str) {
        let galley = ui.painter().layout_no_wrap(
            text.to_owned(),
            FontId::proportional(11.0),
            Color32::WHITE,
        );
        let (rect, _) = ui.allocate_exact_size(galley.size(), egui::Sense::hover());
        let painter = ui.painter();
        painter.galley_with_override_text_color(
            rect.min + Vec2::splat(1.0),
            galley.clone(),
            Color32::from_black_alpha(170),
        );
        painter.galley(rect.min, galley, Color32::WHITE);
    }

    /// Baris status/prompt tool di pojok kiri atas kanvas, tepat di bawah burger
    /// menu. Hanya teks (tanpa frame) supaya tidak menumpuk dengan menu bawah.
    /// `anchor` = pojok kiri-atas baris. Dirender di `Order::Middle` sehingga
    /// panel mengambang (Simulasi, Industri, …) menutupinya, bukan sebaliknya.
    /// Satu tindakan berikutnya yang relevan (Step 5 `PLAN_DESIGNER_UX`),
    /// tepat di bawah pil status. Mengembalikan `true` bila pengguna
    /// menutupnya.
    pub fn show_next_action(ui: &mut Ui, anchor: Pos2, right: f32, text: &str) -> bool {
        let mut closed = false;
        egui::Area::new(egui::Id::unique("ducad-hud-next-action"))
            .enabled(crate::chrome_enabled(ui.ctx()))
            .fixed_pos(anchor)
            .pivot(Align2::LEFT_TOP)
            .order(egui::Order::Middle)
            .show(ui.ctx(), |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 0.0);
                // Sisakan tempat untuk ViewCube di kanan; teks panjang dilipat.
                let max_w = (right - anchor.x - 120.0).clamp(160.0, 900.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(ICON_LIGHTBULB_ON.codepoint)
                            .size(13.0)
                            .color(ACCENT_ORANGE),
                    );
                    let galley = egui::WidgetText::from(
                        RichText::new(text).size(11.5).color(TEXT_SECONDARY),
                    )
                    .into_galley(
                        ui,
                        Some(egui::TextWrapMode::Wrap),
                        max_w - 48.0,
                        egui::FontSelection::Default,
                    );
                    ui.label(galley);
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(ICON_CLOSE.codepoint)
                                    .size(11.0)
                                    .color(TEXT_MUTED),
                            )
                            .frame(false),
                        )
                        .on_hover_text(t!("next-hint-hide"))
                        .clicked()
                    {
                        closed = true;
                    }
                });
            });
        closed
    }

    /// Tumpukan pesan status (hasil simpan/impor, galat operasi) di `anchor`,
    /// terbaru di atas. Mengembalikan id pesan yang ditutup pengguna.
    pub fn show_status_messages(ui: &mut Ui, anchor: Pos2, items: &[StatusMessage]) -> Option<u64> {
        if items.is_empty() {
            return None;
        }
        let mut dismissed = None;
        egui::Area::new(egui::Id::unique("ducad-hud-status-messages"))
            .fixed_pos(anchor)
            .pivot(Align2::LEFT_TOP)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                for item in items {
                    let (icon, accent) = match item.level {
                        StatusLevel::Info => (ICON_INFO.codepoint, ACCENT_BLUE),
                        StatusLevel::Warning => (ICON_WARNING.codepoint, ACCENT_ORANGE),
                        StatusLevel::Error => (ICON_ERROR.codepoint, ACCENT_RED),
                    };
                    pill_frame().stroke(Stroke::new(1.0, accent)).show(ui, |ui| {
                        ui.set_max_width((ui.ctx().content_rect().right() - anchor.x - 140.0).clamp(160.0, 440.0));
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(icon).size(13.0).color(accent));
                            let msg = ui.add(
                                egui::Label::new(
                                    RichText::new(&item.text).size(11.5).color(TEXT_PRIMARY),
                                )
                                .wrap(),
                            );
                            let text = item.text.clone();
                            msg.widget_info(move || {
                                egui::WidgetInfo::labeled(egui::Role::Label, true, text.clone())
                            });
                            let close = ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(ICON_CLOSE.codepoint).size(11.0).color(TEXT_MUTED),
                                    )
                                    .frame(false),
                                )
                                .on_hover_text(t!("notif-dismiss"));
                            if close.clicked() {
                                dismissed = Some(item.id);
                            }
                        });
                    });
                }
            });
        dismissed
    }

    /// Pil "sedang bekerja" (mis. impor STEP besar) dengan tombol batal.
    /// Mengembalikan `true` bila pengguna menekan batal.
    pub fn show_busy(ui: &mut Ui, anchor: Pos2, text: &str) -> bool {
        let mut cancel = false;
        egui::Area::new(egui::Id::unique("ducad-hud-busy"))
            .fixed_pos(anchor)
            .pivot(Align2::LEFT_TOP)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                pill_frame().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(12.0).color(ACCENT_BLUE));
                        ui.label(RichText::new(text).size(11.5).color(TEXT_PRIMARY));
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(t!("busy-cancel")).size(11.0).color(TEXT_SECONDARY),
                                )
                                .frame(false),
                            )
                            .on_hover_text(t!("busy-cancel-tip"))
                            .clicked()
                        {
                            cancel = true;
                        }
                    });
                });
            });
        cancel
    }

    pub fn show_status_pill(
        ui: &mut Ui,
        anchor: Pos2,
        selection_summary: &str,
        measurement_summary: Option<&str>,
        show_normal_to_sketch: bool,
    ) -> Option<CanvasHudEvent> {
        if selection_summary.is_empty() && measurement_summary.is_none() && !show_normal_to_sketch {
            return None;
        }

        let mut event = None;

        egui::Area::new(egui::Id::unique("ducad-hud-status-area"))
            .enabled(crate::chrome_enabled(ui.ctx()))
            .fixed_pos(anchor)
            .pivot(Align2::LEFT_TOP)
            .order(egui::Order::Middle)
            .show(ui.ctx(), |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 0.0);
                ui.spacing_mut().button_padding = Vec2::new(6.0, 2.0);

                ui.horizontal(|ui| {
                    if !selection_summary.is_empty() {
                        Self::hud_plain_text(ui, selection_summary);
                    }

                    // Tombol "Normal to Sketch" bila mode sketsa aktif
                    if show_normal_to_sketch
                        && Self::hud_toggle_btn(
                            ui,
                            format!(
                                "{} {}",
                                ICON_3D_ROTATION.codepoint,
                                t!("hud-normal-to-sketch")
                            ),
                            false,
                        )
                        .clicked()
                    {
                        event = Some(CanvasHudEvent::OrientNormalToSketch);
                    }

                    // Ringkasan pengukuran jika ada
                    if let Some(m) = measurement_summary {
                        if Self::hud_toggle_btn(
                            ui,
                            format!("{} {}", ICON_STRAIGHTEN.codepoint, m),
                            false,
                        )
                        .clicked()
                        {
                            event = Some(CanvasHudEvent::OpenMeasurements);
                        }
                    }
                });
            });

        event
    }

    /// Render badge dimensi mengambang putih langsung pada posisi 2D di kanvas.
    pub fn render_dimension_pill(ui: &mut Ui, pos_2d: Pos2, value_text: &str, locked: bool) {
        if !pos_2d.x.is_finite() || !pos_2d.y.is_finite() {
            return;
        }
        let painter = ui.painter();
        let lock_icon = if locked {
            format!("{} ", ICON_LOCK.codepoint)
        } else {
            "".to_string()
        };
        let full_text = format!("{}{}", lock_icon, value_text);

        let font = FontId::proportional(11.0);
        let galley = painter.layout_no_wrap(full_text, font, Color32::from_rgb(20, 20, 22));
        let rect = egui::Rect::from_center_size(pos_2d, galley.size() + Vec2::new(16.0, 8.0));

        // Gambar latar belakang pill putih/terang dengan bayangan
        painter.rect_filled(
            rect,
            10.0,
            Color32::from_rgba_premultiplied(245, 246, 250, 245),
        );
        painter.rect_stroke(
            rect,
            10.0,
            Stroke::new(1.0, Color32::from_gray(180)),
            StrokeKind::Inside,
        );
        painter.galley(
            rect.min + Vec2::new(8.0, 4.0),
            galley,
            Color32::from_rgb(20, 20, 22),
        );
    }

    /// Render badge dimensi mengambang yang DIPUTAR sejajar arah garis pengukuran
    /// (bukan selalu horizontal seperti `render_dimension_pill`) — dipakai label
    /// nominal jarak/sudut supaya menempel rapi di garisnya sendiri dan tidak
    /// numpuk visual dengan garis pengukuran lain yang miring. `angle_rad` harus
    /// SUDAH dinormalisasi pemanggil ke rentang -90°..90° (mis. lewat
    /// `Vec2::angle()` lalu di-`±π` kalau di luar rentang itu) supaya teksnya
    /// tidak pernah kebalik/terbaca dari bawah ke atas.
    pub fn render_dimension_pill_aligned(
        ui: &mut Ui,
        center_2d: Pos2,
        angle_rad: f32,
        value_text: &str,
    ) {
        if !center_2d.x.is_finite() || !center_2d.y.is_finite() || !angle_rad.is_finite() {
            return;
        }
        let painter = ui.painter();
        let font = FontId::proportional(11.0);
        let galley =
            painter.layout_no_wrap(value_text.to_string(), font, Color32::from_rgb(20, 20, 22));
        let half = (galley.size() + Vec2::new(16.0, 8.0)) * 0.5;
        let rot = egui::emath::Rot2::from_angle(angle_rad);

        // Sudut membulat (radius 10, sama seperti `render_dimension_pill` yang
        // tidak diputar) diaproksimasi jadi polygon konveks — rounded-rect
        // bawaan egui (`rect_filled`) tidak punya varian berotasi — lalu semua
        // titiknya diputar & digeser ke `center_2d`.
        let corners: Vec<Pos2> = rounded_rect_local_points(half, 10.0, 6)
            .into_iter()
            .map(|c| center_2d + rot * c.to_vec2())
            .collect();

        // Agak transparan (dari solid 245 -> 210) supaya garis kuning di
        // baliknya tetap samar kelihatan, bukan ketutup penuh sama pill-nya.
        painter.add(egui::epaint::PathShape::convex_polygon(
            corners,
            Color32::from_rgba_premultiplied(245, 246, 250, 210),
            Stroke::new(1.0, Color32::from_rgba_premultiplied(170, 170, 175, 210)),
        ));

        // `TextShape::pos` adalah pojok kiri-atas galley SEBELUM rotasi, dengan
        // pivot rotasi di titik itu juga — jadi dihitung mundur dari pusat
        // supaya, setelah diputar `rot`, teksnya jatuh center di `center_2d`.
        let text_pos = center_2d + rot * (Vec2::new(-half.x, -half.y) + Vec2::new(8.0, 4.0));
        let mut text_shape =
            egui::epaint::TextShape::new(text_pos, galley, Color32::from_rgb(20, 20, 22));
        text_shape.angle = angle_rad;
        painter.add(text_shape);
    }

    /// Render badge dimensi interaktif putih (dengan border biru bila aktif / hover)
    /// yang dapat diklik untuk memasukkan angka presisi.
    pub fn render_interactive_dimension_pill(
        ui: &mut Ui,
        pos_2d: Pos2,
        value_text: &str,
        is_active: bool,
    ) -> egui::Response {
        if !pos_2d.x.is_finite() || !pos_2d.y.is_finite() {
            return ui.allocate_rect(egui::Rect::NOTHING, egui::Sense::hover());
        }
        let font = FontId::proportional(11.5);
        let galley = ui.painter().layout_no_wrap(
            value_text.to_string(),
            font,
            Color32::from_rgb(20, 20, 25),
        );
        let size = galley.size() + Vec2::new(18.0, 10.0);
        let rect = egui::Rect::from_center_size(pos_2d, size);

        let response = ui.allocate_rect(rect, egui::Sense::click_and_drag());
        let is_hovered = response.hovered();

        // Background & border
        let bg_color = if is_active {
            Color32::from_rgba_premultiplied(235, 245, 255, 250)
        } else {
            Color32::from_rgba_premultiplied(250, 250, 252, 245)
        };
        let border_color = if is_active || is_hovered {
            ACCENT_BLUE
        } else {
            Color32::from_gray(185)
        };
        let stroke_width = if is_active { 1.8 } else { 1.0 };

        let painter = ui.painter();
        painter.rect_filled(rect, 8.0, bg_color);
        painter.rect_stroke(
            rect,
            8.0,
            Stroke::new(stroke_width, border_color),
            StrokeKind::Inside,
        );
        painter.galley(
            rect.min + Vec2::new(9.0, 5.0),
            galley,
            Color32::from_rgb(20, 20, 25),
        );

        response
    }

    /// Sepasang tombol bulat ✓ (commit) dan ✕ (batal) di kanan sebuah pill
    /// dimensi gizmo yang sedang menunggu konfirmasi nilai presisi. Ikon memakai
    /// font ikon project (bukan glyph Unicode) agar tidak tampil kotak.
    pub fn render_gizmo_confirm_buttons(
        ui: &mut Ui,
        id_salt: &str,
        pill_rect: Rect,
    ) -> Option<GizmoConfirmAction> {
        if !pill_rect.is_finite() || pill_rect.width() <= 0.0 {
            return None;
        }
        const BTN_D: f32 = 22.0;
        const GAP: f32 = 6.0;
        let mut action = None;
        let center_y = pill_rect.center().y;
        let commit_center = Pos2::new(pill_rect.right() + GAP + BTN_D * 0.5, center_y);
        let cancel_center = Pos2::new(commit_center.x + BTN_D + GAP * 0.5, center_y);

        let specs = [
            (
                "commit",
                commit_center,
                ICON_CHECK.codepoint,
                ACCENT_BLUE,
                Color32::WHITE,
                GizmoConfirmAction::Commit,
                "Terapkan (Enter)",
            ),
            (
                "cancel",
                cancel_center,
                ICON_CLOSE.codepoint,
                Color32::from_rgba_premultiplied(250, 250, 252, 245),
                Color32::from_rgb(90, 90, 100),
                GizmoConfirmAction::Cancel,
                "Batal (Esc)",
            ),
        ];
        for (name, center, icon, fill, fg, act, tip) in specs {
            let rect = Rect::from_center_size(center, Vec2::splat(BTN_D));
            let id = ui.scope_id().with(("ducad-gizmo-confirm", id_salt, name));
            ui.advance_cursor_after_rect(rect);
            let resp = ui.interact(rect, id, egui::Sense::click()).on_hover_text(tip);
            let hovered = resp.hovered();
            let painter = ui.painter();
            painter.circle_filled(center, BTN_D * 0.5, fill);
            painter.circle_stroke(
                center,
                BTN_D * 0.5,
                Stroke::new(
                    if hovered { 1.8 } else { 1.0 },
                    if hovered { ACCENT_BLUE } else { Color32::from_gray(185) },
                ),
            );
            painter.text(
                center,
                Align2::CENTER_CENTER,
                icon,
                FontId::proportional(13.0),
                fg,
            );
            if resp.clicked() {
                action = Some(act);
            }
        }
        action
    }

    /// Render badge dimensi interaktif yang DIPUTAR sejajar arah garis pengukuran
    /// (dengan border biru bila aktif / hover) yang dapat diklik untuk memasukkan angka presisi.
    pub fn render_interactive_dimension_pill_aligned(
        ui: &mut Ui,
        center_2d: Pos2,
        angle_rad: f32,
        value_text: &str,
        is_active: bool,
    ) -> egui::Response {
        if !center_2d.x.is_finite() || !center_2d.y.is_finite() || !angle_rad.is_finite() {
            return ui.allocate_rect(egui::Rect::NOTHING, egui::Sense::hover());
        }
        let font = FontId::proportional(11.5);
        let galley = ui.painter().layout_no_wrap(
            value_text.to_string(),
            font,
            Color32::from_rgb(20, 20, 25),
        );
        let half = (galley.size() + Vec2::new(18.0, 10.0)) * 0.5;
        let size = half * 2.0;
        let max_dim = size.x.max(size.y);
        let rect = egui::Rect::from_center_size(center_2d, Vec2::splat(max_dim));

        let response = ui.allocate_rect(rect, egui::Sense::click_and_drag());
        let is_hovered = response.hovered();

        let bg_color = if is_active {
            Color32::from_rgba_premultiplied(235, 245, 255, 250)
        } else if is_hovered {
            Color32::from_rgba_premultiplied(255, 255, 255, 250)
        } else {
            Color32::from_rgba_premultiplied(245, 246, 250, 220)
        };
        let border_color = if is_active || is_hovered {
            ACCENT_BLUE
        } else {
            Color32::from_rgba_premultiplied(170, 170, 175, 220)
        };
        let stroke_width = if is_active || is_hovered { 1.8 } else { 1.0 };

        let rot = egui::emath::Rot2::from_angle(angle_rad);
        let corners: Vec<Pos2> = rounded_rect_local_points(half, 8.0, 6)
            .into_iter()
            .map(|c| center_2d + rot * c.to_vec2())
            .collect();

        let painter = ui.painter();
        painter.add(egui::epaint::PathShape::convex_polygon(
            corners,
            bg_color,
            Stroke::new(stroke_width, border_color),
        ));

        let text_pos = center_2d + rot * (Vec2::new(-half.x, -half.y) + Vec2::new(9.0, 5.0));
        let mut text_shape =
            egui::epaint::TextShape::new(text_pos, galley, Color32::from_rgb(20, 20, 25));
        text_shape.angle = angle_rad;
        painter.add(text_shape);

        response
    }

    /// Render badge tombol "Copy" floating (gaya Shapr3D) di bawah Transform Gizmo.
    pub fn render_copy_toggle_badge(
        ui: &mut Ui,
        pos_2d: Pos2,
        is_copy_active: bool,
    ) -> egui::Response {
        if !pos_2d.x.is_finite() || !pos_2d.y.is_finite() {
            return ui.allocate_rect(egui::Rect::NOTHING, egui::Sense::hover());
        }
        let font = FontId::proportional(12.0);
        let text = "Copy";
        let galley = ui.painter().layout_no_wrap(
            text.to_string(),
            font.clone(),
            Color32::from_rgb(20, 20, 25),
        );
        let size = galley.size() + Vec2::new(20.0, 10.0);
        let rect = egui::Rect::from_center_size(pos_2d, size);

        let response = ui.allocate_rect(rect, egui::Sense::click());
        let is_hovered = response.hovered();

        let bg_color = if is_copy_active {
            Color32::from_rgb(40, 130, 250)
        } else if is_hovered {
            Color32::from_rgba_premultiplied(240, 245, 255, 250)
        } else {
            Color32::from_rgba_premultiplied(255, 255, 255, 245)
        };
        let text_color = if is_copy_active {
            Color32::WHITE
        } else {
            Color32::from_rgb(20, 20, 25)
        };
        let border_color = if is_copy_active || is_hovered {
            ACCENT_BLUE
        } else {
            Color32::from_gray(180)
        };

        let painter = ui.painter();
        painter.rect_filled(rect, 8.0, bg_color);
        painter.rect_stroke(
            rect,
            8.0,
            Stroke::new(1.2, border_color),
            StrokeKind::Inside,
        );
        let text_galley = painter.layout_no_wrap(text.to_string(), font, text_color);
        painter.galley(rect.min + Vec2::new(10.0, 5.0), text_galley, text_color);

        if is_hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }

        response
    }

    /// Render badge sudut interaktif (mis. "45.0°") yang dapat diklik untuk mengetik angka sudut rotasi.
    pub fn render_interactive_angle_pill(
        ui: &mut Ui,
        pos_2d: Pos2,
        value_text: &str,
        is_active: bool,
    ) -> egui::Response {
        if !pos_2d.x.is_finite() || !pos_2d.y.is_finite() {
            return ui.allocate_rect(egui::Rect::NOTHING, egui::Sense::hover());
        }
        let font = FontId::proportional(11.5);
        let galley = ui.painter().layout_no_wrap(
            value_text.to_string(),
            font,
            Color32::from_rgb(20, 20, 25),
        );
        let size = galley.size() + Vec2::new(18.0, 10.0);
        let rect = egui::Rect::from_center_size(pos_2d, size);

        let response = ui.allocate_rect(rect, egui::Sense::click_and_drag());
        let is_hovered = response.hovered();

        let bg_color = if is_active {
            Color32::from_rgba_premultiplied(235, 245, 255, 250)
        } else {
            Color32::from_rgba_premultiplied(250, 250, 252, 245)
        };
        let border_color = if is_active || is_hovered {
            ACCENT_BLUE
        } else {
            Color32::from_gray(185)
        };
        let stroke_width = if is_active { 1.8 } else { 1.0 };

        let painter = ui.painter();
        painter.rect_filled(rect, 8.0, bg_color);
        painter.rect_stroke(
            rect,
            8.0,
            Stroke::new(stroke_width, border_color),
            StrokeKind::Inside,
        );
        painter.galley(
            rect.min + Vec2::new(9.0, 5.0),
            galley,
            Color32::from_rgb(20, 20, 25),
        );

        response
    }

    /// Area sense-drag utk gizmo panah dua-sisi push/pull/extrude/rounding.
    ///
    /// `id_salt` WAJIB unik per handle dan stabil antar-frame. Id tidak boleh
    /// memakai id otomatis egui (`allocate_rect`) karena id itu bergantung pada
    /// jumlah widget yang dialokasikan sebelumnya di frame tersebut; bila jumlah
    /// itu berubah di tengah drag (mis. overlay sketch berhenti digambar saat
    /// aplikasi otomatis pindah ke mode 3D), egui kehilangan drag yang sedang
    /// berjalan dan `drag_stopped()` tidak pernah dilaporkan.
    pub fn render_draggable_double_arrow_handle(
        ui: &mut Ui,
        id_salt: impl std::hash::Hash + std::fmt::Debug,
        pos_2d: Pos2,
        is_dragging: bool,
        dir_2d: Option<Vec2>,
    ) -> egui::Response {
        let id = ui.scope_id().with(("ducad-double-arrow-handle", id_salt));
        if !pos_2d.x.is_finite() || !pos_2d.y.is_finite() {
            return ui.interact(egui::Rect::NOTHING, id, egui::Sense::hover());
        }
        // Area interaktif diperbesar agar sangat mudah disentuh & di-drag
        let rect = egui::Rect::from_center_size(pos_2d, Vec2::splat(52.0));
        ui.advance_cursor_after_rect(rect);
        let response = ui.interact(rect, id, egui::Sense::drag());
        let is_hovered = response.hovered();

        let dir_u = match dir_2d {
            Some(d) if d.length() > 1e-4 => d.normalized(),
            _ => Vec2::new(0.0, -1.0),
        };

        if is_hovered || is_dragging {
            let cursor = if dir_u.x.abs() > dir_u.y.abs() * 2.0 {
                egui::CursorIcon::ResizeHorizontal
            } else if dir_u.y.abs() > dir_u.x.abs() * 2.0 {
                egui::CursorIcon::ResizeVertical
            } else if dir_u.x * dir_u.y < 0.0 {
                egui::CursorIcon::ResizeNeSw
            } else {
                egui::CursorIcon::ResizeNwSe
            };
            ui.ctx().set_cursor_icon(cursor);
        }

        // --- VISUAL ---
        let painter = ui.painter();
        let accent = if is_dragging {
            Color32::from_rgb(0, 230, 200)
        } else if is_hovered {
            Color32::from_rgb(80, 215, 255)
        } else {
            Color32::from_rgb(0, 180, 255)
        };
        let bg = Color32::from_rgba_premultiplied(10, 20, 35, 230);

        // Hover / Drag glowing halo ring
        if is_hovered || is_dragging {
            painter.circle_filled(
                pos_2d,
                15.0,
                Color32::from_rgba_premultiplied(0, 180, 255, 40),
            );
        }

        // Diamond background
        let r = if is_dragging { 9.0 } else { 7.5 };
        let diamond = vec![
            pos_2d + Vec2::new(0.0, -r),
            pos_2d + Vec2::new(r, 0.0),
            pos_2d + Vec2::new(0.0, r),
            pos_2d + Vec2::new(-r, 0.0),
        ];
        painter.add(egui::Shape::convex_polygon(
            diamond.clone(),
            bg,
            Stroke::new(1.8, accent),
        ));

        // Double arrow along dir_u
        let arrow_len = if is_dragging { 14.0 } else { 12.0 };
        let perp = Vec2::new(-dir_u.y, dir_u.x) * 2.5;

        for sign in [-1.0f32, 1.0f32] {
            let tip = pos_2d + dir_u * (r + arrow_len) * sign;
            let base = pos_2d + dir_u * r * sign;
            painter.line_segment([base, tip], Stroke::new(1.8, accent));
            // Arrowhead
            let head_size = 5.5;
            let side1 = tip - dir_u * head_size * sign + perp;
            let side2 = tip - dir_u * head_size * sign - perp;
            painter.add(egui::Shape::convex_polygon(
                vec![tip, side1, side2],
                accent,
                Stroke::NONE,
            ));
        }

        response
    }

    /// Crosshair "+" draggable
    pub fn render_draggable_move_handle(
        ui: &mut Ui,
        pos_2d: Pos2,
        is_dragging: bool,
        is_armed: bool,
    ) -> egui::Response {
        if !pos_2d.x.is_finite() || !pos_2d.y.is_finite() {
            return ui.allocate_rect(egui::Rect::NOTHING, egui::Sense::hover());
        }
        let active = is_dragging || is_armed;
        let arm = if active { 5.0 } else { 3.5 };
        let dot_radius = if active { 1.5 } else { 1.0 };
        let gap = dot_radius + 0.5;
        let rect = egui::Rect::from_center_size(pos_2d, Vec2::splat(arm * 2.0 + 8.0));
        let response = ui.allocate_rect(rect, egui::Sense::click_and_drag());
        let is_hovered = response.hovered();

        if is_hovered || active {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Move);
        }

        let painter = ui.painter();
        let blend_color = Color32::from_rgb(77, 166, 255);

        if is_hovered || is_dragging {
            painter.circle_filled(pos_2d, arm + 3.0, blend_color.gamma_multiply(0.22));
        } else if is_armed {
            painter.circle_stroke(
                pos_2d,
                arm + 3.0,
                Stroke::new(1.0, blend_color.gamma_multiply(0.8)),
            );
        }

        painter.circle_filled(pos_2d, dot_radius, blend_color);
        if active {
            painter.circle_stroke(pos_2d, dot_radius, Stroke::new(0.8, Color32::WHITE));
        }

        let stroke_w = if active { 1.4 } else { 1.0 };
        let stroke = Stroke::new(stroke_w, blend_color);
        painter.line_segment(
            [pos_2d - Vec2::new(arm, 0.0), pos_2d - Vec2::new(gap, 0.0)],
            stroke,
        );
        painter.line_segment(
            [pos_2d + Vec2::new(gap, 0.0), pos_2d + Vec2::new(arm, 0.0)],
            stroke,
        );
        painter.line_segment(
            [pos_2d - Vec2::new(0.0, arm), pos_2d - Vec2::new(0.0, gap)],
            stroke,
        );
        painter.line_segment(
            [pos_2d + Vec2::new(0.0, gap), pos_2d + Vec2::new(0.0, arm)],
            stroke,
        );

        response
    }

    /// Render animasi interaktif panduan Revolve di atas kanvas beserta tombol cepat pengaturan sudut dan arah putar.
    #[allow(clippy::too_many_arguments)]
    pub fn render_revolve_animated_guide(
        ui: &mut Ui,
        canvas_rect: Rect,
        pending_points_count: usize,
        has_selection: bool,
        current_angle: f64,
        angle_input: &mut String,
        is_reversed: bool,
        is_staged: bool,
        _time: f64,
    ) -> Option<RevolveHudAction> {
        ui.ctx().request_repaint();

        if angle_input.is_empty() {
            *angle_input = format!("{:.0}", current_angle);
        }

        let step_text = if !has_selection {
            t!("hud-revolve-prompt-select")
        } else if is_staged {
            t!("hud-revolve-prompt-ready")
        } else if pending_points_count == 0 {
            t!("hud-revolve-prompt-step-1")
        } else {
            t!("hud-revolve-prompt-step-2")
        };

        let banner_w = if is_staged { 800.0 } else { 680.0 };
        let hud_action = Self::render_header_hud_container(
            ui,
            canvas_rect,
            banner_w,
            is_staged,
            "ducad-hud-revolve-banner",
            |ui| {
                let mut action = None;
                Self::hud_title(ui, &step_text, is_staged);
                ui.separator();

                // Tombol Pilihan Sudut Preset (90°, 180°, 270°, 360°)
                ui.label(
                    RichText::new(format!("{}:", t!("param-angle")))
                        .size(10.0)
                        .color(TEXT_SECONDARY),
                );
                for &deg in &[90.0, 180.0, 270.0, 360.0] {
                    let is_active = (current_angle - deg).abs() < 1e-3;
                    let label = format!("{:.0}°", deg);
                    if Self::hud_circle_btn(ui, &label, is_active).clicked() {
                        *angle_input = format!("{:.0}", deg);
                        action = Some(RevolveHudAction::SetAngle(deg));
                    }
                }

                // Input Sudut Kustom
                let angle_edit = egui::TextEdit::singleline(angle_input)
                    .desired_width(40.0)
                    .font(egui::FontId::proportional(10.5))
                    .margin(egui::Margin::symmetric(4, 2));
                let resp = ui.add(angle_edit);
                if resp.changed() {
                    if let Ok(val) = angle_input.trim().parse::<f64>() {
                        if val > 0.0 && val <= 360.0 {
                            action = Some(RevolveHudAction::SetAngle(val));
                        }
                    }
                }
                ui.label(RichText::new("°").size(10.0).color(TEXT_SECONDARY));

                ui.separator();

                // Tombol Toggle Arah Putar (CW vs CCW)
                let dir_text = if is_reversed {
                    format!("{}: CW", t!("param-direction"))
                } else {
                    format!("{}: CCW", t!("param-direction"))
                };
                if Self::hud_toggle_btn(ui, &dir_text, is_reversed).clicked() {
                    action = Some(RevolveHudAction::ToggleReverse);
                }

                if is_staged {
                    ui.separator();
                    // Tombol Konfirmasi Selesai / Terapkan
                    if Self::hud_commit_btn(ui, t!("hud-apply-enter")).clicked() {
                        action = Some(RevolveHudAction::Commit);
                    }
                }
                if Self::hud_cancel_btn(ui, t!("busy-cancel")).clicked() {
                    action = Some(RevolveHudAction::Cancel);
                }

                action
            },
        );

        // 2. Mini Tutorial Animated Pointer Card di pojok kiri bawah kanvas
        let card_w = 240.0;
        let card_h = 145.0;
        let guide_center = Pos2::new(
            canvas_rect.left() + card_w * 0.5 + 20.0,
            canvas_rect.bottom() - card_h * 0.5 - 20.0,
        );
        let card_rect = egui::Rect::from_center_size(guide_center, Vec2::new(card_w, card_h));

        let painter = ui.painter();
        painter.rect_filled(
            card_rect,
            10.0,
            Color32::from_rgba_premultiplied(18, 20, 26, 235),
        );
        painter.rect_stroke(
            card_rect,
            10.0,
            Stroke::new(1.0, BORDER_SUBTLE),
            StrokeKind::Inside,
        );

        let p_top = Pos2::new(card_rect.left() + 10.0, card_rect.top() + 8.0);
        painter.text(
            p_top,
            Align2::LEFT_TOP,
            t!("tool-revolve-name"),
            egui::FontId::proportional(10.0),
            TEXT_SECONDARY,
        );

        let p_step = Pos2::new(card_rect.left() + 10.0, card_rect.top() + 21.0);
        painter.text(
            p_step,
            Align2::LEFT_TOP,
            &step_text,
            egui::FontId::proportional(11.0),
            if is_staged {
                ACCENT_GREEN
            } else {
                ACCENT_ORANGE
            },
        );

        let c_sketch = Pos2::new(card_rect.left() + 65.0, card_rect.center().y + 8.0);
        let axis_x = card_rect.left() + 115.0;
        let r_sketch = egui::Rect::from_center_size(c_sketch, Vec2::new(32.0, 42.0));

        painter.rect_filled(
            r_sketch,
            2.0,
            if has_selection {
                ACCENT_BLUE.gamma_multiply(0.35)
            } else {
                Color32::from_rgba_premultiplied(40, 44, 52, 100)
            },
        );
        painter.rect_stroke(
            r_sketch,
            2.0,
            Stroke::new(
                1.5,
                if has_selection {
                    ACCENT_BLUE
                } else {
                    TEXT_MUTED
                },
            ),
            StrokeKind::Inside,
        );

        let a1 = Pos2::new(axis_x, card_rect.top() + 40.0);
        let a2 = Pos2::new(axis_x, card_rect.bottom() - 35.0);
        painter.line_segment(
            [a1, a2],
            Stroke::new(
                1.5,
                if is_staged {
                    ACCENT_GREEN
                } else {
                    ACCENT_ORANGE
                },
            ),
        );

        if is_staged {
            let rot_c = Pos2::new(axis_x, card_rect.center().y + 8.0);
            painter.circle_stroke(
                rot_c,
                18.0,
                Stroke::new(1.2, ACCENT_GREEN.gamma_multiply(0.8)),
            );
        }

        let p_tip = Pos2::new(card_rect.left() + 10.0, card_rect.bottom() - 10.0);
        painter.text(
            p_tip,
            Align2::LEFT_BOTTOM,
            t!("hud-revolve-prompt-ready"),
            egui::FontId::proportional(9.0),
            TEXT_MUTED,
        );

        hud_action
    }

    /// Render Top Bar HUD mengambang untuk mode Loft 3D (seperti Revolve)
    /// + modal dialog Penyelarasan Titik Pusat jika titik tengah belum menyatu.
    #[allow(clippy::too_many_arguments)]
    pub fn render_loft_top_bar_hud(
        ui: &mut Ui,
        canvas_rect: Rect,
        selected_regions_count: usize,
        current_height: f64,
        height_input: &mut String,
        centroids_offset: Option<f64>,
        alignment_dismissed: bool,
        is_flipped: bool,
        is_staged: bool,
    ) -> Option<LoftHudAction> {
        let is_ready = selected_regions_count == 2;
        let banner_w = 780.0;

        let mut hud_action = Self::render_header_hud_container(
            ui,
            canvas_rect,
            banner_w,
            is_staged || is_ready,
            "ducad-hud-loft-banner",
            |ui| {
                let mut action = None;
                let step_text = match selected_regions_count {
                    0 => t!("hud-loft-prompt-0"),
                    1 => t!("hud-loft-prompt-1"),
                    _ => t!("hud-loft-prompt-ready"),
                };

                Self::hud_title(ui, &step_text, is_staged || is_ready);
                ui.separator();

                // Tombol Pilihan Tinggi Preset (10mm, 20mm, 30mm, 50mm, 100mm)
                ui.label(
                    RichText::new(format!("{}:", t!("param-height")))
                        .size(10.0)
                        .color(TEXT_SECONDARY),
                );
                for &h in &[10.0, 20.0, 30.0, 50.0, 100.0] {
                    let is_active = (current_height - h).abs() < 1e-3;
                    let label = format!("{:.0}", h);
                    if Self::hud_circle_btn(ui, &label, is_active).clicked() {
                        *height_input = format!("{:.1}", h);
                        action = Some(LoftHudAction::SetHeight(h));
                    }
                }

                // Input Tinggi Kustom (Manual TextEdit misal 20.0 mm)
                let height_edit = egui::TextEdit::singleline(height_input)
                    .desired_width(44.0)
                    .font(egui::FontId::proportional(10.5))
                    .margin(egui::Margin::symmetric(4, 2));
                let resp = ui.add(height_edit);
                if resp.changed() {
                    if let Ok(val) = height_input.trim().parse::<f64>() {
                        if val > 0.0 {
                            action = Some(LoftHudAction::SetHeight(val));
                        }
                    }
                }
                ui.label(RichText::new("mm").size(10.0).color(TEXT_SECONDARY));

                if is_ready {
                    ui.separator();
                    // Tombol Balik Posisi Atas / Bawah
                    let flip_label = if is_flipped {
                        format!("↕ {}: 2", t!("param-direction"))
                    } else {
                        format!("↕ {}: 1", t!("param-direction"))
                    };
                    if Self::hud_toggle_btn(ui, &flip_label, is_flipped).clicked() {
                        action = Some(LoftHudAction::ToggleFlip);
                    }

                    ui.separator();
                    // Tombol Selesai (Commit)
                    let main_label = t!("hud-loft-create-enter");
                    if Self::hud_commit_btn(ui, main_label).clicked() {
                        action = Some(LoftHudAction::Commit);
                    }
                }
                if Self::hud_cancel_btn(ui, t!("busy-cancel")).clicked() {
                    action = Some(LoftHudAction::Cancel);
                }
                action
            },
        );

        // 2. Dialog Modal / Floating Card Penyelarasan Titik Pusat jika centroid offset > 0.1 mm
        if is_ready && !alignment_dismissed {
            if let Some(dist) = centroids_offset {
                if dist > 0.1 {
                    let modal_w = 400.0;
                    let modal_h = 105.0;
                    let modal_pos = Pos2::new(canvas_rect.center().x, canvas_rect.top() + 160.0);
                    let modal_rect =
                        egui::Rect::from_center_size(modal_pos, Vec2::new(modal_w, modal_h));

                    ui.painter().rect_filled(
                        modal_rect,
                        10.0,
                        Color32::from_rgba_premultiplied(20, 24, 34, 250),
                    );
                    ui.painter().rect_stroke(
                        modal_rect,
                        10.0,
                        Stroke::new(1.2, ACCENT_ORANGE),
                        StrokeKind::Inside,
                    );

                    let mut modal_ui =
                        ui.new_child(egui::UiBuilder::new().max_rect(modal_rect.shrink(10.0)));
                    modal_ui.vertical_centered(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(t!("hud-loft-warn-unaligned"))
                                    .size(12.0)
                                    .strong()
                                    .color(ACCENT_ORANGE),
                            );
                            ui.label(
                                RichText::new(format!("(Offset: {:.1} mm)", dist))
                                    .size(11.0)
                                    .color(TEXT_SECONDARY),
                            );
                        });
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(t!("hud-loft-align-desc"))
                                .size(10.5)
                                .color(TEXT_SECONDARY),
                        );
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            let align_btn = egui::Button::new(
                                RichText::new(t!("hud-loft-align-center"))
                                    .size(11.0)
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(ACCENT_BLUE);
                            if ui.add(align_btn).clicked() {
                                hud_action = Some(LoftHudAction::AlignCentroids);
                            }

                            ui.add_space(8.0);
                            let keep_btn = egui::Button::new(
                                RichText::new(t!("hud-loft-keep-offset"))
                                    .size(10.5)
                                    .color(TEXT_PRIMARY),
                            )
                            .fill(Color32::from_rgba_premultiplied(50, 55, 65, 200));
                            if ui.add(keep_btn).clicked() {
                                hud_action = Some(LoftHudAction::DismissAlignmentDialog);
                            }
                        });
                    });
                }
            }
        }

        hud_action
    }

    /// Render Top Bar HUD mengambang untuk mode Shell / Hollow 3D (seperti Revolve & Loft).
    ///
    /// `has_target`: ada body/face yang akan di-shell. `faces_count`: jumlah
    /// sisi yang dipilih untuk dibuka; `0` → tampilkan 6 tombol arah
    /// (`direction` aktif). `depth_input`: kedalaman rongga, `0` = penuh.
    #[allow(clippy::too_many_arguments)]
    pub fn render_shell_top_bar_hud(
        ui: &mut Ui,
        canvas_rect: Rect,
        has_target: bool,
        faces_count: usize,
        direction: ducad_kernel::Direction,
        current_thickness: f64,
        thickness_input: &mut String,
        depth_input: &mut String,
    ) -> Option<ShellHudAction> {
        use ducad_kernel::Direction;
        let banner_w = if has_target { 920.0 } else { 480.0 };
        Self::render_header_hud_container(
            ui,
            canvas_rect,
            banner_w,
            has_target,
            "ducad-hud-shell-banner",
            |ui| {
                let mut hud_action = None;

                if !has_target {
                    Self::hud_title(ui, t!("hud-shell-prompt-select"), false);
                    if Self::hud_cancel_btn(ui, t!("busy-cancel")).clicked() {
                        hud_action = Some(ShellHudAction::Cancel);
                    }
                    return hud_action;
                }

                if faces_count == 0 {
                    // Belum ada sisi yang diklik: buka sisi terjauh ke arah sumbu pilihan.
                    Self::hud_title(ui, t!("hud-shell-open-dir"), true);
                    for (dir, label) in [
                        (Direction::PosX, "+X"),
                        (Direction::NegX, "-X"),
                        (Direction::PosY, "+Y"),
                        (Direction::NegY, "-Y"),
                        (Direction::PosZ, "+Z"),
                        (Direction::NegZ, "-Z"),
                    ] {
                        if Self::hud_circle_btn(ui, label, dir == direction).clicked() {
                            hud_action = Some(ShellHudAction::SetDirection(dir));
                        }
                    }
                } else {
                    Self::hud_title(ui, t!("hud-shell-faces-open", count = faces_count), true);
                }

                ui.separator();

                // Quick Preset Buttons [1 mm, 2 mm, 3 mm, 5 mm]
                ui.label(
                    RichText::new(format!("{}:", t!("param-thickness")))
                        .size(10.0)
                        .color(TEXT_SECONDARY),
                );
                for &t in &[1.0, 2.0, 3.0, 5.0] {
                    let is_active = (current_thickness - t).abs() < 0.05;
                    let label = format!("{:.0}", t);
                    if Self::hud_circle_btn(ui, &label, is_active).clicked() {
                        *thickness_input = format!("{:.1}", t);
                        hud_action = Some(ShellHudAction::SetThickness(t));
                    }
                }

                // Input Textbox Tebal
                let text_edit = egui::TextEdit::singleline(thickness_input)
                    .desired_width(44.0)
                    .font(egui::FontId::monospace(10.5));
                let resp = ui.add(text_edit);
                if resp.changed() {
                    if let Ok(t) = thickness_input.trim().parse::<f64>() {
                        hud_action = Some(ShellHudAction::SetThickness(t));
                    }
                }
                ui.label(RichText::new("mm").size(10.0).color(TEXT_SECONDARY));

                ui.separator();

                // Kedalaman rongga dari sisi terbuka (0 = rongga penuh). Hanya
                // bermakna bila persis satu sisi dibuka.
                let depth_enabled = faces_count <= 1;
                ui.label(
                    RichText::new(format!("{}:", t!("param-depth")))
                        .size(10.0)
                        .color(TEXT_SECONDARY),
                )
                .on_hover_text(t!("hud-shell-depth-hint"));
                ui.add_enabled(
                    depth_enabled,
                    egui::TextEdit::singleline(depth_input)
                        .desired_width(44.0)
                        .hint_text("0")
                        .font(egui::FontId::monospace(10.5)),
                )
                .on_hover_text(t!("hud-shell-depth-hint"))
                .on_disabled_hover_text(t!("hud-shell-depth-single-face"));
                ui.label(RichText::new("mm").size(10.0).color(TEXT_SECONDARY));

                ui.separator();
                // Tombol Eksekusi Shell (Commit)
                if Self::hud_commit_btn(ui, t!("hud-shell-exec-enter")).clicked() {
                    hud_action = Some(ShellHudAction::Commit);
                }
                if Self::hud_cancel_btn(ui, t!("busy-cancel")).clicked() {
                    hud_action = Some(ShellHudAction::Cancel);
                }

                hud_action
            },
        )
    }

    /// Render Top Bar HUD mengambang untuk mode Rib / Tulang Penguat 3D (Stiffener Support).
    #[allow(clippy::too_many_arguments)]
    pub fn render_rib_top_bar_hud(
        ui: &mut Ui,
        canvas_rect: Rect,
        has_geometry: bool,
        angle_input: &mut String,
        thickness_input: &mut String,
        depth_input: &mut String,
        draft_input: &mut String,
    ) -> Option<RibHudAction> {
        let banner_w = 760.0;
        Self::render_header_hud_container(
            ui,
            canvas_rect,
            banner_w,
            has_geometry,
            "ducad-hud-rib-banner",
            |ui| {
                let mut hud_action = None;
                let step_text = if has_geometry {
                    format!("{} Face Terpilih", ICON_FOUNDATION.codepoint)
                } else {
                    format!("{} Pilih Face Casing", ICON_FOUNDATION.codepoint)
                };

                Self::hud_title(ui, step_text, has_geometry);

                if has_geometry {
                    ui.separator();

                    // Angle Input & Preset Buttons (0° Horisontal, 45° Diagonal, 90° Vertikal)
                    ui.label(RichText::new("Sudut:").size(10.0).color(TEXT_SECONDARY));
                    let current_ang = angle_input.trim().parse::<f64>().unwrap_or(0.0);
                    for &(deg, lbl) in &[(0.0, "0°"), (45.0, "45°"), (90.0, "90°")] {
                        if Self::hud_circle_btn(ui, lbl, (current_ang - deg).abs() < 1e-2).clicked()
                        {
                            *angle_input = format!("{:.1}", deg);
                            hud_action = Some(RibHudAction::SetAngle(deg));
                        }
                    }

                    let ang_edit = egui::TextEdit::singleline(angle_input)
                        .desired_width(30.0)
                        .font(egui::FontId::monospace(10.5));
                    if ui.add(ang_edit).changed() {
                        if let Ok(a) = angle_input.trim().parse::<f64>() {
                            hud_action = Some(RibHudAction::SetAngle(a));
                        }
                    }
                    ui.label(RichText::new("°").size(10.0).color(TEXT_SECONDARY));

                    ui.separator();
                    // Thickness input
                    ui.label(
                        RichText::new(format!("{}:", t!("param-thickness")))
                            .size(10.0)
                            .color(TEXT_SECONDARY),
                    );
                    let thick_edit = egui::TextEdit::singleline(thickness_input)
                        .desired_width(34.0)
                        .font(egui::FontId::monospace(10.5));
                    if ui.add(thick_edit).changed() {
                        if let Ok(t) = thickness_input.trim().parse::<f64>() {
                            hud_action = Some(RibHudAction::SetThickness(t));
                        }
                    }
                    ui.label(RichText::new("mm").size(10.0).color(TEXT_SECONDARY));

                    ui.separator();
                    // Depth input
                    ui.label(
                        RichText::new(format!("{}:", t!("param-depth")))
                            .size(10.0)
                            .color(TEXT_SECONDARY),
                    );
                    let depth_edit = egui::TextEdit::singleline(depth_input)
                        .desired_width(34.0)
                        .font(egui::FontId::monospace(10.5));
                    if ui.add(depth_edit).changed() {
                        if let Ok(d) = depth_input.trim().parse::<f64>() {
                            hud_action = Some(RibHudAction::SetDepth(d));
                        }
                    }
                    ui.label(RichText::new("mm").size(10.0).color(TEXT_SECONDARY));

                    ui.separator();
                    // Draft angle input
                    ui.label(
                        RichText::new(format!("{}:", t!("param-draft")))
                            .size(10.0)
                            .color(TEXT_SECONDARY),
                    );
                    let draft_edit = egui::TextEdit::singleline(draft_input)
                        .desired_width(30.0)
                        .font(egui::FontId::monospace(10.5));
                    if ui.add(draft_edit).changed() {
                        if let Ok(d) = draft_input.trim().parse::<f64>() {
                            hud_action = Some(RibHudAction::SetDraftAngle(d));
                        }
                    }
                    ui.label(RichText::new("°").size(10.0).color(TEXT_SECONDARY));

                    ui.separator();
                    if Self::hud_commit_btn(ui, t!("hud-rib-exec-enter")).clicked() {
                        hud_action = Some(RibHudAction::Commit);
                    }
                }
                if Self::hud_cancel_btn(ui, t!("busy-cancel")).clicked() {
                    hud_action = Some(RibHudAction::Cancel);
                }

                hud_action
            },
        )
    }

    /// Render Top Bar HUD mengambang untuk mode Draft Angle 3D (Kemiringan Cetakan)
    pub fn render_draft_top_bar_hud(
        ui: &mut Ui,
        canvas_rect: Rect,
        selected_faces_count: usize,
        current_angle: f64,
        angle_input: &mut String,
        current_pull_dir: &mut DraftPullDir,
    ) -> Option<DraftHudAction> {
        let has_face_selection = selected_faces_count > 0;
        let banner_w = 720.0;

        Self::render_header_hud_container(
            ui,
            canvas_rect,
            banner_w,
            has_face_selection,
            "ducad-hud-draft-banner",
            |ui| {
                let mut hud_action = None;
                let step_text = if selected_faces_count > 0 {
                    t!("popup-draft-faces-count", count = selected_faces_count)
                } else {
                    t!("popup-draft-no-face")
                };

                Self::hud_title(ui, format!("📐 {}", &step_text), has_face_selection);

                if has_face_selection {
                    ui.separator();

                    // Quick Preset Buttons [1°, 2°, 3°, 5°, 7°]
                    ui.label(
                        RichText::new(format!("{}:", t!("param-draft-angle")))
                            .size(10.0)
                            .color(TEXT_SECONDARY),
                    );
                    for &a in &[1.0, 2.0, 3.0, 5.0, 7.0] {
                        let is_active = (current_angle - a).abs() < 0.05;
                        let label = format!("{:.0}°", a);
                        if Self::hud_circle_btn(ui, &label, is_active).clicked() {
                            *angle_input = format!("{:.1}", a);
                            hud_action = Some(DraftHudAction::SetAngle(a));
                        }
                    }

                    // Input Textbox Sudut
                    let text_edit = egui::TextEdit::singleline(angle_input)
                        .desired_width(36.0)
                        .font(egui::FontId::monospace(10.5));
                    if ui.add(text_edit).changed() {
                        if let Ok(a) = angle_input.trim().parse::<f64>() {
                            hud_action = Some(DraftHudAction::SetAngle(a));
                        }
                    }
                    ui.label(RichText::new("°").size(10.0).color(TEXT_SECONDARY));

                    ui.separator();
                    // Dropdown Arah Bukaan Cetakan (Pull Direction)
                    ui.label(
                        RichText::new(format!("{}:", t!("param-pull-dir")))
                            .size(10.0)
                            .color(TEXT_SECONDARY),
                    );
                    egui::ComboBox::from_id_salt("ducad-draft-top-hud-pull-dir")
                        .selected_text(
                            RichText::new(current_pull_dir.label())
                                .size(10.5)
                                .color(TEXT_PRIMARY),
                        )
                        .width(80.0)
                        .show_ui(ui, |ui| crate::theme::glass_menu(ui, |ui| {
                            for dir in &[
                                DraftPullDir::PosZ,
                                DraftPullDir::NegZ,
                                DraftPullDir::PosY,
                                DraftPullDir::NegY,
                                DraftPullDir::PosX,
                                DraftPullDir::NegX,
                            ] {
                                if ui
                                    .selectable_value(
                                        current_pull_dir,
                                        *dir,
                                        RichText::new(dir.label()).size(10.5),
                                    )
                                    .clicked()
                                {
                                    hud_action = Some(DraftHudAction::SetPullDir(*dir));
                                }
                            }
                        }));

                    ui.separator();
                    // Tombol Eksekusi Draft Angle (Commit)
                    if Self::hud_commit_btn(ui, format!("✔ {}", t!("popup-draft-apply"))).clicked()
                    {
                        hud_action = Some(DraftHudAction::Commit);
                    }
                }
                if Self::hud_cancel_btn(ui, t!("busy-cancel")).clicked() {
                    hud_action = Some(DraftHudAction::Cancel);
                }

                hud_action
            },
        )
    }

    /// Render Top Bar HUD mengambang untuk mode Split Body & Split Face 3D
    pub fn render_split_top_bar_hud(
        ui: &mut Ui,
        canvas_rect: Rect,
        has_target_body: bool,
        split_mode: &mut SplitMode,
        current_plane: &mut SplitPlaneKind,
        offset_val: f64,
        offset_input: &mut String,
    ) -> Option<SplitHudAction> {
        let banner_w = 720.0;
        Self::render_header_hud_container(
            ui,
            canvas_rect,
            banner_w,
            has_target_body,
            "ducad-hud-split-banner",
            |ui| {
                let mut hud_action = None;

                Self::hud_title(ui, "✂ Split", has_target_body);

                if !has_target_body {
                    ui.separator();
                    ui.label(
                        RichText::new(t!("popup-split-no-body"))
                            .size(10.5)
                            .color(TEXT_MUTED),
                    );
                    return None;
                }

                ui.separator();

                // Mode Selector: [Body] [Face]
                for mode in &[SplitMode::SplitBody, SplitMode::SplitFace] {
                    let is_active = *split_mode == *mode;
                    if Self::hud_toggle_btn(ui, mode.label(), is_active).clicked() {
                        *split_mode = *mode;
                        hud_action = Some(SplitHudAction::SetMode(*mode));
                    }
                }

                ui.separator();

                // Dropdown Bidang (Plane)
                ui.label(
                    RichText::new(format!("{}:", t!("popup-split-plane")))
                        .size(10.0)
                        .color(TEXT_SECONDARY),
                );
                egui::ComboBox::from_id_salt("ducad-split-top-hud-plane")
                    .selected_text(
                        RichText::new(current_plane.label())
                            .size(10.5)
                            .color(TEXT_PRIMARY),
                    )
                    .width(85.0)
                    .show_ui(ui, |ui| crate::theme::glass_menu(ui, |ui| {
                        for pln in &[
                            SplitPlaneKind::XY,
                            SplitPlaneKind::XZ,
                            SplitPlaneKind::YZ,
                            SplitPlaneKind::PickedFace,
                        ] {
                            if ui
                                .selectable_value(
                                    current_plane,
                                    *pln,
                                    RichText::new(pln.label()).size(10.5),
                                )
                                .clicked()
                            {
                                hud_action = Some(SplitHudAction::SetPlane(*pln));
                            }
                        }
                    }));

                ui.separator();

                // Offset Input & Quick Buttons
                ui.label(
                    RichText::new(format!("{}:", t!("popup-split-offset")))
                        .size(10.0)
                        .color(TEXT_SECONDARY),
                );

                for &off in &[-10.0, 0.0, 10.0] {
                    let is_active = (offset_val - off).abs() < 0.05;
                    let label = format!("{:+0.0}", off);
                    if Self::hud_circle_btn(ui, &label, is_active).clicked() {
                        *offset_input = format!("{:.1}", off);
                        hud_action = Some(SplitHudAction::SetOffset(off));
                    }
                }

                let text_edit = egui::TextEdit::singleline(offset_input)
                    .desired_width(36.0)
                    .font(egui::FontId::monospace(10.5));
                let resp = ui.add(text_edit);
                if resp.changed() {
                    if let Ok(val) = offset_input.trim().parse::<f64>() {
                        hud_action = Some(SplitHudAction::SetOffset(val));
                    }
                }
                ui.label(RichText::new("mm").size(10.0).color(TEXT_SECONDARY));

                ui.separator();
                // Tombol Eksekusi
                let btn_label = match *split_mode {
                    SplitMode::SplitBody => format!("✔ {}", t!("popup-split-apply")),
                    SplitMode::SplitFace => format!("✔ {}", t!("popup-split-apply-face")),
                };
                if Self::hud_commit_btn(ui, &btn_label).clicked() {
                    hud_action = Some(SplitHudAction::Commit);
                }
                if Self::hud_cancel_btn(ui, t!("busy-cancel")).clicked() {
                    hud_action = Some(SplitHudAction::Cancel);
                }

                hud_action
            },
        )
    }

    /// Render Top Bar HUD mengambang untuk pembuatan Datum Reference Plane 3D Bebas
    #[allow(clippy::too_many_arguments)]
    pub fn render_datum_plane_hud(
        ui: &mut Ui,
        canvas_rect: Rect,
        mode: &mut DatumPlaneMode,
        base_plane_idx: &mut usize,
        plane_names: &[(usize, String)],
        offset_val: f64,
        offset_input: &mut String,
        angle_val: f64,
        angle_input: &mut String,
        flip: bool,
        points_count: usize,
        has_edge: bool,
        has_face: bool,
        picks: &DatumPlanePicks<'_>,
        fraction_input: &mut String,
    ) -> Option<DatumPlaneHudAction> {
        let is_ready = match *mode {
            DatumPlaneMode::Offset => true,
            DatumPlaneMode::Angled => true,
            DatumPlaneMode::ThreePoints => points_count >= 3,
            _ => picks.ready,
        };
        let banner_w = 1070.0;

        Self::render_header_hud_container(
            ui,
            canvas_rect,
            banner_w,
            is_ready,
            "ducad-hud-datum-plane-banner",
            |ui| {
                let mut hud_action = None;

                // Jenis datum: [Bidang] [Sumbu] [Titik] (Paritas 1.2–1.4).
                if let Some(k) =
                    crate::datum_hud::kind_selector(ui, crate::datum_hud::DatumKind::Plane)
                {
                    hud_action = Some(DatumPlaneHudAction::SwitchKind(k));
                }

                ui.separator();

                // Mode Selector: [Offset] [Angled] [3-Point] + combo mode 1.4
                for m in &[
                    DatumPlaneMode::Offset,
                    DatumPlaneMode::Angled,
                    DatumPlaneMode::ThreePoints,
                ] {
                    let is_active = *mode == *m;
                    if Self::hud_toggle_btn(ui, m.label(), is_active).clicked() {
                        *mode = *m;
                        hud_action = Some(DatumPlaneHudAction::SetMode(*m));
                    }
                }
                let extra_text = if mode.is_pick_based() {
                    mode.label()
                } else {
                    t!("datum-mode-more")
                };
                egui::ComboBox::from_id_salt("ducad-datum-plane-extra-mode")
                    .selected_text(RichText::new(extra_text).size(10.5).color(TEXT_PRIMARY))
                    .width(110.0)
                    .show_ui(ui, |ui| crate::theme::glass_menu(ui, |ui| {
                        for m in DatumPlaneMode::EXTRA {
                            if ui
                                .selectable_label(*mode == m, RichText::new(m.label()).size(10.5))
                                .clicked()
                            {
                                *mode = m;
                                hud_action = Some(DatumPlaneHudAction::SetMode(m));
                            }
                        }
                    }));

                ui.separator();

                match *mode {
                    DatumPlaneMode::Offset => {
                        // Base plane selector
                        ui.label(
                            RichText::new(format!("{}:", t!("datum-select-base")))
                                .size(10.0)
                                .color(TEXT_SECONDARY),
                        );
                        let current_label = if has_face {
                            "Face".to_string()
                        } else {
                            plane_names
                                .iter()
                                .find(|(i, _)| *i == *base_plane_idx)
                                .map(|(_, n)| n.clone())
                                .unwrap_or_else(|| "Top".to_string())
                        };
                        egui::ComboBox::from_id_salt("ducad-datum-base-plane-combo")
                            .selected_text(
                                RichText::new(&current_label).size(10.5).color(TEXT_PRIMARY),
                            )
                            .width(85.0)
                            .show_ui(ui, |ui| crate::theme::glass_menu(ui, |ui| {
                                for (idx, name) in plane_names {
                                    if ui
                                        .selectable_value(
                                            base_plane_idx,
                                            *idx,
                                            RichText::new(name).size(10.5),
                                        )
                                        .clicked()
                                    {
                                        hud_action = Some(DatumPlaneHudAction::SetBasePlane(*idx));
                                    }
                                }
                            }));

                        ui.separator();

                        // Distance input + Presets
                        ui.label(
                            RichText::new(format!("{}:", t!("datum-distance")))
                                .size(10.0)
                                .color(TEXT_SECONDARY),
                        );
                        for &off in &[0.0, 10.0, 20.0, 50.0] {
                            let is_active = (offset_val - off).abs() < 0.05;
                            let label = format!("{:.0}", off);
                            if Self::hud_circle_btn(ui, &label, is_active).clicked() {
                                *offset_input = format!("{:.1}", off);
                                hud_action = Some(DatumPlaneHudAction::SetOffset(off));
                            }
                        }

                        let text_edit = egui::TextEdit::singleline(offset_input)
                            .desired_width(38.0)
                            .font(egui::FontId::monospace(10.5));
                        let resp = ui.add(text_edit);
                        if resp.changed() {
                            if let Ok(v) = offset_input.trim().parse::<f64>() {
                                hud_action = Some(DatumPlaneHudAction::SetOffset(v));
                            }
                        }
                        ui.label(RichText::new("mm").size(10.0).color(TEXT_SECONDARY));

                        // Flip button
                        if Self::hud_toggle_btn(ui, t!("datum-flip"), flip).clicked() {
                            hud_action = Some(DatumPlaneHudAction::ToggleFlip);
                        }
                    }
                    DatumPlaneMode::Angled => {
                        ui.label(
                            RichText::new(format!("{}:", t!("datum-select-edge")))
                                .size(10.0)
                                .color(TEXT_SECONDARY),
                        );
                        let edge_label = if has_edge { "Selected Edge" } else { "X-Axis" };
                        ui.label(RichText::new(edge_label).size(10.5).color(ACCENT_BLUE));

                        ui.separator();

                        // Angle input + Presets
                        ui.label(
                            RichText::new(format!("{}:", t!("datum-angle")))
                                .size(10.0)
                                .color(TEXT_SECONDARY),
                        );
                        for &ang in &[15.0, 30.0, 45.0, 90.0] {
                            let is_active = (angle_val - ang).abs() < 0.05;
                            let label = format!("{}°", ang as i32);
                            if Self::hud_circle_btn(ui, &label, is_active).clicked() {
                                *angle_input = format!("{:.1}", ang);
                                hud_action = Some(DatumPlaneHudAction::SetAngle(ang));
                            }
                        }

                        let text_edit = egui::TextEdit::singleline(angle_input)
                            .desired_width(40.0)
                            .font(egui::FontId::monospace(10.5));
                        let resp = ui.add(text_edit);
                        if resp.changed() {
                            if let Ok(v) = angle_input.trim().parse::<f64>() {
                                hud_action = Some(DatumPlaneHudAction::SetAngle(v));
                            }
                        }
                        ui.label(RichText::new("°").size(10.0).color(TEXT_SECONDARY));

                        // Flip button
                        if Self::hud_toggle_btn(ui, t!("datum-flip"), flip).clicked() {
                            hud_action = Some(DatumPlaneHudAction::ToggleFlip);
                        }
                    }
                    DatumPlaneMode::ThreePoints => {
                        let pts_text = format!("{}/3 points", points_count);
                        ui.label(
                            RichText::new(pts_text)
                                .size(10.5)
                                .color(if points_count >= 3 {
                                    ACCENT_BLUE
                                } else {
                                    ACCENT_ORANGE
                                }),
                        );

                        if points_count > 0 && Self::hud_toggle_btn(ui, "Clear", false).clicked() {
                            hud_action = Some(DatumPlaneHudAction::ClearPoints);
                        }
                    }
                    // Mode Paritas 1.4: status pilihan + parameter per mode.
                    m => {
                        if crate::datum_hud::pick_status(ui, picks.status, picks.ready, picks.has_picks) {
                            hud_action = Some(DatumPlaneHudAction::ClearPoints);
                        }
                        match m {
                            DatumPlaneMode::Midplane => {
                                if let Some(idx) = crate::datum_hud::add_plane_combo(
                                    ui,
                                    "ducad-datum-plane-add-plane",
                                    plane_names,
                                ) {
                                    hud_action = Some(DatumPlaneHudAction::AddPlane(idx));
                                }
                            }
                            DatumPlaneMode::Tangent => {
                                ui.label(
                                    RichText::new(format!("{}:", t!("datum-angle")))
                                        .size(10.0)
                                        .color(TEXT_SECONDARY),
                                );
                                for &ang in &[0.0, 90.0, 180.0, 270.0] {
                                    let is_active = (angle_val - ang).abs() < 0.05;
                                    if Self::hud_circle_btn(ui, format!("{}", ang as i32), is_active).clicked() {
                                        *angle_input = format!("{:.1}", ang);
                                        hud_action = Some(DatumPlaneHudAction::SetAngle(ang));
                                    }
                                }
                                let resp = ui.add(
                                    egui::TextEdit::singleline(angle_input)
                                        .desired_width(40.0)
                                        .font(egui::FontId::monospace(10.5)),
                                );
                                if resp.changed() {
                                    if let Ok(v) = angle_input.trim().parse::<f64>() {
                                        hud_action = Some(DatumPlaneHudAction::SetAngle(v));
                                    }
                                }
                                ui.label(RichText::new("°").size(10.0).color(TEXT_SECONDARY));
                            }
                            DatumPlaneMode::AlongPath => {
                                if let Some(f) = crate::datum_hud::fraction_field(ui, fraction_input) {
                                    hud_action = Some(DatumPlaneHudAction::SetFraction(f));
                                }
                            }
                            _ => {}
                        }
                    }
                }

                ui.separator();

                // Create Plane Commit Button
                if Self::hud_commit_btn(ui, t!("datum-create")).clicked() {
                    hud_action = Some(DatumPlaneHudAction::Commit);
                }

                // Cancel button
                if Self::hud_toggle_btn(ui, t!("datum-cancel"), false).clicked() {
                    hud_action = Some(DatumPlaneHudAction::Cancel);
                }

                hud_action
            },
        )
    }

    /// Render Top Bar HUD mengambang untuk mode Operasi Boolean 3D (Union, Subtract, Intersect)
    pub fn render_boolean_top_bar_hud(
        ui: &mut Ui,
        canvas_rect: Rect,
        selected_bodies_count: usize,
        selected_op: BooleanOpKind,
    ) -> Option<BooleanHudAction> {
        let has_enough_bodies = selected_bodies_count >= 2;
        let banner_w = 640.0;

        Self::render_header_hud_container(
            ui,
            canvas_rect,
            banner_w,
            has_enough_bodies,
            "ducad-hud-boolean-banner",
            |ui| {
                let mut hud_action = None;

                let step_text = if has_enough_bodies {
                    t!("hud-boolean-prompt-ready")
                } else {
                    t!("hud-boolean-prompt-select")
                };

                Self::hud_title(ui, &step_text, has_enough_bodies);

                if has_enough_bodies {
                    ui.separator();

                    // Pilihan Operasi Boolean: Union, Subtract, Intersect
                    ui.label(
                        RichText::new(format!("{}:", t!("param-operation")))
                            .size(10.0)
                            .color(TEXT_SECONDARY),
                    );
                    let ops = [
                        (BooleanOpKind::Union, t!("boolean-union")),
                        (BooleanOpKind::Subtract, t!("boolean-subtract")),
                        (BooleanOpKind::Intersect, t!("boolean-intersect")),
                    ];

                    for (op, label) in ops {
                        let is_active = selected_op == op;
                        if Self::hud_toggle_btn(ui, label, is_active).clicked() {
                            hud_action = Some(BooleanHudAction::SelectOp(op));
                        }
                    }

                    ui.separator();
                    // Tombol Eksekusi / Terapkan (Commit)
                    if Self::hud_commit_btn(ui, t!("hud-apply-enter")).clicked() {
                        hud_action = Some(BooleanHudAction::Commit);
                    }
                }
                if Self::hud_cancel_btn(ui, t!("busy-cancel")).clicked() {
                    hud_action = Some(BooleanHudAction::Cancel);
                }

                hud_action
            },
        )
    }

    /// Render Top Bar HUD mengambang untuk mode 3D Sweep (Sapu Profil 2D Menyusuri Jalur)
    pub fn render_sweep_top_bar_hud(
        ui: &mut Ui,
        canvas_rect: Rect,
        has_profile: bool,
        has_path: bool,
    ) -> Option<SweepHudAction> {
        let is_ready = has_profile && has_path;
        let banner_w = 660.0;

        Self::render_header_hud_container(
            ui,
            canvas_rect,
            banner_w,
            is_ready,
            "ducad-hud-sweep-banner",
            |ui| {
                let mut hud_action = None;

                let step_text = if is_ready {
                    t!("hud-sweep-prompt-ready")
                } else if has_profile {
                    t!("hud-sweep-prompt-path")
                } else {
                    t!("hud-sweep-prompt-profile")
                };

                Self::hud_title(ui, &step_text, is_ready);

                if has_profile {
                    ui.separator();
                    // Tombol Ganti Profil
                    if Self::hud_cancel_btn(ui, t!("hud-sweep-reset-profile")).clicked() {
                        hud_action = Some(SweepHudAction::ResetProfile);
                    }
                }

                if is_ready {
                    ui.separator();
                    // Tombol Eksekusi Sweep (Commit)
                    if Self::hud_commit_btn(ui, t!("hud-sweep-exec-btn")).clicked() {
                        hud_action = Some(SweepHudAction::Commit);
                    }
                }

                ui.separator();
                // Tombol Batal
                if Self::hud_cancel_btn(ui, t!("hud-sweep-cancel")).clicked() {
                    hud_action = Some(SweepHudAction::Cancel);
                }

                hud_action
            },
        )
    }

    /// Render Top Bar HUD mengambang untuk tool Regular Polygon (Segi-N Beraturan 2D).
    pub fn render_polygon_top_bar_hud(
        ui: &mut Ui,
        canvas_rect: Rect,
        pending_points_count: usize,
        sides: usize,
        mode: ducad_sketch::PolygonMode,
    ) -> Option<PolygonHudAction> {
        let banner_w = 600.0;

        Self::render_header_hud_container(
            ui,
            canvas_rect,
            banner_w,
            true,
            "ducad-hud-polygon-banner",
            |ui| {
                let mut hud_action = None;

                let step_text = match pending_points_count {
                    0 => t!("hud-polygon-title", sides = sides),
                    _ => t!("hud-polygon-prompt-radius", sides = sides),
                };

                Self::hud_title(ui, &step_text, true);
                ui.separator();

                // Sides selector: Quick preset chips [3, 4, 5, 6, 8]
                ui.label(
                    RichText::new(t!("hud-polygon-sides"))
                        .size(10.0)
                        .color(TEXT_SECONDARY),
                );
                for &n in &[3, 4, 5, 6, 8] {
                    let is_active = sides == n;
                    let label = format!("{}", n);
                    if Self::hud_circle_btn(ui, &label, is_active).clicked() {
                        hud_action = Some(PolygonHudAction::SetSides(n));
                    }
                }

                // Custom N DragValue
                let mut current_n = sides;
                if ui
                    .add(
                        egui::DragValue::new(&mut current_n)
                            .range(3..=64)
                            .speed(0.2),
                    )
                    .changed()
                {
                    hud_action = Some(PolygonHudAction::SetSides(current_n));
                }

                ui.separator();

                // Mode Selector: Inscribed vs Circumscribed
                let inscribed_label = t!("hud-polygon-inscribed");
                let circumscribed_label = t!("hud-polygon-circumscribed");
                let edge_label = t!("hud-polygon-edge");
                let modes = [
                    (
                        ducad_sketch::PolygonMode::Inscribed,
                        inscribed_label.as_str(),
                    ),
                    (
                        ducad_sketch::PolygonMode::Circumscribed,
                        circumscribed_label.as_str(),
                    ),
                    // Paritas 1.11: poligon dari satu sisi.
                    (ducad_sketch::PolygonMode::Edge, edge_label.as_str()),
                ];

                for (m, label) in modes {
                    let is_active = mode == m;
                    if Self::hud_toggle_btn(ui, label, is_active).clicked() {
                        hud_action = Some(PolygonHudAction::SetMode(m));
                    }
                }

                hud_action
            },
        )
    }

    /// Render Top Bar HUD mengambang untuk fitur Slot (Lubang Lonjong / Rel Baut).
    pub fn render_slot_top_bar_hud(
        ui: &mut Ui,
        canvas_rect: Rect,
        pending_points_count: usize,
        mode: ducad_sketch::SlotMode,
        width: f64,
    ) -> Option<SlotHudAction> {
        let banner_w = 900.0;

        Self::render_header_hud_container(
            ui,
            canvas_rect,
            banner_w,
            true,
            "ducad-hud-slot-banner",
            |ui| {
                let mut hud_action = None;

                let is_arc = matches!(
                    mode,
                    ducad_sketch::SlotMode::ArcCenter | ducad_sketch::SlotMode::ArcThreePoint
                );
                let step_text = match (pending_points_count, is_arc) {
                    (0, _) => t!("hud-slot-prompt-p1"),
                    (1, _) => t!("hud-slot-prompt-p2"),
                    (2, true) => t!("hud-slot-prompt-arc-end"),
                    _ => t!("hud-slot-prompt-width"),
                };

                Self::hud_title(ui, &step_text, true);
                ui.separator();

                // Mode Selector: Center-to-Center vs Overall
                let c2c_label = t!("hud-slot-center-to-center");
                let overall_label = t!("hud-slot-overall");
                // Paritas 1.10: slot titik pusat dan slot busur.
                let center_point_label = t!("hud-slot-center-point");
                let arc_center_label = t!("hud-slot-arc-center");
                let arc_3pt_label = t!("hud-slot-arc-three-point");
                let modes = [
                    (ducad_sketch::SlotMode::CenterToCenter, c2c_label.as_str()),
                    (ducad_sketch::SlotMode::Overall, overall_label.as_str()),
                    (ducad_sketch::SlotMode::CenterPoint, center_point_label.as_str()),
                    (ducad_sketch::SlotMode::ArcCenter, arc_center_label.as_str()),
                    (ducad_sketch::SlotMode::ArcThreePoint, arc_3pt_label.as_str()),
                ];

                for (m, label) in modes {
                    let is_active = mode == m;
                    if Self::hud_toggle_btn(ui, label, is_active).clicked() {
                        hud_action = Some(SlotHudAction::SetMode(m));
                    }
                }

                ui.separator();

                // Quick width presets
                ui.label(
                    RichText::new(t!("hud-slot-width"))
                        .size(10.0)
                        .color(TEXT_SECONDARY),
                );
                for &w in &[5.0, 10.0, 20.0, 30.0] {
                    let is_active = (width - w).abs() < 1e-3;
                    let label = format!("{}", w);
                    if Self::hud_circle_btn(ui, &label, is_active).clicked() {
                        hud_action = Some(SlotHudAction::SetWidth(w));
                    }
                }

                hud_action
            },
        )
    }

    /// HUD header untuk tool rantai titik (Spline, Garis berantai): prompt
    /// langkah + tombol **Selesai** dan **Batal**. Di iPad/Android tidak ada
    /// Enter/Esc, dan spline terbuka tidak bisa diselesaikan lewat ketukan
    /// saja — HUD ini satu-satunya jalur sentuhnya. `can_finish` = jumlah titik
    /// sudah cukup untuk membuat entitas.
    pub fn render_chain_top_bar_hud(
        ui: &mut Ui,
        canvas_rect: Rect,
        is_spline: bool,
        pending_points_count: usize,
        can_finish: bool,
    ) -> Option<ChainHudAction> {
        let banner_w = 560.0;
        let id_str = if is_spline {
            "ducad-hud-spline-banner"
        } else {
            "ducad-hud-line-banner"
        };

        Self::render_header_hud_container(ui, canvas_rect, banner_w, true, id_str, |ui| {
            let mut action = None;
            let step_text = match (is_spline, pending_points_count) {
                (true, 0 | 1) => t!("hud-spline-prompt-next"),
                (true, _) => t!("hud-spline-prompt-more", count = pending_points_count),
                (false, _) => t!("hud-line-prompt-next"),
            };
            Self::hud_title(ui, &step_text, true);

            if pending_points_count > 0 {
                ui.separator();
                if can_finish
                    && Self::hud_commit_btn(
                        ui,
                        format!("{} {}", ICON_CHECK.codepoint, t!("hud-chain-finish")),
                    )
                    .clicked()
                {
                    action = Some(ChainHudAction::Finish);
                }
                if Self::hud_cancel_btn(
                    ui,
                    format!("{} {}", ICON_CLOSE.codepoint, t!("hud-chain-cancel")),
                )
                .clicked()
                {
                    action = Some(ChainHudAction::Cancel);
                }
            }
            action
        })
    }

    /// Render Top Bar HUD mengambang untuk fitur Pattern / Array (2D Sketch & 3D Solids).
    #[allow(clippy::too_many_arguments)]
    pub fn render_pattern_top_bar_hud(
        ui: &mut Ui,
        canvas_rect: Rect,
        is_3d: bool,
        has_selection: bool,
        pattern_kind: &mut PatternKind,
        count_x: &mut usize,
        pitch_x: &mut f64,
        count_y: &mut usize,
        pitch_y: &mut f64,
        count_z: &mut usize,
        pitch_z: &mut f64,
        circ_count: &mut usize,
        circ_angle_deg: &mut f64,
        circ_radius: &mut f64,
        circ_axis: &mut PatternAxisPreset,
    ) -> Option<PatternHudAction> {
        let banner_w = if is_3d { 780.0 } else { 720.0 };

        Self::render_header_hud_container(
            ui,
            canvas_rect,
            banner_w,
            has_selection,
            "ducad-hud-pattern-banner",
            |ui| {
                let mut hud_action = None;

                Self::hud_title(ui, "⊞ Pattern", has_selection);

                if !has_selection {
                    ui.separator();
                    ui.label(
                        RichText::new(if is_3d {
                            t!("popup-pattern-no-selection-3d")
                        } else {
                            t!("popup-pattern-no-selection-2d")
                        })
                        .size(10.5)
                        .color(TEXT_MUTED),
                    );
                    return None;
                }

                ui.separator();

                // Mode Selector: [Linier] [Sirkular]
                for mode in &[PatternKind::Linear, PatternKind::Circular] {
                    let is_active = *pattern_kind == *mode;
                    if Self::hud_toggle_btn(ui, mode.label(), is_active).clicked() {
                        *pattern_kind = *mode;
                        hud_action = Some(PatternHudAction::SetKind(*mode));
                    }
                }

                ui.separator();

                match pattern_kind {
                    PatternKind::Linear => {
                        // X params
                        ui.label(
                            RichText::new("X:")
                                .size(10.5)
                                .strong()
                                .color(Color32::from_rgb(255, 100, 100)),
                        );
                        ui.add(egui::DragValue::new(count_x).range(1..=50).prefix("qty: "));
                        ui.add(egui::DragValue::new(pitch_x).speed(1.0).suffix("mm"));

                        ui.separator();
                        // Y params
                        ui.label(
                            RichText::new("Y:")
                                .size(10.5)
                                .strong()
                                .color(Color32::from_rgb(100, 220, 100)),
                        );
                        ui.add(egui::DragValue::new(count_y).range(1..=50).prefix("qty: "));
                        ui.add(egui::DragValue::new(pitch_y).speed(1.0).suffix("mm"));

                        if is_3d {
                            ui.separator();
                            // Z params
                            ui.label(
                                RichText::new("Z:")
                                    .size(10.5)
                                    .strong()
                                    .color(Color32::from_rgb(100, 150, 255)),
                            );
                            ui.add(egui::DragValue::new(count_z).range(1..=50).prefix("qty: "));
                            ui.add(egui::DragValue::new(pitch_z).speed(1.0).suffix("mm"));
                        }
                    }
                    PatternKind::Circular => {
                        // Count
                        ui.label(RichText::new("Qty:").size(10.0).color(TEXT_SECONDARY));
                        ui.add(egui::DragValue::new(circ_count).range(2..=120));

                        // Radius
                        ui.label(RichText::new("Radius:").size(10.0).color(TEXT_SECONDARY));
                        ui.add(
                            egui::DragValue::new(circ_radius)
                                .speed(1.0)
                                .range(0.1..=10000.0)
                                .suffix("mm"),
                        );

                        // Angle
                        ui.label(RichText::new("Sudut:").size(10.0).color(TEXT_SECONDARY));
                        ui.add(
                            egui::DragValue::new(circ_angle_deg)
                                .speed(1.0)
                                .range(-360.0..=360.0)
                                .suffix("°"),
                        );

                        // Quick Angle buttons
                        for angle in &[360.0, 180.0, 90.0] {
                            let is_active = (*circ_angle_deg - angle).abs() < 1e-3;
                            let label = format!("{:.0}°", angle);
                            if Self::hud_circle_btn(ui, &label, is_active).clicked() {
                                *circ_angle_deg = *angle;
                            }
                        }

                        if is_3d {
                            ui.separator();
                            // Dropdown Axis
                            egui::ComboBox::from_id_salt("ducad-pattern-axis-combo")
                                .selected_text(
                                    RichText::new(circ_axis.label())
                                        .size(10.0)
                                        .color(TEXT_PRIMARY),
                                )
                                .width(90.0)
                                .show_ui(ui, |ui| crate::theme::glass_menu(ui, |ui| {
                                    for ax in &[
                                        PatternAxisPreset::Z,
                                        PatternAxisPreset::Y,
                                        PatternAxisPreset::X,
                                    ] {
                                        if ui
                                            .selectable_value(
                                                circ_axis,
                                                *ax,
                                                RichText::new(ax.label()).size(10.0),
                                            )
                                            .clicked()
                                        {
                                            hud_action = Some(PatternHudAction::SetAxis(*ax));
                                        }
                                    }
                                }));
                        }
                    }
                }

                ui.separator();
                // Tombol Eksekusi Pattern
                if Self::hud_commit_btn(ui, format!("✔ {}", t!("popup-pattern-apply"))).clicked()
                {
                    hud_action = Some(PatternHudAction::Commit);
                }

                ui.separator();
                // Tombol Batal
                if Self::hud_cancel_btn(ui, "✖ Batal").clicked() {
                    hud_action = Some(PatternHudAction::Cancel);
                }

                hud_action
            },
        )
    }

    /// Render popup rename mengambang di area top-center kanvas.
    ///
    /// `label` — judul yang ditampilkan (mis. "Nama Grup 2D" atau "Nama Body 3D").
    /// `input_buf` — buffer teks yang dibaca+ditulis secara langsung (mutable ref).
    ///
    /// Mengembalikan `Some(RenamePopupEvent::Confirm(nama))` saat user klik Simpan/Enter,
    /// `Some(RenamePopupEvent::Cancel)` saat Batal/Esc, atau `None` saat popup masih aktif.
    pub fn show_rename_popup(
        ui: &mut Ui,
        label: &str,
        input_buf: &mut String,
    ) -> Option<RenamePopupEvent> {
        use crate::theme::glass_frame;

        let mut event = None;

        let frame_resp = glass_frame().show(ui, |ui| {
            let width = (crate::ChromeLayout::of(ui.ctx()).content.width() - 40.0).min(320.0);
            ui.set_width(width);
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{} {}",
                        ICON_DRIVE_FILE_RENAME_OUTLINE.codepoint, label
                    ))
                    .size(12.0)
                    .strong()
                    .color(ACCENT_BLUE),
                );
            });

            ui.separator();

            ui.horizontal(|ui| {
                let te = egui::TextEdit::singleline(input_buf)
                    .hint_text("Ketik nama…")
                    .desired_width(width - 100.0)
                    .font(egui::FontId::proportional(13.0));
                let te_resp = ui.add(te);

                // Auto-focus saat baru muncul
                if !te_resp.has_focus() {
                    te_resp.request_focus();
                }

                // Tekan Enter untuk konfirmasi
                if te_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    event = Some(RenamePopupEvent::Confirm(input_buf.trim().to_string()));
                }

                // Tombol Simpan
                let save_btn = egui::Button::new(
                    RichText::new(format!("{} Simpan", ICON_CHECK.codepoint))
                        .size(11.5)
                        .strong()
                        .color(Color32::WHITE),
                )
                .fill(ACCENT_BLUE);
                if ui
                    .add(save_btn)
                    .on_hover_text("Simpan nama (Enter)")
                    .clicked()
                {
                    event = Some(RenamePopupEvent::Confirm(input_buf.trim().to_string()));
                }
            });
        });

        // Tap/click di luar area popup untuk batal
        if event.is_none() {
            if let Some(pointer_pos) = ui.input(|i| i.pointer.interact_pos()) {
                if ui.input(|i| i.pointer.any_pressed())
                    && !frame_resp.response.rect.contains(pointer_pos)
                {
                    event = Some(RenamePopupEvent::Cancel);
                }
            }
        }

        // Tekan Esc untuk batal juga di level global
        if event.is_none() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            event = Some(RenamePopupEvent::Cancel);
        }

        event
    }

    /// Render Shapr3D-style interactive floating stepper pill `[ - ] Label: 4 [ + ]`
    pub fn render_stepper_pill(
        ui: &mut egui::Ui,
        center_pos: egui::Pos2,
        label: &str,
        count: usize,
        min: usize,
        max: usize,
    ) -> (egui::Response, Option<usize>) {
        let size = egui::vec2(110.0, 26.0);
        let rect = egui::Rect::from_center_size(center_pos, size);
        let mut new_count = None;

        let response = ui.allocate_rect(rect, egui::Sense::hover());

        // Background pill
        ui.painter().rect_filled(
            rect,
            13.0,
            Color32::from_rgba_premultiplied(16, 20, 28, 235),
        );
        ui.painter().rect_stroke(
            rect,
            13.0,
            egui::Stroke::new(1.0, Color32::from_rgba_premultiplied(0, 160, 255, 180)),
            egui::StrokeKind::Inside,
        );

        let mut child_ui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        child_ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 0.0);
            ui.add_space(4.0);

            // Minus button
            let minus_btn = egui::Button::new(RichText::new("−").size(12.0).strong().color(
                if count > min {
                    Color32::WHITE
                } else {
                    TEXT_MUTED
                },
            ))
            .fill(Color32::from_rgba_premultiplied(40, 48, 60, 200))
            .min_size(egui::vec2(18.0, 18.0));
            if ui.add(minus_btn).on_hover_text("Kurangi jumlah").clicked() && count > min {
                new_count = Some(count - 1);
            }

            // Value text
            let text = format!("{}: {}", label, count);
            ui.label(RichText::new(text).size(10.5).strong().color(ACCENT_BLUE));

            // Plus button
            let plus_btn = egui::Button::new(RichText::new("+").size(12.0).strong().color(
                if count < max {
                    Color32::WHITE
                } else {
                    TEXT_MUTED
                },
            ))
            .fill(Color32::from_rgba_premultiplied(40, 48, 60, 200))
            .min_size(egui::vec2(18.0, 18.0));
            if ui.add(plus_btn).on_hover_text("Tambah jumlah").clicked() && count < max {
                new_count = Some(count + 1);
            }
        });

        (response, new_count)
    }

    /// Render Shapr3D-style draggable circular pivot pin
    pub fn render_circular_pivot_pin(
        ui: &mut egui::Ui,
        center_pos: egui::Pos2,
        is_active: bool,
    ) -> egui::Response {
        let size = egui::vec2(22.0, 22.0);
        let rect = egui::Rect::from_center_size(center_pos, size);
        let response = ui.allocate_rect(rect, egui::Sense::drag().union(egui::Sense::click()));

        let is_hovered = response.hovered();
        let color = if is_active {
            ACCENT_ORANGE
        } else if is_hovered {
            ACCENT_BLUE
        } else {
            Color32::from_rgb(0, 180, 255)
        };

        let painter = ui.painter();
        painter.circle_filled(
            center_pos,
            8.0,
            Color32::from_rgba_premultiplied(10, 20, 35, 200),
        );
        painter.circle_stroke(center_pos, 8.0, egui::Stroke::new(1.8, color));
        painter.circle_filled(center_pos, 3.0, color);

        // Crosshair ticks
        painter.line_segment(
            [
                center_pos - egui::vec2(12.0, 0.0),
                center_pos + egui::vec2(12.0, 0.0),
            ],
            egui::Stroke::new(1.0, color),
        );
        painter.line_segment(
            [
                center_pos - egui::vec2(0.0, 12.0),
                center_pos + egui::vec2(0.0, 12.0),
            ],
            egui::Stroke::new(1.0, color),
        );

        if is_hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        if response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }

        response
    }

    /// Render Top Bar HUD mengambang standar DUCAD untuk mode Pembulatan Sudut (Fillet) & Tirus (Chamfer) 3D
    pub fn render_rounding_top_bar_hud(
        ui: &mut Ui,
        canvas_rect: Rect,
        is_vertex: bool,
        current_style: RoundingHudStyle,
        current_radius: f64,
        edit_input: &mut String,
        unit_suffix: &str,
    ) -> Option<RoundingHudAction> {
        let banner_w = 660.0;
        let is_ready = true;

        Self::render_header_hud_container(
            ui,
            canvas_rect,
            banner_w,
            is_ready,
            "ducad-hud-rounding-banner",
            |ui| {
                let mut hud_action = None;

                let title = if is_vertex {
                    "Sudut (Vertex) 3D"
                } else {
                    "Rusuk (Edge) 3D"
                };
                Self::hud_title(ui, title, true);

                ui.separator();

                // Mode Toggle (Fillet vs Chamfer)
                let is_fillet = current_style == RoundingHudStyle::Fillet;
                if Self::hud_toggle_btn(ui, "Fillet (Bulat)", is_fillet).clicked() {
                    hud_action = Some(RoundingHudAction::SetStyle(RoundingHudStyle::Fillet));
                }

                let is_chamfer = current_style == RoundingHudStyle::Chamfer;
                if Self::hud_toggle_btn(ui, "Chamfer (Tirus)", is_chamfer).clicked() {
                    hud_action = Some(RoundingHudAction::SetStyle(RoundingHudStyle::Chamfer));
                }

                ui.separator();

                // Quick Preset Buttons [0 Siku, 1, 2, 3, 5, 10]
                ui.label(RichText::new("Preset:").size(10.0).color(TEXT_SECONDARY));

                let is_zero = current_radius < 0.2;
                let zero_label = "0 Siku";
                if Self::hud_circle_btn(ui, zero_label, is_zero)
                    .on_hover_text("Kembali menyiku (radius 0)")
                    .clicked()
                {
                    *edit_input = "0".to_string();
                    hud_action = Some(RoundingHudAction::SetRadius(0.0));
                }

                for &r in &[1.0, 2.0, 3.0, 5.0, 10.0] {
                    let is_active = (current_radius - r).abs() < 0.08;
                    let label = format!("{:.0}", r);
                    if Self::hud_circle_btn(ui, &label, is_active)
                        .on_hover_text(format!("Preset {:.0} mm", r))
                        .clicked()
                    {
                        *edit_input = format!("{:.1}", r);
                        hud_action = Some(RoundingHudAction::SetRadius(r));
                    }
                }

                ui.separator();

                // Stepper [-] [ Input TextBox ] [+]
                let minus_btn =
                    egui::Button::new(RichText::new("−").size(12.0).strong().color(Color32::WHITE))
                        .fill(Color32::from_rgba_premultiplied(45, 55, 75, 220))
                        .min_size(Vec2::new(20.0, 20.0));
                if ui
                    .add(minus_btn)
                    .on_hover_text("Kurangi radius (-0.5)")
                    .clicked()
                {
                    hud_action = Some(RoundingHudAction::AdjustRadius(-0.5));
                }

                let mut current_val = current_radius;
                let drag_val = ui.add(
                    egui::DragValue::new(&mut current_val)
                        .range(0.0..=1000.0)
                        .speed(0.1)
                        .max_decimals(1),
                );
                if drag_val.changed() {
                    *edit_input = format!("{:.1}", current_val);
                    hud_action = Some(RoundingHudAction::SetRadius(current_val.max(0.0)));
                }
                ui.label(RichText::new(unit_suffix).size(10.0).color(TEXT_SECONDARY));

                let plus_btn =
                    egui::Button::new(RichText::new("+").size(12.0).strong().color(Color32::WHITE))
                        .fill(Color32::from_rgba_premultiplied(45, 55, 75, 220))
                        .min_size(Vec2::new(20.0, 20.0));
                if ui
                    .add(plus_btn)
                    .on_hover_text("Tambah radius (+0.5)")
                    .clicked()
                {
                    hud_action = Some(RoundingHudAction::AdjustRadius(0.5));
                }

                ui.separator();

                // Apply button with standard i18n
                if Self::hud_commit_btn(ui, t!("hud-apply-enter")).clicked() {
                    hud_action = Some(RoundingHudAction::Commit);
                }

                hud_action
            },
        )
    }
}

#[cfg(test)]
mod header_band_tests {
    use super::*;

    fn run(ctx: &egui::Context, f: impl FnOnce(&egui::Context)) {
        let mut f = Some(f);
        let mut output = ctx.run_ui(Default::default(), |ctx| {
            if let Some(f) = f.take() {
                f(ctx);
            }
        });
        output.textures_delta.clear();
    }

    #[test]
    fn header_hud_centers_on_published_band_and_reports_width() {
        let ctx = egui::Context::default();
        let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(1180.0, 820.0));
        // Pita diturunkan 24 px (safe area iPad) dan menyempit karena sidebar.
        let band = Rect::from_min_max(Pos2::new(12.0, 34.0), Pos2::new(900.0, 76.0));
        run(&ctx, |ctx| {
            assert_eq!(CanvasHud::active_header_hud_width(ctx), None);
            CanvasHud::set_header_band(ctx, band);
            assert_eq!(CanvasHud::header_band(ctx), Some(band));
            let rect = CanvasHud::render_header_hud_container_ctx(
                ctx,
                canvas,
                780.0,
                "test-hud",
                |ui| ui.max_rect(),
            );
            assert!(
                (rect.center().y - band.center().y).abs() < 0.5,
                "HUD harus di tengah vertikal pita, bukan y=30: {rect:?}"
            );
            assert!(
                (rect.center().x - band.center().x).abs() < 0.5,
                "HUD harus di tengah horizontal pita (menghormati sidebar)"
            );
            assert_eq!(CanvasHud::active_header_hud_width(ctx), Some(780.0));
        });
        // Frame berikutnya tanpa HUD: tidak ada nilai basi.
        run(&ctx, |ctx| {
            assert_eq!(CanvasHud::active_header_hud_width(ctx), None);
            assert_eq!(CanvasHud::header_band(ctx), None);
        });
    }

    #[test]
    fn header_hud_width_is_clamped_to_band() {
        let ctx = egui::Context::default();
        let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
        let band = Rect::from_min_max(Pos2::new(12.0, 10.0), Pos2::new(500.0, 52.0));
        run(&ctx, |ctx| {
            CanvasHud::set_header_band(ctx, band);
            let rect = CanvasHud::render_header_hud_container_ctx(
                ctx,
                canvas,
                860.0,
                "test-hud-wide",
                |ui| ui.max_rect(),
            );
            assert!(rect.left() >= band.left(), "HUD keluar kiri pita: {rect:?}");
            assert!(rect.right() <= band.right(), "HUD keluar kanan pita: {rect:?}");
        });
    }

    #[test]
    fn top_bar_hides_only_when_hud_needs_the_room() {
        // Tanpa HUD: top bar selalu tampil.
        assert!(!CanvasHud::should_hide_top_bar(None, true, None));
        assert!(!CanvasHud::should_hide_top_bar(None, false, Some(100.0)));
        // Tablet / sentuh: HUD aktif → sembunyikan.
        assert!(CanvasHud::should_hide_top_bar(Some(420.0), true, Some(2000.0)));
        // Desktop lebar: HUD muat di celah tengah → top bar tetap.
        assert!(!CanvasHud::should_hide_top_bar(Some(780.0), false, Some(900.0)));
        // Desktop sempit: celah kurang → sembunyikan.
        assert!(CanvasHud::should_hide_top_bar(Some(780.0), false, Some(700.0)));
        // Belum pernah terukur → aman: sembunyikan.
        assert!(CanvasHud::should_hide_top_bar(Some(300.0), false, None));
    }
}
