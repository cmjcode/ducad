//! Pintasan keyboard fisik di iPad.
//!
//! winit iOS hanya meneruskan teks dan Backspace, jadi pintasan didaftarkan
//! sebagai `UIKeyCommand` (`apple_ios.rs`) lalu disuntikkan sebagai event
//! egui. Penangan pintasan yang sudah ada tidak perlu tahu bedanya. UIKit
//! juga menampilkan daftar ini saat ⌘ ditahan.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use eframe::egui::{self, Key, Modifiers};

pub struct KeyCommand {
    pub key: Key,
    pub modifiers: Modifiers,
    pub title: String,
}

/// Sama dengan yang dilaporkan egui di macOS untuk tombol ⌘.
const COMMAND: Modifiers =
    Modifiers { alt: false, ctrl: false, shift: false, mac_cmd: true, command: true };
const COMMAND_SHIFT: Modifiers = Modifiers { shift: true, ..COMMAND };
const COMMAND_ALT: Modifiers = Modifiers { alt: true, ..COMMAND };

pub fn key_commands() -> Vec<KeyCommand> {
    use crate::mode::AppMode;
    use ducad_i18n::t;
    [
        (Key::S, COMMAND, t!("menu-save")),
        (Key::S, COMMAND_SHIFT, t!("menu-save-as")),
        (Key::O, COMMAND, t!("menu-open")),
        (Key::Z, COMMAND, t!("drawer-undo")),
        (Key::Z, COMMAND_SHIFT, t!("drawer-redo")),
        (Key::K, COMMAND, t!("menu-command-palette")),
        (Key::A, COMMAND_SHIFT, t!("chat-open")),
        (Key::C, COMMAND, t!("cmd-sketch-copy")),
        (Key::X, COMMAND, t!("cmd-sketch-cut")),
        (Key::V, COMMAND, t!("cmd-sketch-paste")),
        (Key::G, COMMAND, t!("ctx-group")),
        (Key::G, COMMAND_SHIFT, t!("ctx-ungroup")),
        (Key::Num2, COMMAND_ALT, AppMode::Sketch.label().to_string()),
        (Key::Num3, COMMAND_ALT, AppMode::Solid.label().to_string()),
        (Key::Num4, COMMAND_ALT, AppMode::Vector.label().to_string()),
        (Key::Num5, COMMAND_ALT, AppMode::Ink.label().to_string()),
        (Key::Escape, Modifiers::NONE, t!("touch-key-cancel")),
        (Key::L, Modifiers::NONE, t!("tool-line")),
        (Key::R, Modifiers::NONE, t!("tool-rectangle")),
        (Key::C, Modifiers::NONE, t!("tool-circle")),
        (Key::A, Modifiers::NONE, t!("tool-arc")),
        (Key::E, Modifiers::NONE, t!("tool-ellipse")),
        (Key::Y, Modifiers::NONE, t!("tool-polygon")),
        (Key::O, Modifiers::NONE, t!("tool-offset")),
        (Key::M, Modifiers::NONE, t!("tool-mirror")),
        (Key::T, Modifiers::NONE, t!("tool-trim")),
    ]
    .into_iter()
    .map(|(key, modifiers, title)| KeyCommand { key, modifiers, title })
    .collect()
}

static PRESSED: Mutex<Vec<(Key, Modifiers)>> = Mutex::new(Vec::new());
static KEYBOARD_SEEN: AtomicBool = AtomicBool::new(false);

/// Dipanggil OS saat pintasan ditekan.
pub fn press(key: Key, modifiers: Modifiers) {
    KEYBOARD_SEEN.store(true, Ordering::Relaxed);
    PRESSED.lock().unwrap_or_else(PoisonError::into_inner).push((key, modifiers));
}

/// Keyboard fisik pernah dipakai, jadi petunjuk pintasan berguna.
pub fn keyboard_seen() -> bool {
    KEYBOARD_SEEN.load(Ordering::Relaxed)
}

pub fn take_pressed() -> Vec<(Key, Modifiers)> {
    std::mem::take(&mut *PRESSED.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Mengubah pintasan menjadi event egui. Satu pintasan per frame, dilepas di
/// frame berikutnya: penangan membaca `i.modifiers`, yaitu keadaan SETELAH
/// semua event frame itu diproses.
#[derive(Default)]
pub struct KeyInjector {
    queue: std::collections::VecDeque<(Key, Modifiers)>,
    held: Option<(Key, Modifiers)>,
}

impl KeyInjector {
    pub fn push(&mut self, keys: impl IntoIterator<Item = (Key, Modifiers)>) {
        self.queue.extend(keys);
    }

    /// `true` bila masih perlu frame berikutnya.
    pub fn inject(&mut self, events: &mut Vec<egui::Event>) -> bool {
        let event = |key, modifiers, pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        if let Some((key, modifiers)) = self.held.take() {
            events.push(event(key, modifiers, false));
            events.push(egui::Event::ModifiersChanged(Modifiers::NONE));
        } else if let Some((key, modifiers)) = self.queue.pop_front() {
            events.push(egui::Event::ModifiersChanged(modifiers));
            events.push(event(key, modifiers, true));
            self.held = Some((key, modifiers));
        }
        self.held.is_some() || !self.queue.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::DuCADApp;
    use crate::test_rig::Rig;
    use crate::types::ToolKind;

    #[test]
    fn every_command_is_unique_and_titled() {
        let commands = key_commands();
        for (i, c) in commands.iter().enumerate() {
            // Kunci terjemahan yang hilang tampil sebagai nama kuncinya.
            assert!(!c.title.is_empty() && !c.title.contains('-'), "{}", c.title);
            let twin = commands[..i].iter().any(|d| d.key == c.key && d.modifiers == c.modifiers);
            assert!(!twin, "{:?} {:?} terdaftar dua kali", c.modifiers, c.key);
        }
    }

    #[test]
    fn injected_shortcuts_reach_the_existing_handlers() {
        let mut rig = Rig::new(DuCADApp::new_for_test());
        rig.app.mobile.keys.push([(Key::K, COMMAND)]);
        rig.settle();
        assert!(rig.app.palette.is_open());
        assert!(!rig.ctx.input(|i| i.modifiers.any() || i.key_down(Key::K)), "tombol dilepas");

        let mut rig = Rig::new(DuCADApp::new_for_test());
        rig.app.set_sketch_plane_by_index(0);
        rig.settle();
        // Dua pintasan dalam satu frame: diproses berurutan, tidak tercampur.
        rig.app.mobile.keys.push([(Key::L, Modifiers::NONE), (Key::R, Modifiers::NONE)]);
        rig.step(vec![]);
        assert_eq!(rig.app.tool, ToolKind::Line);
        rig.settle();
        assert_eq!(rig.app.tool, ToolKind::Rectangle);
    }
}
