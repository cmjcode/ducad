//! Lembar untuk layar seukuran ponsel: pengganti laci dan panel mengambang.
//!
//! Potret: lembar bawah dengan tiga ketinggian yang bisa diseret. Lanskap:
//! lembar samping kanan setinggi layar. Isi laci tidak tahu perbedaannya;
//! lebar dan tingginya dibaca dari `ui` dan [`panel_width`].

use egui::{Context, CornerRadius, Id, Rect, Sense, Ui, UiBuilder, Vec2};

use crate::layout::{ChromeLayout, LayoutClass};
use crate::theme::TEXT_MUTED;

/// Pekat: lembar menutup status dan kubus pandang, bukan menumpuknya.
const SHEET_FILL: egui::Color32 = egui::Color32::from_rgb(20, 22, 27);
/// Tinggi lembar saat hanya kepalanya yang tampak.
pub const PEEK_HEIGHT: f32 = 64.0;
/// Pita pegangan di atas isi.
const HANDLE_HEIGHT: f32 = 18.0;
/// Lama (detik) gerak jari diteruskan saat dilepas.
const FLING_SECS: f32 = 0.15;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Detent {
    Peek,
    #[default]
    Half,
    Full,
}

impl Detent {
    pub fn height(self, full: f32) -> f32 {
        match self {
            Detent::Peek => PEEK_HEIGHT.min(full),
            Detent::Half => (full * 0.5).max(PEEK_HEIGHT).min(full),
            Detent::Full => full,
        }
    }
}

/// Ketinggian tujuan saat pegangan dilepas pada `height` dengan kecepatan
/// `up` (poin/detik, positif = ke atas). `None` = diseret keluar, tutup.
pub fn settle(height: f32, up: f32, full: f32) -> Option<Detent> {
    let aim = height + up * FLING_SECS;
    if aim < PEEK_HEIGHT * 0.5 {
        return None;
    }
    [Detent::Peek, Detent::Half, Detent::Full]
        .into_iter()
        .min_by(|a, b| (a.height(full) - aim).abs().total_cmp(&(b.height(full) - aim).abs()))
}

#[derive(Clone, Copy, Default)]
struct SheetState {
    owner: Option<Id>,
    detent: Detent,
    /// Tinggi selama diseret.
    dragging: Option<f32>,
}

pub struct BottomSheet;

impl BottomSheet {
    fn state_id() -> Id {
        Id::unique("ducad-bottom-sheet-state")
    }

    fn state(ctx: &Context) -> SheetState {
        ctx.data(|d| d.get_temp(Self::state_id())).unwrap_or_default()
    }

    fn store(ctx: &Context, state: SheetState) {
        ctx.data_mut(|d| d.insert_temp(Self::state_id(), state));
    }

    /// Lembar `owner` terbuka frame ini. Lembar baru mulai di `initial`.
    pub fn open(ctx: &Context, owner: Id, initial: Detent) {
        if Self::state(ctx).owner != Some(owner) {
            Self::store(ctx, SheetState { owner: Some(owner), detent: initial, dragging: None });
        }
    }

    pub fn close(ctx: &Context) {
        Self::store(ctx, SheetState::default());
    }

    /// Lembar yang tadinya terbuka diseret keluar layar.
    pub fn dismissed(ctx: &Context) -> bool {
        Self::state(ctx).owner.is_none()
    }

    pub fn detent(ctx: &Context) -> Detent {
        Self::state(ctx).detent
    }

    pub fn set_detent(ctx: &Context, detent: Detent) {
        Self::store(ctx, SheetState { detent, dragging: None, ..Self::state(ctx) });
    }

    /// Tempat lembar yang terbuka frame ini.
    pub fn rect(ctx: &Context) -> Rect {
        let layout = ChromeLayout::of(ctx);
        let max = layout.sheet;
        if layout.class != LayoutClass::Compact {
            return max;
        }
        let state = Self::state(ctx);
        // Dengan keyboard tampil setengah layar tinggal beberapa baris.
        let detent = if layout.keyboard { Detent::Full } else { state.detent };
        let height = state.dragging.unwrap_or_else(|| detent.height(max.height()));
        Rect::from_min_max(egui::pos2(max.left(), max.bottom() - height), max.max)
    }

    /// Tinggi yang tersedia untuk isi.
    pub fn content_height(ctx: &Context) -> f32 {
        (Self::rect(ctx).height() - HANDLE_HEIGHT).max(0.0)
    }

    /// Gambar lembar. Mengembalikan hasil isi dan `true` bila diseret keluar.
    pub fn show<R>(
        ctx: &Context,
        id: &str,
        enabled: bool,
        add: impl FnOnce(&mut Ui) -> R,
    ) -> (R, bool) {
        let rect = Self::rect(ctx);
        let portrait = ChromeLayout::of(ctx).class == LayoutClass::Compact;
        let mut closed = false;
        let inner = egui::Area::new(Id::unique(id))
            .enabled(enabled)
            .fixed_pos(rect.min)
            .constrain(false)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.allocate_rect(rect, Sense::hover());
                ui.painter().rect_filled(rect, CornerRadius::same(14), SHEET_FILL);
                let mut top = rect.top();
                if portrait {
                    // Seluruh kepala bisa diseret; tombol isi digambar di
                    // atasnya sehingga tetap menang saat diketuk.
                    let grip = Rect::from_min_size(rect.min, Vec2::new(rect.width(), PEEK_HEIGHT.min(rect.height())));
                    let resp = ui.interact(grip, ui.scope_id().with("grip"), Sense::click_and_drag());
                    closed = Self::drag(ctx, &resp, rect.height());
                    let bar = Rect::from_center_size(
                        egui::pos2(rect.center().x, rect.top() + HANDLE_HEIGHT * 0.5),
                        Vec2::new(36.0, 5.0),
                    );
                    ui.painter().rect_filled(bar, CornerRadius::same(3), TEXT_MUTED);
                    top += HANDLE_HEIGHT;
                }
                let body = Rect::from_min_max(egui::pos2(rect.left(), top), rect.max);
                let mut child = ui.new_child(UiBuilder::new().max_rect(body));
                child.shrink_clip_rect(body);
                egui::ScrollArea::both()
                    .id_salt(id)
                    .auto_shrink(false)
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(&mut child, add)
                    .inner
            })
            .inner;
        (inner, closed)
    }

    fn drag(ctx: &Context, resp: &egui::Response, height: f32) -> bool {
        let full = ChromeLayout::of(ctx).sheet.height();
        let mut state = Self::state(ctx);
        if resp.dragged() {
            let h = state.dragging.unwrap_or(height) - resp.drag_delta().y;
            state.dragging = Some(h.clamp(0.0, full));
            Self::store(ctx, state);
        } else if resp.drag_stopped() {
            let up = -ctx.input(|i| i.pointer.velocity().y);
            let Some(detent) = settle(state.dragging.unwrap_or(height), up, full) else {
                Self::close(ctx);
                return true;
            };
            Self::set_detent(ctx, detent);
        } else if resp.clicked() {
            let next = if state.detent == Detent::Half { Detent::Full } else { Detent::Half };
            Self::set_detent(ctx, next);
        }
        false
    }
}

/// Lebar isi panel: `desktop` poin, atau selebar lembar di layar ponsel.
pub fn panel_width(ui: &Ui, desktop: f32) -> f32 {
    if ChromeLayout::of(ui.ctx()).is_phone_sized() { ui.available_width() - 4.0 } else { desktop }
}

/// Lebar isi dialog: `desktop` poin, atau yang muat di layar ponsel.
pub fn dialog_width(ui: &Ui, desktop: f32) -> f32 {
    desktop.min(ui.ctx().content_rect().width() - 40.0)
}

/// Di ponsel isi yang lebih tinggi dari `max_height` digulir; selain itu tidak
/// diubah.
pub fn phone_scroll<R>(ui: &mut Ui, max_height: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    if !ChromeLayout::of(ui.ctx()).is_phone_sized() {
        return add(ui);
    }
    // Area mengingat tinggi lamanya; tanpa batas bawah ini isinya tidak pernah
    // tumbuh melewatinya.
    egui::ScrollArea::vertical()
        .max_height(max_height)
        .min_scrolled_height(max_height)
        .show(ui, add)
        .inner
}

/// Tinggi gagang ubah-ukuran milik laci; di ponsel gagang lembar yang dipakai.
pub fn resize_handle_height(ui: &Ui) -> f32 {
    if ChromeLayout::of(ui.ctx()).is_phone_sized() { 0.0 } else { 10.0 }
}

/// Jendela dan panel tool yang tampil di ponsel pada frame sebelumnya;
/// chrome lain menyingkir darinya.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PhoneOverlay {
    /// Ruang yang dipakai jendela di bawah header (potret) atau di kanan.
    pub window: Option<Rect>,
    /// Panel tool menempati tempat bilah konteks.
    pub tool_panel: bool,
}

impl PhoneOverlay {
    fn id() -> Id {
        Id::unique("ducad-phone-overlay")
    }

    pub(crate) fn note(ctx: &Context, set: impl FnOnce(&mut Self)) {
        let frame = ctx.cumulative_frame_nr();
        let appeared = Self::last(ctx) == Self::default();
        ctx.data_mut(|d| {
            let slot = d.get_temp_mut_or_default::<(u64, Self)>(Self::id());
            if slot.0 != frame {
                *slot = (frame, Self::default());
            }
            set(&mut slot.1);
        });
        if appeared {
            // Chrome digambar sebelum jendelanya, jadi baru menyingkir di
            // frame berikutnya.
            ctx.request_repaint();
        }
    }

    pub fn last(ctx: &Context) -> Self {
        let frame = ctx.cumulative_frame_nr();
        ctx.data(|d| d.get_temp::<(u64, Self)>(Self::id()))
            .filter(|(f, _)| f + 1 >= frame)
            .map(|(_, o)| o)
            .unwrap_or_default()
    }
}

/// Menyesuaikan `egui::Window` dengan layar ponsel. Panggil tepat sebelum
/// `.show()` supaya menang atas ukuran dan posisi bawaan desktop.
pub trait FitPhone: Sized {
    fn fit_phone(self, ctx: &Context) -> Self;
}

impl FitPhone for egui::Window<'_> {
    fn fit_phone(self, ctx: &Context) -> Self {
        let layout = ChromeLayout::of(ctx);
        if !layout.is_phone_sized() {
            return self;
        }
        let area = layout.sheet;
        let screen = ctx.content_rect();
        // Potret: separuh atas saja, supaya objek di kanvas tetap bisa dipilih.
        let max_h = match layout.class {
            LayoutClass::Compact if !layout.keyboard => area.height() * 0.5,
            _ => area.height(),
        };
        let space = Rect::from_min_size(area.min, Vec2::new(area.width(), max_h));
        PhoneOverlay::note(ctx, |o| o.window = Some(space));
        self.anchor(egui::Align2::RIGHT_TOP, area.right_top() - screen.right_top())
            .resizable(false)
            .collapsible(false)
            .min_width(0.0)
            .default_width(area.width())
            .max_width(area.width())
            .max_height((max_h - 44.0).max(80.0))
            .scroll(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: f32 = 700.0;

    #[test]
    fn releasing_the_handle_snaps_to_the_nearest_detent() {
        for (height, up, want) in [
            (80.0, 0.0, Some(Detent::Peek)),
            (200.0, 0.0, Some(Detent::Peek)),
            (230.0, 0.0, Some(Detent::Half)),
            (500.0, 0.0, Some(Detent::Half)),
            (560.0, 0.0, Some(Detent::Full)),
            // Lemparan mengalahkan jarak.
            (400.0, 1500.0, Some(Detent::Full)),
            (400.0, -1500.0, Some(Detent::Peek)),
            (20.0, 0.0, None),
            (64.0, -800.0, None),
        ] {
            assert_eq!(settle(height, up, FULL), want, "{height} {up}");
        }
    }

    #[test]
    fn detents_stay_inside_a_short_sheet() {
        for d in [Detent::Peek, Detent::Half, Detent::Full] {
            assert!(d.height(50.0) <= 50.0 && d.height(100.0) >= PEEK_HEIGHT);
        }
    }
}
