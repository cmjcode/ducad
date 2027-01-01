//! Tata letak ponsel: dua frame utuh di tiap ukuran dan keadaan nyata.

use eframe::egui;

use crate::app::DuCADApp;
use crate::test_rig::Rig;

fn phone(w: f32, h: f32) -> Rig {
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
    let mut rig = Rig::with_screen(DuCADApp::new_for_test(), screen);
    rig.insets = if w < h {
        egui::epaint::MarginF32 { top: 59.0, left: 0.0, bottom: 34.0, right: 0.0 }
    } else {
        egui::epaint::MarginF32 { top: 0.0, left: 59.0, bottom: 21.0, right: 59.0 }
    };
    rig.settle();
    rig
}

/// Keadaan yang harus tetap rapi di semua ukuran ponsel.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Case {
    Idle,
    Body,
    Sketch,
    Sheet,
    Panel,
    Chat,
    Tool,
    Window,
}

const CASES: [Case; 8] = [
    Case::Idle,
    Case::Body,
    Case::Sketch,
    Case::Sheet,
    Case::Panel,
    Case::Chat,
    Case::Tool,
    Case::Window,
];

fn enter(rig: &mut Rig, case: Case) {
    let app = &mut rig.app;
    app.create_primitive(ducad_ui::PrimitiveKind::Box, [40.0, 30.0, 20.0], [0.0; 3], true);
    app.is_sketching = false;
    if case != Case::Idle {
        app.selected_bodies = app.model.geometry.iter().map(|(b, _)| b).collect();
    }
    match case {
        Case::Idle | Case::Body => {}
        Case::Sketch => {
            app.selected_bodies.clear();
            app.set_sketch_plane_by_index(0);
            app.set_tool(crate::types::ToolKind::Line);
        }
        Case::Sheet => app.feature_tree_drawer_open = true,
        Case::Panel => app.sim.panel_open = true,
        Case::Chat => app.chat.panel.open = true,
        Case::Tool => app.open_body_tool(crate::body_tools::BodyToolPanel::Primitive),
        Case::Window => app.surface_tools.open = true,
    }
    rig.settle();
    rig.settle();
}

/// `DUCAD_SNAPSHOT_DIR=/tmp/ducad cargo test -p ducad-app --lib phone_gallery`.
#[test]
fn phone_gallery() {
    if std::env::var_os("DUCAD_SNAPSHOT_DIR").is_none() {
        return;
    }
    for (name, w, h) in [("p", 393.0, 852.0), ("l", 852.0, 393.0)] {
        for case in CASES {
            let mut rig = phone(w, h);
            enter(&mut rig, case);
            rig.snapshot(&format!("{name}-{case:?}"));
        }
    }
}

const SIZES: [(f32, f32); 6] =
    [(320.0, 568.0), (375.0, 667.0), (393.0, 852.0), (440.0, 956.0), (667.0, 375.0), (956.0, 440.0)];

/// Semua bagian chrome yang bisa tampil di ponsel. Teks status tidak
/// termasuk: ia sengaja digambar di lapisan bawah.
const AREAS: [&str; 9] = [
    "ducad-topbar-area",
    "ducad-left-toolbar-area",
    "ducad-viewcube-area",
    "ducad-context-action-bar-area",
    "ducad-touch-keys",
    "ducad-hud-line-banner",
    "ducad-feature-tree-drawer-area",
    "ducad-sim-panel-area",
    "body_tools_popup",
];

impl Rig {
    /// Bagian chrome yang tergambar di frame terakhir, termasuk jendela `extra`.
    fn visible_areas(&self, extra: &[String]) -> Vec<(String, egui::Rect)> {
        let visible = self.ctx.memory(|m| m.areas().visible_layer_ids());
        let on = |id: egui::Id| visible.iter().any(|l| l.id == id);
        AREAS
            .iter()
            .map(|n| n.to_string())
            .chain(extra.iter().cloned())
            .filter(|n| on(egui::Id::unique(n.as_str())))
            .filter_map(|n| {
                let rect = self.ctx.memory(|m| m.area_rect(egui::Id::unique(n.as_str())))?;
                Some((n, rect))
            })
            .collect()
    }
}

#[test]
fn nothing_overlaps_or_leaves_the_screen() {
    let windows = [ducad_i18n::t!("surface-title"), "ducad-chat-sidebar".to_string()];
    for (w, h) in SIZES {
        for case in CASES {
            let mut rig = phone(w, h);
            enter(&mut rig, case);
            let content = rig.app.layout.content.expand(0.5);
            let areas = rig.visible_areas(&windows);
            let least = if matches!(case, Case::Idle | Case::Panel | Case::Sheet | Case::Chat) { 2 } else { 3 };
            assert!(areas.len() >= least, "{case:?} {w}x{h}: {areas:?}");
            for (i, (name, rect)) in areas.iter().enumerate() {
                assert!(content.contains_rect(*rect), "{case:?} {w}x{h}: {name} {rect:?} di luar {content:?}");
                for (other, r2) in &areas[i + 1..] {
                    let hit = rect.intersect(*r2);
                    assert!(
                        hit.width() < 1.0 || hit.height() < 1.0,
                        "{case:?} {w}x{h}: {name} {rect:?} menumpuk {other} {r2:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn the_canvas_keeps_most_of_a_portrait_phone() {
    for (case, want) in [(Case::Idle, 560.0), (Case::Body, 480.0), (Case::Sketch, 560.0)] {
        let mut rig = phone(393.0, 852.0);
        enter(&mut rig, case);
        let (mut top, mut bottom) = (0.0_f32, 852.0_f32);
        for (name, r) in rig.visible_areas(&[]) {
            match r.center().y < 300.0 {
                _ if name == "ducad-viewcube-area" => {}
                true => top = top.max(r.bottom()),
                false => bottom = bottom.min(r.top()),
            }
        }
        assert!(bottom - top >= want, "{case:?}: {}", bottom - top);
    }
}

#[test]
fn phone_controls_are_44_points() {
    for (w, h) in SIZES {
        let rig = phone(w, h);
        for id in ["ducad-topbar-area", "ducad-left-toolbar-area"] {
            let small = crate::layout_tests::small_targets(&rig, id);
            assert!(small.is_empty(), "{id} {w}x{h}: {small:?}");
        }
    }
}

#[test]
fn rotating_keeps_the_sheet_and_the_selection() {
    let mut rig = phone(393.0, 852.0);
    enter(&mut rig, Case::Sheet);
    let selected = rig.app.selected_bodies.clone();
    assert!(!selected.is_empty());
    for (w, h) in [(852.0, 393.0), (393.0, 852.0), (1194.0, 834.0)] {
        rig.screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
        rig.insets = Default::default();
        rig.settle();
        assert!(rig.app.feature_tree_drawer_open, "{w}x{h}");
        assert_eq!(rig.app.selected_bodies, selected);
    }
}

#[test]
fn only_the_last_opened_sheet_stays_open() {
    let mut rig = phone(393.0, 852.0);
    rig.app.items_drawer_open = true;
    rig.settle();
    rig.app.toggle_chat();
    rig.settle();
    assert!(rig.app.chat.panel.open && !rig.app.items_drawer_open);
    rig.app.toggle_topbar_panel(ducad_ui::TopBarPanel::Lighting);
    rig.settle();
    assert!(rig.app.lighting_drawer_open && !rig.app.chat.panel.open);
}

fn drag(rig: &mut Rig, from: egui::Pos2, dy: f32) {
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    rig.step(vec![egui::Event::PointerMoved(from), button(from, true)]);
    for i in 1..=10 {
        rig.step(vec![egui::Event::PointerMoved(from + egui::vec2(0.0, dy * i as f32 / 10.0))]);
    }
    // Berhenti sebelum dilepas: tanpa lemparan.
    for _ in 0..5 {
        rig.step(vec![egui::Event::PointerMoved(from + egui::vec2(0.0, dy))]);
    }
    rig.step(vec![button(from + egui::vec2(0.0, dy), false)]);
    rig.settle();
}

#[test]
fn a_sheet_is_dragged_between_detents_and_away() {
    use ducad_ui::{BottomSheet, Detent};
    let mut rig = phone(393.0, 852.0);
    enter(&mut rig, Case::Sheet);
    let grip = |rig: &Rig| BottomSheet::rect(&rig.ctx).center_top() + egui::vec2(0.0, 9.0);
    assert_eq!(BottomSheet::detent(&rig.ctx), Detent::Half);
    let p = grip(&rig);
    drag(&mut rig, p, -300.0);
    assert_eq!(BottomSheet::detent(&rig.ctx), Detent::Full);
    let p = grip(&rig);
    drag(&mut rig, p, 580.0);
    assert_eq!(BottomSheet::detent(&rig.ctx), Detent::Peek);
    assert!(rig.app.feature_tree_drawer_open);
    let p = grip(&rig);
    drag(&mut rig, p, 60.0);
    assert!(!rig.app.feature_tree_drawer_open, "diseret keluar = tutup");
}

#[test]
fn touching_the_canvas_lowers_a_half_sheet() {
    use ducad_ui::{BottomSheet, Detent};
    let mut rig = phone(393.0, 852.0);
    enter(&mut rig, Case::Sheet);
    rig.click(egui::pos2(60.0, 340.0));
    assert_eq!(BottomSheet::detent(&rig.ctx), Detent::Peek);
    assert!(rig.visible_areas(&[]).iter().any(|(n, _)| n == "ducad-left-toolbar-area"));
}

#[test]
fn phone_menus_fit_the_screen() {
    for (w, h) in [(375.0, 667.0), (667.0, 375.0)] {
        for right in [false, true] {
            let mut rig = phone(w, h);
            let bar = rig.area("ducad-topbar-area");
            let x = if right { bar.right() - 32.0 } else { bar.left() + 32.0 };
            rig.click(egui::pos2(x, bar.center().y));
            rig.settle();
            let content = rig.app.layout.content;
            let menus: Vec<egui::Rect> = rig.ctx.memory(|m| {
                m.areas()
                    .visible_layer_ids()
                    .iter()
                    .filter(|l| l.order == egui::Order::Foreground && !AREAS.iter().any(|a| egui::Id::unique(a) == l.id))
                    .filter_map(|l| m.area_rect(l.id))
                    .filter(|r| r.width() > 150.0 && r.height() > 200.0)
                    .collect()
            });
            assert!(!menus.is_empty(), "menu {right} tidak terbuka di {w}x{h}");
            for m in menus {
                assert!(content.expand(1.0).contains_rect(m), "{right} {w}x{h}: {m:?}");
            }
        }
    }
}

#[test]
fn every_tool_window_fits_a_phone() {
    use crate::types::ParityCmd as C;
    let commands = [
        C::Parameters, C::Inspect, C::ExportPng, C::Compare, C::NamedViews, C::CrashReports,
        C::AssemblyTools, C::MotionTools, C::InspectTools, C::SurfaceTools, C::PlasticTools,
    ];
    for (w, h) in [(375.0, 667.0), (667.0, 375.0)] {
        for cmd in commands {
            let mut rig = phone(w, h);
            enter(&mut rig, Case::Idle);
            let ctx = rig.ctx.clone();
            rig.app.run_palette_action(&ctx, crate::types::PaletteAction::Parity(cmd));
            rig.settle();
            rig.settle();
            let content = rig.app.layout.content.expand(1.0);
            let window = ducad_ui::PhoneOverlay::last(&rig.ctx).window;
            assert!(window.is_some(), "{cmd:?} tidak memakai fit_phone");
            rig.ctx.memory(|m| {
                for l in m.areas().visible_layer_ids().iter().filter(|l| l.order == egui::Order::Middle) {
                    let Some(r) = m.area_rect(l.id) else { continue };
                    assert!(content.contains_rect(r), "{cmd:?} {w}x{h}: {r:?} di luar {content:?}");
                }
            });
        }
    }
}

/// Layar dan dialog yang menutup sebagian besar kanvas.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Screen {
    Keypad,
    Palette,
    Rename,
    SaveName,
    Welcome,
    Lesson,
    Drawing,
    Brief,
}

const SCREENS: [Screen; 8] = [
    Screen::Keypad,
    Screen::Palette,
    Screen::Rename,
    Screen::SaveName,
    Screen::Welcome,
    Screen::Lesson,
    Screen::Drawing,
    Screen::Brief,
];

fn open_screen(rig: &mut Rig, screen: Screen) {
    enter(rig, Case::Body);
    let rename = |rig: &mut Rig| {
        rig.app.rename_target = crate::app::RenameTarget::Body3d(rig.app.model.doc.bodies.keys().next().unwrap());
        rig.app.rename_popup_open = true;
    };
    match screen {
        Screen::Keypad => {
            rig.app.mobile.keyboard.enabled = true;
            rename(rig);
        }
        Screen::Palette => rig.app.palette.open(),
        Screen::Rename => rename(rig),
        Screen::SaveName => rig.app.save_flow.name_dialog = Some("Braket".into()),
        Screen::Welcome => rig.app.start_onboarding(),
        Screen::Lesson => {
            rig.app.start_onboarding();
            rig.app.onboarding.state.go_to(2);
        }
        Screen::Drawing => rig.app.open_drawing_sheet(),
        Screen::Brief => rig.app.open_brief_studio(),
    }
    rig.settle();
    rig.settle();
}

#[test]
fn screen_gallery() {
    if std::env::var_os("DUCAD_SNAPSHOT_DIR").is_none() {
        return;
    }
    for (name, w, h) in [("p", 393.0, 852.0), ("l", 852.0, 393.0)] {
        for screen in SCREENS {
            let mut rig = phone(w, h);
            open_screen(&mut rig, screen);
            rig.snapshot(&format!("{name}-{screen:?}"));
        }
    }
}

#[test]
fn every_screen_and_dialog_fits_a_phone() {
    for (w, h) in SIZES {
        for screen in SCREENS {
            let mut rig = phone(w, h);
            open_screen(&mut rig, screen);
            // Safe area penuh: keypad mempersempit `layout.content`.
            let content = (rig.screen - rig.insets).expand(1.0);
            rig.ctx.memory(|m| {
                let shown: Vec<egui::Rect> = m
                    .areas()
                    .visible_layer_ids()
                    .iter()
                    .filter(|l| matches!(l.order, egui::Order::Foreground | egui::Order::Middle))
                    .filter_map(|l| m.area_rect(l.id))
                    .collect();
                for r in shown {
                    assert!(content.contains_rect(r), "{screen:?} {w}x{h}: {r:?} di luar {content:?}");
                }
            });
        }
    }
}

#[test]
fn a_docked_keypad_never_covers_the_bars_or_the_canvas() {
    for (w, h) in SIZES {
        let mut rig = phone(w, h);
        open_screen(&mut rig, Screen::Keypad);
        let pad = rig.app.mobile.keyboard.rect().expect("keypad tampil");
        if w == 393.0 {
            assert!(pad.width() > 300.0, "kotak nama kosong harus mendapat keypad huruf: {pad:?}");
        }
        assert!((rig.screen - rig.insets).contains_rect(pad), "{w}x{h}: {pad:?}");
        for (name, r) in rig.visible_areas(&["ducad-rename-popup-area".into()]) {
            assert!(!r.intersects(pad), "{w}x{h}: {name} {r:?} di balik keypad {pad:?}");
        }
        if h >= 800.0 {
            let header = rig.area("ducad-topbar-area");
            let bar = rig.area("ducad-context-action-bar-area");
            assert!(bar.top() - header.bottom() >= 300.0, "{w}x{h}");
        }
    }
}

#[test]
fn full_screens_can_be_closed_by_touch() {
    for (w, h) in SIZES {
        let mut rig = phone(w, h);
        open_screen(&mut rig, Screen::Drawing);
        let p = rig.area("ducad-drawing-sheet-overlay").min + egui::vec2(42.0, 42.0);
        rig.click(p);
        assert!(!rig.app.drawing_sheet_state.is_open, "lembar gambar {w}x{h}");

        let mut rig = phone(w, h);
        open_screen(&mut rig, Screen::Brief);
        let p = rig.area("ducad-brief-studio-overlay").right_top() + egui::vec2(-32.0, 30.0);
        rig.click(p);
        assert!(!rig.app.brief.ui.open, "brief {w}x{h}");
    }
}
