//! Kunci UI yang diumumkan aplikasi per frame (pola sama dengan
//! `CanvasHud::set_header_band`): widget di crate ini tidak mengenal state
//! aplikasi, jadi cukup bertanya "bolehkah saya diklik sekarang?".

use egui::{Context, Id};

/// Bagian UI yang sedang dikunci karena ada popup yang harus diselesaikan.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UiLockFlags {
    /// Chrome umum: bar, rail, drawer, jendela, sidebar.
    pub chrome: bool,
    /// Panel tool di kanan bawah (Hole Wizard, Teks, Helix, …).
    pub tool_panels: bool,
}

fn key() -> Id {
    Id::unique("ducad-ui-lock-flags")
}

pub fn set_ui_lock(ctx: &Context, flags: UiLockFlags) {
    ctx.data_mut(|d| d.insert_temp(key(), flags));
}

pub fn ui_lock_flags(ctx: &Context) -> UiLockFlags {
    ctx.data(|d| d.get_temp(key())).unwrap_or_default()
}

/// `true` bila chrome umum boleh diklik. Dipakai pada `Area`/`Window::enabled`.
pub fn chrome_enabled(ctx: &Context) -> bool {
    !ui_lock_flags(ctx).chrome
}

/// `true` bila panel tool kanan bawah boleh diklik.
pub fn tool_panel_enabled(ctx: &Context) -> bool {
    !ui_lock_flags(ctx).tool_panels
}
