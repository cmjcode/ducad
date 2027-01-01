//! Pengganti tombol keyboard di layar sentuh: modifier lengket, strip tombol
//! kontekstual, dan penyaring petunjuk pintasan.

use ducad_i18n::t;
use egui::{Context, Id, RichText, Ui, Vec2};
use egui_icons::icons;

use crate::canvas_hud::CanvasHud;
use crate::layout::{touch_target, ChromeLayout};
use crate::theme::{pill_frame, TEXT_PRIMARY};

/// Modifier yang ditahan lewat tombol di layar, sampai dimatikan.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StickyKeys {
    /// Setara Shift/⌘ saat memilih: tambah ke seleksi.
    pub extend: bool,
    /// Setara Shift saat menyeret: sudut bebas, atau sudut terkunci pada Pen.
    pub angle: bool,
}

impl StickyKeys {
    fn id() -> Id {
        Id::unique("ducad-sticky-keys")
    }

    pub fn of(ctx: &Context) -> Self {
        ctx.data(|d| d.get_temp(Self::id())).unwrap_or_default()
    }

    pub fn store(self, ctx: &Context) {
        ctx.data_mut(|d| d.insert_temp(Self::id(), self));
    }
}

/// Klik berikutnya menambah seleksi, bukan menggantinya.
pub fn extend_held(ctx: &Context) -> bool {
    ctx.input(|i| i.modifiers.shift || i.modifiers.command) || StickyKeys::of(ctx).extend
}

/// Shift untuk sudut (lihat [`StickyKeys::angle`]).
pub fn angle_held(ctx: &Context) -> bool {
    ctx.input(|i| i.modifiers.shift) || StickyKeys::of(ctx).angle
}

/// Klik kanan, atau tekan-lama di layar sentuh.
pub fn alt_clicked(response: &egui::Response) -> bool {
    response.secondary_clicked() || response.long_touched()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NudgeDir {
    Left,
    Right,
    Up,
    Down,
    /// Sumbu Z (hanya body).
    Raise,
    Lower,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchKey {
    Finish,
    StepBack,
    Cancel,
    DeleteNode,
    /// Toggle [`StickyKeys::extend`].
    Extend,
    /// Toggle yang sama, sebutannya untuk garis potong lembar gambar.
    SteppedSection,
    /// Toggle [`StickyKeys::angle`], sebutannya untuk memutar body.
    FreeAngle,
    /// Toggle yang sama, sebutannya untuk tool Pen.
    LockAngle,
    Nudge(NudgeDir),
}

impl TouchKey {
    fn label(self) -> String {
        match self {
            Self::Finish => t!("touch-key-finish"),
            Self::StepBack => t!("touch-key-step-back"),
            Self::Cancel => t!("touch-key-cancel"),
            Self::DeleteNode => t!("touch-key-delete-node"),
            Self::Extend => t!("touch-key-extend"),
            Self::SteppedSection => t!("touch-key-stepped-section"),
            Self::FreeAngle => t!("touch-key-free-angle"),
            Self::LockAngle => t!("touch-key-lock-angle"),
            Self::Nudge(dir) => match dir {
                NudgeDir::Left => icons::ICON_ARROW_BACK.codepoint,
                NudgeDir::Right => icons::ICON_ARROW_FORWARD.codepoint,
                NudgeDir::Up => icons::ICON_ARROW_UPWARD.codepoint,
                NudgeDir::Down => icons::ICON_ARROW_DOWNWARD.codepoint,
                NudgeDir::Raise => icons::ICON_VERTICAL_ALIGN_TOP.codepoint,
                NudgeDir::Lower => icons::ICON_VERTICAL_ALIGN_BOTTOM.codepoint,
            }
            .to_string(),
        }
    }

    fn is_sticky(self, sticky: StickyKeys) -> bool {
        match self {
            Self::Extend | Self::SteppedSection => sticky.extend,
            Self::FreeAngle | Self::LockAngle => sticky.angle,
            _ => false,
        }
    }
}

/// Modifier tanpa tombolnya di layar tidak boleh tertinggal menyala.
pub fn release_hidden(ctx: &Context, keys: &[TouchKey]) {
    let mut sticky = StickyKeys::of(ctx);
    sticky.extend &= keys.contains(&TouchKey::Extend) || keys.contains(&TouchKey::SteppedSection);
    sticky.angle &= keys.contains(&TouchKey::FreeAngle) || keys.contains(&TouchKey::LockAngle);
    sticky.store(ctx);
}

/// Strip tombol; mengembalikan tombol aksi yang diketuk. Toggle modifier
/// ditangani di sini.
pub fn show_touch_keys(ui: &mut Ui, keys: &[TouchKey], max_width: f32) -> Option<TouchKey> {
    let mut picked = None;
    let mut sticky = StickyKeys::of(ui.ctx());
    pill_frame().show(ui, |ui| {
        let side = touch_target(ui.ctx());
        ui.spacing_mut().item_spacing = Vec2::new(4.0, 0.0);
        crate::left_toolbar::rail_scroll(ui, true, max_width - 24.0, |ui| {
            ui.horizontal(|ui| {
                for &key in keys {
                    let clicked = if matches!(key, TouchKey::Nudge(_)) {
                        let icon = RichText::new(key.label()).size(16.0).color(TEXT_PRIMARY);
                        ui.add(egui::Button::new(icon).min_size(Vec2::splat(side))).clicked()
                    } else {
                        CanvasHud::hud_toggle_btn(ui, key.label(), key.is_sticky(sticky)).clicked()
                    };
                    if clicked {
                        match key {
                            TouchKey::Extend | TouchKey::SteppedSection => sticky.extend = !sticky.extend,
                            TouchKey::FreeAngle | TouchKey::LockAngle => sticky.angle = !sticky.angle,
                            _ => picked = Some(key),
                        }
                    }
                }
            });
        });
    });
    sticky.store(ui.ctx());
    picked
}

/// `text` tanpa petunjuk pintasan bila tidak ada keyboard.
pub fn key_hint_text(ctx: &Context, text: String) -> String {
    if ChromeLayout::of(ctx).key_hints { text } else { strip_key_hints(&text) }
}

/// Buang `(Enter)`, `(⌘S)`, `(Del / Backspace)`, … dari teks. Kurung lain
/// seperti `(mm)` atau `({n} sisi)` dibiarkan.
pub fn strip_key_hints(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('(') {
        let Some(len) = rest[open..].find(')') else { break };
        let (before, tail) = rest.split_at(open);
        if is_key_hint(&tail[1..len]) {
            out.push_str(before.trim_end());
        } else {
            out.push_str(before);
            out.push_str(&tail[..=len]);
        }
        rest = &tail[len + 1..];
    }
    out.push_str(rest);
    out
}

fn is_key_hint(inner: &str) -> bool {
    const KEYS: [&str; 13] = [
        "Ctrl", "Cmd", "Shift", "Alt", "Enter", "Esc", "Del", "Delete", "Backspace", "Tab", "Space",
        "⌘", "⇧",
    ];
    let mut parts = inner.split(['+', '/', ' ', '⌘', '⇧']).filter(|p| !p.is_empty()).peekable();
    (parts.peek().is_some() || inner.contains('⌘'))
        && parts.all(|p| {
            KEYS.contains(&p) || (p.chars().count() == 1 && p.chars().all(|c| c.is_ascii_uppercase()))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_key_hints_are_removed() {
        for (text, want) in [
            ("Apply (Enter)", "Apply"),
            ("Simpan (⌘S)", "Simpan"),
            ("Simpan Sebagai (⌘+Shift+S)", "Simpan Sebagai"),
            ("Hapus (Del / Backspace)", "Hapus"),
            ("Line: click start point (L)", "Line: click start point"),
            ("extend to boundary (Shift+E)", "extend to boundary"),
            ("Polygon (6 sides): click (P) here", "Polygon (6 sides): click here"),
            ("Tebal (mm)", "Tebal (mm)"),
            ("kurung ( terbuka", "kurung ( terbuka"),
            ("kosong ()", "kosong ()"),
        ] {
            assert_eq!(strip_key_hints(text), want);
        }
    }

    #[test]
    fn a_modifier_is_released_when_its_button_disappears() {
        let ctx = Context::default();
        StickyKeys { extend: true, angle: true }.store(&ctx);
        release_hidden(&ctx, &[TouchKey::Extend]);
        assert_eq!(StickyKeys::of(&ctx), StickyKeys { extend: true, angle: false });
        assert!(extend_held(&ctx) && !angle_held(&ctx));
    }
}
