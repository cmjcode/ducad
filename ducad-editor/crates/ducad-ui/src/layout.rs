//! Keputusan tata letak chrome, dibuat sekali per frame dan dibaca semua panel.
//!
//! Kelasnya ditentukan dari ukuran area isi (poin, setelah safe area dan
//! keyboard), bukan dari jenis perangkat: iPad di Slide Over dan jendela
//! desktop sempit mendapat tata letak yang sama dengan iPhone.

use egui::{Context, Id, Rect, Vec2};

use crate::theme::{MIN_TOUCH_TARGET, TOUCH_TARGET_IPAD};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LayoutClass {
    /// Lebar < 600: iPhone potret, iPad Slide Over.
    Compact,
    /// Tinggi < 500 dan lebih lebar dari tingginya: iPhone lanskap, termasuk
    /// yang lebarnya tinggal < 600 setelah dikurangi safe area.
    CompactHeight,
    /// iPad dan desktop.
    #[default]
    Regular,
}

pub fn layout_class(content: Vec2) -> LayoutClass {
    if content.y < 500.0 && content.x > content.y {
        LayoutClass::CompactHeight
    } else if content.x < 600.0 {
        LayoutClass::Compact
    } else {
        LayoutClass::Regular
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChromeLayout {
    pub class: LayoutClass,
    /// Layar dikurangi safe area dan keyboard sistem.
    pub content: Rect,
    /// Sisi pendek minimum kontrol chrome (poin).
    pub touch: f32,
    /// Tampilkan pintasan keyboard di label. Mati bila tidak ada keyboard.
    pub key_hints: bool,
    /// Keyboard sistem atau keypad sedang memakan sebagian besar layar.
    pub keyboard: bool,
    /// Ruang terbesar untuk lembar (`bottom_sheet`): di bawah header.
    pub sheet: Rect,
}

impl Default for ChromeLayout {
    fn default() -> Self {
        Self { class: LayoutClass::Regular, content: Rect::EVERYTHING, touch: MIN_TOUCH_TARGET, key_hints: true, keyboard: false, sheet: Rect::EVERYTHING }
    }
}

impl ChromeLayout {
    /// `window` = ukuran sebelum keyboard, supaya keyboard yang muncul tidak
    /// mengganti kelas tata letak di tengah mengetik.
    pub fn new(content: Rect, window: Vec2, large_targets: bool) -> Self {
        Self {
            class: layout_class(window),
            content,
            touch: if large_targets { TOUCH_TARGET_IPAD } else { MIN_TOUCH_TARGET },
            key_hints: true,
            keyboard: window.y - content.height() > 100.0,
            sheet: Rect::NOTHING,
        }
    }

    /// Ruang lembar di bawah `top`: selebar layar di potret, kolom kanan di
    /// lanskap.
    pub fn with_sheet_below(mut self, top: f32) -> Self {
        let area = self.content.shrink(8.0);
        let left = match self.class {
            LayoutClass::Compact => area.left(),
            _ => area.right() - (area.width() * 0.45).min(320.0),
        };
        self.sheet = Rect::from_min_max(egui::pos2(left, top.min(area.bottom())), area.max);
        self
    }

    pub fn publish(self, ctx: &Context) {
        ctx.data_mut(|d| d.insert_temp(Self::id(), self));
    }

    /// Tata letak frame ini; bawaan desktop bila belum diumumkan.
    pub fn of(ctx: &Context) -> Self {
        ctx.data(|d| d.get_temp(Self::id())).unwrap_or_default()
    }

    fn id() -> Id {
        Id::unique("ducad-chrome-layout")
    }

    pub fn large_targets(&self) -> bool {
        self.touch > MIN_TOUCH_TARGET
    }

    /// Layar seukuran ponsel (potret atau lanskap).
    pub fn is_phone_sized(&self) -> bool {
        self.class != LayoutClass::Regular
    }
}

/// Ukuran minimum kontrol yang di desktop sengaja lebih kecil dari target:
/// `desktop` bila memakai tetikus, target sentuh penuh bila layar sentuh.
pub fn touch_or(ctx: &Context, desktop: f32) -> f32 {
    let touch = touch_target(ctx);
    if touch > MIN_TOUCH_TARGET { touch.max(desktop) } else { desktop }
}

/// Sisi pendek minimum kontrol chrome untuk frame ini.
pub fn touch_target(ctx: &Context) -> f32 {
    ChromeLayout::of(ctx).touch
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_screens_get_the_expected_class() {
        use LayoutClass::*;
        for (w, h, want) in [
            (320.0, 568.0, Compact),
            (375.0, 667.0, Compact),
            (393.0, 852.0, Compact),
            (440.0, 956.0, Compact),
            (375.0, 1194.0, Compact),
            (667.0, 375.0, CompactHeight),
            (549.0, 354.0, CompactHeight),
            (852.0, 393.0, CompactHeight),
            (956.0, 440.0, CompactHeight),
            (744.0, 1133.0, Regular),
            (834.0, 1194.0, Regular),
            (1194.0, 834.0, Regular),
            (1640.0, 900.0, Regular),
        ] {
            assert_eq!(layout_class(Vec2::new(w, h)), want, "{w}x{h}");
        }
    }
}
