//! Modular Tool Popups for DUCAD — Pojok Kanan Bawah.
//!
//! Setiap tool memiliki dialog / window kecil tersendiri yang mengambang
//! di pojok kanan bawah kanvas secara kontekstual hanya saat tool tersebut aktif.

pub mod body_tools_popup;
pub mod draft_popup;
pub mod helix_popup;
pub mod history_popup;
pub mod hole_popup;
pub mod text_popup;

use ducad_i18n::t;
use egui::{Align2, Color32, Context, Id, Pos2, Rect, RichText, Ui, Vec2};
use egui_icons::icons::ICON_CLOSE;

use crate::theme::{glass_frame, TEXT_SECONDARY};

pub use draft_popup::{DraftAnalysisPopup, DraftPopupState};
pub use helix_popup::{HelixPopup, HelixPopupState, HelixPreset, HelixSectionType};
pub use history_popup::{HistoryPopup, HistoryPopupState};
pub use hole_popup::{HoleOperationMode, HolePopup, HolePopupState};
pub use text_popup::{TextPopup, TextPopupState};

/// Event umum yang dihasilkan oleh berbagai Tool Popup aktif.
#[derive(Debug, Clone, PartialEq)]
pub enum ToolPopupEvent {
    Close,
    // Helix / Coil (Fase 10.2)
    ApplyHelix {
        params: ducad_kernel::HelixParams,
        profile: Option<ducad_kernel::HelixProfileKind>,
    },
    // Text (Fase 9.5)
    ApplyText {
        text: String,
        font_height_mm: f64,
        letter_spacing: f64,
        align: ducad_sketch::TextAlign,
        font_preset: ducad_sketch::FontPreset,
        is_construction: bool,
    },
    PickCustomFont,
    // Draft Heatmap Inspector (Fase 3.2 — Analisis Sudut Lepas)
    UpdateDraftInspection {
        pull_dir: [f32; 3],
        target_angle_deg: f32,
        blend: f32,
    },
    CloseDraftInspection,
    // Hole Wizard (Fase 9.2)
    ApplyHole(ducad_core::hole::HoleSpec),
    // History
    UndoModel,
    RedoModel,
}

/// Helper pembungkus kartu popup mengambang di pojok kanan bawah bawaan (auto-close saat klik luar).
pub fn render_bottom_right_popup<R>(
    ctx: &Context,
    id_str: &str,
    title: &str,
    icon: &str,
    accent_color: Color32,
    screen_rect: Rect,
    content: impl FnOnce(&mut Ui) -> (R, bool),
) -> (Option<R>, bool) {
    let mut custom_h = None;
    render_bottom_right_panel_custom(
        ctx,
        id_str,
        title,
        icon,
        accent_color,
        screen_rect,
        screen_rect.max.y - 62.0,
        (screen_rect.height() - 140.0).max(300.0),
        &mut custom_h,
        320.0,
        crate::theme::BOTTOM_RIGHT_PANEL_WIDTH,
        true,
        content,
    )
}

/// Helper pembungkus panel mengambang di pojok kanan bawah dengan ukuran, posisi stacking & resize interaktif.
#[allow(clippy::too_many_arguments)]
pub fn render_bottom_right_panel_custom<R>(
    ctx: &Context,
    id_str: &str,
    title: &str,
    icon: &str,
    accent_color: Color32,
    screen_rect: Rect,
    anchor_bottom_y: f32,
    max_height: f32,
    custom_height: &mut Option<f32>,
    default_height: f32,
    width: f32,
    close_on_outside_click: bool,
    content: impl FnOnce(&mut Ui) -> (R, bool),
) -> (Option<R>, bool) {
    let mut close_clicked = false;
    let mut result = None;

    let layout = crate::ChromeLayout::of(ctx);
    let phone = layout.is_phone_sized();
    if phone {
        let side = layout.class == crate::LayoutClass::CompactHeight;
        crate::PhoneOverlay::note(ctx, |o| {
            o.tool_panel = true;
            if side {
                o.window = Some(layout.sheet);
            }
        });
    }
    let margin_right = if phone { 8.0 } else { 16.0 };
    // Di ponsel panel tool berbagi layar dengan kanvas yang sedang dipilih.
    let max_height = match layout.class {
        crate::LayoutClass::Compact => max_height.min(layout.content.height() * 0.38),
        crate::LayoutClass::CompactHeight => max_height.min(layout.sheet.height() - 60.0),
        crate::LayoutClass::Regular => max_height,
    }
    .max(120.0);
    let pos = Pos2::new(screen_rect.max.x - margin_right, anchor_bottom_y);

    let enabled = crate::tool_panel_enabled(ctx);
    let area_response = egui::Area::new(Id::unique(id_str))
        .enabled(enabled)
        .fixed_pos(pos)
        .pivot(Align2::RIGHT_BOTTOM)
        .constrain_to(screen_rect)
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            glass_frame().show(ui, |ui| {
                ui.set_width(if phone { layout.sheet.width() - 20.0 } else { width });
                ui.spacing_mut().item_spacing = Vec2::new(3.0, 4.0);

                let cur_h = custom_height.unwrap_or(default_height).clamp(120.0, max_height);

                // Top Resize Handle (Tarik ke atas / bawah untuk mengubah tinggi panel)
                let (handle_rect, handle_resp) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width(), 10.0),
                    egui::Sense::click_and_drag(),
                );
                if handle_resp.hovered() || handle_resp.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
                }
                let pill_rect = egui::Rect::from_center_size(handle_rect.center(), Vec2::new(36.0, 4.0));
                let pill_color = if handle_resp.dragged() {
                    accent_color
                } else if handle_resp.hovered() {
                    TEXT_SECONDARY
                } else {
                    Color32::from_rgb(70, 75, 90)
                };
                ui.painter().rect_filled(
                    pill_rect,
                    egui::CornerRadius::same(2),
                    pill_color,
                );

                if handle_resp.dragged() {
                    let delta_y = handle_resp.drag_delta().y;
                    let new_h = (cur_h - delta_y).clamp(120.0, max_height);
                    *custom_height = Some(new_h);
                    ui.ctx().request_repaint();
                }

                if handle_resp.double_clicked() {
                    *custom_height = None;
                    ui.ctx().request_repaint();
                }

                // Header
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{} {}", icon, title))
                            .strong()
                            .size(12.5)
                            .color(accent_color),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button(RichText::new(ICON_CLOSE.codepoint).size(12.0).color(TEXT_SECONDARY))
                            .on_hover_text(t!("guide-cancel"))
                            .clicked()
                        {
                            close_clicked = true;
                        }
                    });
                });

                ui.separator();

                // Isi yang lebih lebar dari kolom ponsel digulir, bukan
                // melebarkan panelnya.
                egui::ScrollArea::new([phone, true])
                    .max_height(cur_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let (res, req_close) = content(ui);
                        result = Some(res);
                        if req_close {
                            close_clicked = true;
                        }
                    });
            });
        });

    // ESC key untuk tutup popup (bukan saat Esc milik kotak angka di kanvas)
    if enabled && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        close_clicked = true;
    }

    // Tap / click di luar area popup untuk tutup (hanya jika diizinkan)
    if close_on_outside_click && !close_clicked {
        if let Some(pointer_pos) = ctx.input(|i| i.pointer.interact_pos()) {
            if ctx.input(|i| i.pointer.any_pressed()) && !area_response.response.rect.contains(pointer_pos) {
                close_clicked = true;
            }
        }
    }

    (result, close_clicked)
}
