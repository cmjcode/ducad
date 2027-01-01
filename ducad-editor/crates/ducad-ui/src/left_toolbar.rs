//! Bilah Alat Vertikal Kiri (Left Floating Toolbar) bergaya Shapr3D.
//!
//! Menampilkan kolom vertikal ramping mengambang di sisi kiri kanvas, DIPUSATKAN
//! SECARA VERTIKAL antara atas & bawah viewport.
//! Isinya lengkap untuk kedua mode (Sketch Mode 2D dan Solid Mode 3D) serta
//! menu utilitas seperti History (riwayat & undo/redo) dan Pengukuran.

use crate::theme::{
    toolbar_frame, ACCENT_BLUE, BG_HOVER_DARK, BORDER_SUBTLE, TEXT_MUTED, TEXT_PRIMARY,
    TEXT_SECONDARY,
};
use ducad_i18n::t;
use egui::{Color32, CornerRadius, Frame, Margin, RichText, Stroke, StrokeKind, Ui, Vec2};
use egui_icons::icons::{
    ICON_ADS_CLICK, ICON_ARCHITECTURE, ICON_CALL_SPLIT, ICON_ARROWS_OUTWARD, ICON_CALL_MERGE, ICON_CIRCLE,
    ICON_COLORIZE, ICON_CROP_16_9, ICON_EDIT, ICON_ELLIPSE_OUTLINE, ICON_FIBER_MANUAL_RECORD,
    ICON_FOUNTAIN_PEN_TIP,
    ICON_GESTURE, ICON_GRADIENT, ICON_HEATING_COIL, ICON_HEXAGON, ICON_HORIZONTAL_RULE,
    ICON_LAYERS, ICON_LAYERS_OFF, ICON_ROUTE, ICON_STADIUM, ICON_TIMELINE, ICON_TITLE,
    ICON_VIEW_IN_AR,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToolbarTool {
    Select,
    // 2D Tools
    Line,
    Arc,
    Rectangle,
    Circle,
    Ellipse,
    Polygon,
    Slot,
    Spline,
    /// Titik sketch mandiri (Paritas 1.1).
    Point,
    /// Coretan bebas (Pencil/mouse) → bentuk rapi ber-constraint.
    Freehand,
    Text,
    Fillet2D,
    Chamfer2D,
    Offset,
    Mirror,
    Trim,
    Extend,
    /// Pecah entitas di titik klik (Paritas 1.13).
    Break,
    PointCoincident,
    PointFixed,
    PointSymmetric,
    Pattern,
    // Mode Vektor (M2.1)
    PenBezier,
    NodeEdit,
    ShapeBuilder,
    Eyedropper,
    Gradient,
    // 3D Tools
    Extrude,
    Revolve,
    Loft,
    Sweep,
    Helix,
    Shell,
    Rib,
    DraftAngle,
    SplitBody,
    Boolean,
    DatumPlane,
    SectionView,
    ZebraInspection,
    DraftAnalysis,
    // Shared Tools
    Measure,
    MeasureAngle,
    History,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarEvent {
    SelectTool(ToolbarTool),
    /// Buka panel Primitif (Box/Silinder/Bola/Kerucut).
    OpenPrimitive,
    /// Paritas 6.8: buka workspace Surface (alat permukaan).
    OpenSurface,
}

pub struct LeftToolbar {
    pub is_sketching: bool,
    pub is_vector_mode: bool,
    pub point_menu_open: bool,
    pub icon_size: f32,
    /// Panjang maksimum isi rail sebelum bisa digulir (poin).
    pub max_length: f32,
}

impl Default for LeftToolbar {
    fn default() -> Self {
        Self {
            is_sketching: true,
            is_vector_mode: false,
            point_menu_open: false,
            icon_size: crate::theme::ICON_SIZE_DEFAULT,
            max_length: 4096.0,
        }
    }
}

impl LeftToolbar {
    pub fn new() -> Self {
        Self::default()
    }

    /// Render bilah alat vertikal kiri bergaya Shapr3D.
    #[allow(clippy::type_complexity)]
    pub fn show(&mut self, ui: &mut Ui, current_tool: ToolbarTool) -> Option<ToolbarEvent> {
        let mut event = None;
        let icon_sz = self.icon_size.clamp(12.0, 18.0);
        let horizontal =
            crate::layout::ChromeLayout::of(ui.ctx()).class == crate::layout::LayoutClass::Compact;
        let btn_width = rail_button_side(icon_sz, crate::layout::touch_target(ui.ctx()));

        toolbar_frame()
            .show(ui, |ui| {
                ui.spacing_mut().interact_size.y = btn_width;
                if horizontal {
                    ui.set_height(btn_width);
                    ui.spacing_mut().item_spacing = Vec2::new(2.5, 0.0);
                } else {
                    ui.set_width(btn_width);
                    ui.spacing_mut().item_spacing = Vec2::new(0.0, 2.5);
                }

                let max_len = self.max_length;
                rail_scroll(ui, horizontal, max_len, |ui| {
                // 1. Tool List: Selalu ada "Pilih"
                let select_active = current_tool == ToolbarTool::Select;
                let sel_title = t!("tool-select");
                let sel_desc = t!("tool-select-desc");
                let sel_btn = square_btn(
                    ui,
                    ICON_ADS_CLICK.codepoint,
                    icon_sz,
                    select_active,
                    &sel_title,
                    Some("Esc"),
                    Some(&sel_desc),
                    None,
                    None,
                );
                publish_tool(ui, ToolbarTool::Select, &sel_btn, current_tool);
                if sel_btn.clicked() {
                    event = Some(ToolbarEvent::SelectTool(ToolbarTool::Select));
                }

                ui.add_space(1.0);
                ui.separator();
                ui.add_space(1.0);

            // 2. Mode-Specific Tools
            if self.is_vector_mode {
                // ==================== MODE 2D VEKTOR (M2.1) ====================
                // Urutan tetap: Select (di atas), NodeEdit, PenBezier, Line, Rectangle,
                // Ellipse, Polygon, Text, ShapeBuilder, Eyedropper, Gradient.
                let node_title = t!("tool-node-edit");
                let node_desc = t!("tool-node-edit-desc");
                let pen_title = t!("tool-pen-bezier");
                let pen_desc = t!("tool-pen-bezier-desc");
                let line_title = t!("tool-line");
                let line_desc = t!("tool-line-desc");
                let rect_title = t!("tool-rectangle");
                let rect_desc = t!("tool-rectangle-desc");
                let ellipse_title = t!("tool-ellipse");
                let ellipse_desc = t!("tool-ellipse-desc");
                let polygon_title = t!("tool-polygon");
                let polygon_desc = t!("tool-polygon-desc");
                let text_title = t!("tool-text");
                let text_desc = t!("tool-text-desc");
                let shape_title = t!("tool-shape-builder");
                let shape_desc = t!("tool-shape-builder-desc");
                let eyedropper_title = t!("tool-eyedropper");
                let eyedropper_desc = t!("tool-eyedropper-desc");
                let gradient_title = t!("tool-gradient");
                let gradient_desc = t!("tool-gradient-desc");

                let vector_tools: &[(ToolbarTool, &str, &str, Option<&str>, Option<&str>)] = &[
                    (
                        ToolbarTool::NodeEdit,
                        ICON_EDIT.codepoint,
                        &node_title,
                        Some("N"),
                        Some(&node_desc),
                    ),
                    (
                        ToolbarTool::PenBezier,
                        ICON_FOUNTAIN_PEN_TIP.codepoint,
                        &pen_title,
                        Some("P"),
                        Some(&pen_desc),
                    ),
                    (
                        ToolbarTool::Line,
                        ICON_HORIZONTAL_RULE.codepoint,
                        &line_title,
                        Some("L"),
                        Some(&line_desc),
                    ),
                    (
                        ToolbarTool::Rectangle,
                        ICON_CROP_16_9.codepoint,
                        &rect_title,
                        Some("R"),
                        Some(&rect_desc),
                    ),
                    (
                        ToolbarTool::Ellipse,
                        ICON_ELLIPSE_OUTLINE.codepoint,
                        &ellipse_title,
                        Some("E"),
                        Some(&ellipse_desc),
                    ),
                    (
                        ToolbarTool::Polygon,
                        ICON_HEXAGON.codepoint,
                        &polygon_title,
                        Some("Y"),
                        Some(&polygon_desc),
                    ),
                    (
                        ToolbarTool::Text,
                        ICON_TITLE.codepoint,
                        &text_title,
                        Some("T"),
                        Some(&text_desc),
                    ),
                    (
                        ToolbarTool::ShapeBuilder,
                        ICON_CALL_MERGE.codepoint,
                        &shape_title,
                        Some("Shift+M"),
                        Some(&shape_desc),
                    ),
                    (
                        ToolbarTool::Eyedropper,
                        ICON_COLORIZE.codepoint,
                        &eyedropper_title,
                        Some("I"),
                        Some(&eyedropper_desc),
                    ),
                    (
                        ToolbarTool::Gradient,
                        ICON_GRADIENT.codepoint,
                        &gradient_title,
                        Some("G"),
                        Some(&gradient_desc),
                    ),
                ];

                for (tool, icon, title, shortcut, subtitle) in vector_tools {
                    let is_active = current_tool == *tool;
                    let btn = square_btn(
                        ui, icon, icon_sz, is_active, title, *shortcut, *subtitle, None, None,
                    );
                    publish_tool(ui, *tool, &btn, current_tool);
                    if btn.clicked() {
                        event = Some(ToolbarEvent::SelectTool(*tool));
                    }
                }
            } else if self.is_sketching {
                // ==================== MODE 2D SKETCH (CREATE OBJECTS) ====================
                let line_title = t!("tool-line");
                let line_desc = t!("tool-line-desc");
                let arc_title = t!("tool-arc");
                let arc_desc = t!("tool-arc-desc");
                let rect_title = t!("tool-rectangle");
                let rect_desc = t!("tool-rectangle-desc");
                let circle_title = t!("tool-circle");
                let circle_desc = t!("tool-circle-desc");
                let ellipse_title = t!("tool-ellipse");
                let ellipse_desc = t!("tool-ellipse-desc");
                let polygon_title = t!("tool-polygon");
                let polygon_desc = t!("tool-polygon-desc");
                let slot_title = t!("tool-slot");
                let slot_desc = t!("tool-slot-desc");
                let spline_title = t!("tool-spline");
                let spline_desc = t!("tool-spline-desc");
                let point_title = t!("tool-point");
                let point_desc = t!("tool-point-desc");
                let freehand_title = t!("tool-freehand");
                let freehand_desc = t!("tool-freehand-desc");
                let text_title = t!("tool-text");
                let text_desc = t!("tool-text-desc");
                let extend_title = t!("tool-extend");
                let extend_desc = t!("tool-extend-desc");
                let break_title = t!("tool-break");
                let break_desc = t!("tool-break-desc");
                let datum_title = t!("tool-datum-plane");
                let datum_desc = t!("tool-datum-plane-desc");
                let loft_title = t!("tool-loft");
                let loft_desc = t!("tool-loft-desc");

                let sketch_tools: &[(ToolbarTool, &str, &str, Option<&str>, Option<&str>)] = &[
                    (
                        ToolbarTool::Line,
                        ICON_HORIZONTAL_RULE.codepoint,
                        &line_title,
                        Some("L"),
                        Some(&line_desc),
                    ),
                    (
                        ToolbarTool::Arc,
                        ICON_ARCHITECTURE.codepoint,
                        &arc_title,
                        Some("A"),
                        Some(&arc_desc),
                    ),
                    (
                        ToolbarTool::Rectangle,
                        ICON_CROP_16_9.codepoint,
                        &rect_title,
                        Some("R"),
                        Some(&rect_desc),
                    ),
                    (
                        ToolbarTool::Circle,
                        ICON_CIRCLE.codepoint,
                        &circle_title,
                        Some("C"),
                        Some(&circle_desc),
                    ),
                    (
                        ToolbarTool::Ellipse,
                        ICON_ELLIPSE_OUTLINE.codepoint,
                        &ellipse_title,
                        Some("E"),
                        Some(&ellipse_desc),
                    ),
                    (
                        ToolbarTool::Polygon,
                        ICON_HEXAGON.codepoint,
                        &polygon_title,
                        Some("Y"),
                        Some(&polygon_desc),
                    ),
                    (
                        ToolbarTool::Slot,
                        ICON_STADIUM.codepoint,
                        &slot_title,
                        None,
                        Some(&slot_desc),
                    ),
                    (
                        ToolbarTool::Spline,
                        ICON_TIMELINE.codepoint,
                        &spline_title,
                        Some("S"),
                        Some(&spline_desc),
                    ),
                    (
                        ToolbarTool::Point,
                        ICON_FIBER_MANUAL_RECORD.codepoint,
                        &point_title,
                        None,
                        Some(&point_desc),
                    ),
                    (
                        ToolbarTool::Freehand,
                        ICON_GESTURE.codepoint,
                        &freehand_title,
                        Some("F"),
                        Some(&freehand_desc),
                    ),
                    (
                        ToolbarTool::Text,
                        ICON_TITLE.codepoint,
                        &text_title,
                        Some("T"),
                        Some(&text_desc),
                    ),
                    (
                        ToolbarTool::Extend,
                        ICON_ARROWS_OUTWARD.codepoint,
                        &extend_title,
                        Some("Shift+E"),
                        Some(&extend_desc),
                    ),
                    (
                        ToolbarTool::Break,
                        ICON_CALL_SPLIT.codepoint,
                        &break_title,
                        None,
                        Some(&break_desc),
                    ),
                    (
                        ToolbarTool::DatumPlane,
                        ICON_LAYERS_OFF.codepoint,
                        &datum_title,
                        Some("P"),
                        Some(&datum_desc),
                    ),
                    (
                        ToolbarTool::Loft,
                        ICON_LAYERS.codepoint,
                        &loft_title,
                        None,
                        Some(&loft_desc),
                    ),
                ];

                for (tool, icon, title, shortcut, subtitle) in sketch_tools {
                    let is_active = current_tool == *tool;
                    let btn =
                        square_btn(ui, icon, icon_sz, is_active, title, *shortcut, *subtitle, None, None);
                    publish_tool(ui, *tool, &btn, current_tool);
                    if btn.clicked() {
                        event = Some(ToolbarEvent::SelectTool(*tool));
                    }
                }
            } else {
                // ==================== MODE 3D SOLID ====================
                let datum_title = t!("tool-datum-plane");
                let datum_desc = t!("tool-datum-plane-desc");
                let sweep_title = t!("tool-sweep");
                let sweep_desc = t!("tool-sweep-desc");
                let helix_title = t!("tool-helix");
                let helix_desc = t!("tool-helix-desc");
                let draft_title = t!("tool-draft-angle");
                let draft_desc = t!("tool-draft-angle-desc");

                let section_title = t!("tool-section");
                let section_desc = t!("tool-section-desc");
                let tools_3d: &[(ToolbarTool, &str, &str, Option<&str>, Option<&str>)] = &[
                    (
                        ToolbarTool::DatumPlane,
                        ICON_LAYERS_OFF.codepoint,
                        &datum_title,
                        Some("P"),
                        Some(&datum_desc),
                    ),
                    (
                        ToolbarTool::DraftAngle,
                        ICON_ARCHITECTURE.codepoint,
                        &draft_title,
                        Some("D"),
                        Some(&draft_desc),
                    ),
                    (
                        ToolbarTool::Sweep,
                        ICON_ROUTE.codepoint,
                        &sweep_title,
                        None,
                        Some(&sweep_desc),
                    ),
                    (
                        ToolbarTool::Helix,
                        ICON_HEATING_COIL.codepoint,
                        &helix_title,
                        Some("G"),
                        Some(&helix_desc),
                    ),
                    (
                        ToolbarTool::SectionView,
                        ICON_LAYERS.codepoint,
                        &section_title,
                        None,
                        Some(&section_desc),
                    ),
                ];

                let prim_title = t!("prim-title");
                let prim_desc = t!("prim-desc");
                if square_btn(ui, ICON_VIEW_IN_AR.codepoint, icon_sz, false, &prim_title, None, Some(&prim_desc), None, None)
                    .clicked()
                {
                    event = Some(ToolbarEvent::OpenPrimitive);
                }
                let surf_title = t!("surface-title");
                let surf_desc = t!("surface-desc");
                if square_btn(ui, egui_icons::icons::ICON_WAVES.codepoint, icon_sz, false, &surf_title, None, Some(&surf_desc), None, None)
                    .clicked()
                {
                    event = Some(ToolbarEvent::OpenSurface);
                }
                for (tool, icon, title, shortcut, subtitle) in tools_3d {
                    let is_active = current_tool == *tool;
                    let btn =
                        square_btn(ui, icon, icon_sz, is_active, title, *shortcut, *subtitle, None, None);
                    publish_tool(ui, *tool, &btn, current_tool);
                    if btn.clicked() {
                        event = Some(ToolbarEvent::SelectTool(*tool));
                    }
                }
            }
                });
            });

        event
    }
}

/// Isi rail alat: kolom (atau baris bila `horizontal`) yang bisa digulir bila
/// lebih panjang dari `max_length`, supaya tidak ada tombol di luar layar.
pub fn rail_scroll<R>(
    ui: &mut Ui,
    horizontal: bool,
    max_length: f32,
    body: impl FnOnce(&mut Ui) -> R,
) -> R {
    use egui::scroll_area::ScrollBarVisibility::AlwaysHidden;
    // Ruang yang dilaporkan `Area` mengikuti ukuran frame sebelumnya, jadi
    // batasnya harus dipaksa dengan `min_scrolled_*`.
    if horizontal {
        egui::ScrollArea::horizontal()
            .id_salt("rail")
            .max_width(max_length)
            .min_scrolled_width(max_length)
            .scroll_bar_visibility(AlwaysHidden)
            .show(ui, |ui| ui.horizontal(body).inner)
            .inner
    } else {
        egui::ScrollArea::vertical()
            .id_salt("rail")
            .max_height(max_length)
            .min_scrolled_height(max_length)
            .scroll_bar_visibility(AlwaysHidden)
            .show(ui, |ui| ui.vertical(body).inner)
            .inner
    }
}

/// Di ponsel: satu baris selebar paling banyak `max_width` yang bisa digulir.
pub fn phone_row<R>(ui: &mut Ui, max_width: f32, body: impl FnOnce(&mut Ui) -> R) -> R {
    if crate::ChromeLayout::of(ui.ctx()).is_phone_sized() {
        rail_scroll(ui, true, max_width, body)
    } else {
        body(ui)
    }
}

/// Umumkan letak tombol tool supaya tutorial selamat datang bisa menyorotnya,
/// dan gulir rail sampai tool yang baru aktif tampak.
fn publish_tool(ui: &Ui, tool: ToolbarTool, btn: &egui::Response, current: ToolbarTool) {
    let last = egui::Id::unique("ducad-toolbar-last-active");
    if tool == current && ui.data(|d| d.get_temp(last)) != Some(tool) {
        ui.data_mut(|d| d.insert_temp(last, tool));
        btn.scroll_to_me(Some(egui::Align::Center));
    }
    crate::onboarding::Onboarding::publish_target(
        ui.ctx(),
        crate::onboarding::OnboardingTarget::Tool(tool),
        btn.rect,
    );
}

/// Sisi tombol persegi rail (toolbar kiri maupun rail kanan) untuk ukuran ikon tertentu.
pub fn rail_button_side(icon_size: f32, touch: f32) -> f32 {
    let side = (icon_size.clamp(12.0, 18.0) + 14.0).max(30.0);
    // Target desktop 28 px lebih kecil dari tombol terkecil, jadi hanya target
    // sentuh yang memperbesarnya.
    side.max(touch)
}

/// Tombol persegi bergaya toolbar kiri untuk rail vertikal lain (mis. rail kanan),
/// supaya kedua rail terlihat satu keluarga: latar, cincin aktif, dan kartu tooltip sama.
pub fn rail_square_btn(
    ui: &mut Ui,
    icon: &str,
    icon_size: f32,
    is_active: bool,
    title: &str,
    shortcut: Option<&str>,
    subtitle: Option<&str>,
) -> egui::Response {
    square_btn(ui, icon, icon_size.clamp(12.0, 18.0), is_active, title, shortcut, subtitle, None, None)
}

/// Tombol rail yang bisa dinonaktifkan (mis. Undo saat riwayat kosong): ikon
/// diredupkan dan klik diabaikan, tetapi tooltip tetap tampil agar pengguna
/// tahu shortcut-nya. Tidak pernah "aktif" (bukan toggle).
pub fn rail_square_btn_enabled(
    ui: &mut Ui,
    icon: &str,
    icon_size: f32,
    enabled: bool,
    title: &str,
    shortcut: Option<&str>,
    subtitle: Option<&str>,
) -> egui::Response {
    let fg = if enabled { None } else { Some(TEXT_MUTED) };
    let resp = ui
        .add_enabled_ui(enabled, |ui| {
            square_btn(ui, icon, icon_size.clamp(12.0, 18.0), false, title, shortcut, subtitle, None, fg)
        })
        .inner;
    // `on_hover_ui` di dalam `square_btn` tidak tampil saat widget nonaktif,
    // jadi beri tooltip khusus-nonaktif agar judulnya tetap terbaca.
    resp.on_disabled_hover_text(title)
}

/// Helper fungsi untuk menggambar tombol bujur sangkar (square button) dengan tooltip hover yang elegan.
#[allow(clippy::too_many_arguments)]
fn square_btn(
    ui: &mut Ui,
    icon: &str,
    icon_size: f32,
    is_active: bool,
    title: &str,
    shortcut: Option<&str>,
    subtitle: Option<&str>,
    custom_bg: Option<Color32>,
    custom_fg: Option<Color32>,
) -> egui::Response {
    let btn_side = rail_button_side(icon_size, crate::layout::touch_target(ui.ctx()));
    let size = Vec2::splat(btn_side);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());

    if ui.is_rect_visible(rect) {
        let (bg_fill, stroke, icon_color) = if is_active {
            (
                custom_bg.unwrap_or(ACCENT_BLUE),
                Stroke::new(1.0, Color32::from_rgb(100, 180, 255)),
                custom_fg.unwrap_or(Color32::WHITE),
            )
        } else if response.hovered() {
            (
                custom_bg.unwrap_or(BG_HOVER_DARK),
                Stroke::new(1.0, Color32::from_rgba_premultiplied(10, 132, 255, 180)),
                custom_fg.unwrap_or(Color32::WHITE),
            )
        } else {
            (
                custom_bg.unwrap_or(Color32::from_rgba_premultiplied(30, 33, 40, 140)),
                Stroke::new(0.5, BORDER_SUBTLE),
                custom_fg.unwrap_or(TEXT_PRIMARY),
            )
        };

        ui.painter().rect(
            rect,
            CornerRadius::same(6),
            bg_fill,
            stroke,
            StrokeKind::Inside,
        );

        let font_id = egui::FontId::proportional(icon_size);
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            icon,
            font_id,
            icon_color,
        );
    }

    // Kartu Tooltip Melayang saat Di-Hover
    response.on_hover_ui(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 2.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(title)
                    .strong()
                    .size(12.0)
                    .color(Color32::WHITE),
            );
            if let Some(sc) = shortcut {
                if !sc.is_empty() && crate::ChromeLayout::of(ui.ctx()).key_hints {
                    Frame::NONE
                        .fill(Color32::from_rgba_premultiplied(50, 54, 65, 230))
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(Margin::symmetric(4, 1))
                        .stroke(Stroke::new(0.5, BORDER_SUBTLE))
                        .show(ui, |ui| {
                            ui.label(RichText::new(sc).size(9.5).strong().color(TEXT_PRIMARY));
                        });
                }
            }
        });
        if let Some(sub) = subtitle {
            if !sub.is_empty() {
                ui.label(RichText::new(sub).size(10.0).color(TEXT_SECONDARY));
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_left_toolbar_vector_mode_flag() {
        let mut toolbar = LeftToolbar::default();
        assert!(!toolbar.is_vector_mode);
        toolbar.is_vector_mode = true;
        assert!(toolbar.is_vector_mode);
    }

    #[test]
    fn test_vector_toolbar_tools_variants() {
        let tools = [
            ToolbarTool::Select,
            ToolbarTool::NodeEdit,
            ToolbarTool::PenBezier,
            ToolbarTool::Line,
            ToolbarTool::Rectangle,
            ToolbarTool::Ellipse,
            ToolbarTool::Polygon,
            ToolbarTool::Text,
            ToolbarTool::ShapeBuilder,
            ToolbarTool::Eyedropper,
            ToolbarTool::Gradient,
        ];
        assert_eq!(tools.len(), 11);
    }
}
