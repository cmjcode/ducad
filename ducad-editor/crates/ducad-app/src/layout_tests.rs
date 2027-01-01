//! Tata letak chrome di ukuran layar nyata: iPhone, iPad, dan desktop.

use eframe::egui;

use crate::app::DuCADApp;
use crate::test_rig::Rig;

fn screen(w: f32, h: f32) -> egui::Rect {
    egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))
}

/// Gambar untuk ditinjau mata:
/// `DUCAD_SNAPSHOT_DIR=/tmp/ducad cargo test -p ducad-app --lib gallery`.
#[test]
fn gallery() {
    for (name, w, h) in [
        ("phone", 393.0, 852.0),
        ("phone-landscape", 852.0, 393.0),
        ("ipad", 834.0, 1194.0),
        ("ipad-landscape", 1194.0, 834.0),
        ("desktop", 1640.0, 900.0),
    ] {
        let mut rig = Rig::with_screen(DuCADApp::new_for_test(), screen(w, h));
        rig.snapshot(&format!("{name}-solid"));
        let kind = ducad_ui::PrimitiveKind::Box;
        rig.app.create_primitive(kind, [40.0, 30.0, 20.0], [0.0; 3], true);
        rig.app.selected_bodies = rig.app.model.geometry.iter().map(|(b, _)| b).collect();
        rig.app.is_sketching = false;
        rig.settle();
        rig.settle();
        rig.snapshot(&format!("{name}-body"));
        rig.app.selected_bodies.clear();
        rig.app.set_sketch_plane_by_index(0);
        rig.app.set_tool(crate::types::ToolKind::Line);
        rig.settle();
        rig.snapshot(&format!("{name}-sketch"));
    }
}

fn phone_insets() -> egui::epaint::MarginF32 {
    egui::epaint::MarginF32 { top: 59.0, left: 0.0, bottom: 34.0, right: 0.0 }
}

/// Area chrome yang harus utuh di dalam safe area.
const CHROME: &[&str] = &[
    "ducad-topbar-area",
    "ducad-left-toolbar-area",
    "ducad-right-rail",
    "ducad-bottom-right-zoom-pill",
    "ducad-viewcube-area",
];

#[test]
fn chrome_stays_inside_the_safe_area() {
    for (w, h) in [(744.0, 1133.0), (834.0, 1194.0), (1194.0, 834.0), (1133.0, 744.0)] {
        let mut rig = Rig::with_screen(DuCADApp::new_for_test(), screen(w, h));
        rig.insets = phone_insets();
        rig.settle();
        let content = rig.app.layout.content;
        assert_eq!(content, screen(w, h) - phone_insets());
        for id in CHROME {
            let r = rig.area(id);
            assert!(content.expand(0.5).contains_rect(r), "{id} {r:?} di luar {content:?}");
        }
        assert_eq!(rig.app.mobile.touches.canvas, Some(screen(w, h)), "kanvas tetap penuh");
    }
}

/// Semua widget klik di area chrome pada frame terakhir.
pub(crate) fn small_targets(rig: &Rig, id: &str) -> Vec<egui::Rect> {
    let area = rig.area(id);
    rig.ctx.viewport(|vp| {
        vp.prev_pass
            .widgets
            .layers()
            .filter(|(layer, _)| layer.id == egui::Id::unique(id))
            .flat_map(|(_, w)| w.iter())
            .filter(|w| w.enabled && w.sense.senses_click() && area.contains_rect(w.rect))
            .map(|w| w.rect)
            .filter(|r| r.width().min(r.height()) < 43.5)
            .collect()
    })
}

#[test]
fn chrome_targets_are_44_points_on_tablets() {
    for (w, h) in [(834.0, 1194.0), (1024.0, 768.0)] {
        let rig = Rig::with_screen(DuCADApp::new_for_test(), screen(w, h));
        for id in ["ducad-topbar-area", "ducad-left-toolbar-area", "ducad-right-rail"] {
            let small = small_targets(&rig, id);
            assert!(small.is_empty(), "{id} di {w}x{h}: {small:?}");
        }
    }
}

#[test]
fn changing_the_touch_mode_survives_a_theme_change() {
    let mut rig = Rig::new(DuCADApp::new_for_test());
    let height = |rig: &Rig| rig.ctx.global_style().spacing.interact_size.y;
    assert_eq!(height(&rig), 28.0);
    rig.app.touch_config.set_mode(ducad_ui::TouchDesignMode::FingerDesign);
    rig.settle();
    assert_eq!(height(&rig), 44.0);
    rig.app.theme = rig.app.theme.toggled();
    rig.settle();
    assert_eq!(height(&rig), 44.0, "ganti tema tidak mengecilkan target sentuh");
}

#[test]
fn the_interface_scale_changes_the_layout_width() {
    let mut rig = Rig::with_screen(DuCADApp::new_for_test(), screen(1194.0, 834.0));
    rig.app.ui_scale = 1.3;
    rig.settle();
    assert_eq!(rig.ctx.zoom_factor(), 1.3);
}

#[test]
fn the_guide_card_sits_beside_the_rail_on_tablets() {
    let mut rig = Rig::with_screen(DuCADApp::new_for_test(), screen(834.0, 1194.0));
    rig.insets = phone_insets();
    rig.app.set_sketch_plane_by_index(0);
    rig.app.set_tool(crate::types::ToolKind::Line);
    rig.settle();
    let card = ducad_ui::ToolGuides::last_card_rect(&rig.ctx).unwrap();
    assert!(!card.intersects(rig.area("ducad-left-toolbar-area")), "{card:?}");
    assert!(rig.app.layout.content.contains_rect(card), "{card:?}");
}

#[test]
fn bottom_bars_do_not_cover_the_zoom_pill() {
    let mut rig = Rig::with_screen(DuCADApp::new_for_test(), screen(834.0, 1194.0));
    let kind = ducad_ui::PrimitiveKind::Box;
    rig.app.create_primitive(kind, [40.0, 30.0, 20.0], [0.0; 3], true);
    rig.app.is_sketching = false;
    rig.app.selected_bodies = rig.app.model.geometry.iter().map(|(b, _)| b).collect();
    rig.settle();
    rig.settle();
    let pill = rig.area("ducad-bottom-right-zoom-pill");
    let (bar, keys) = (rig.area("ducad-context-action-bar-area"), rig.area("ducad-touch-keys"));
    assert!(!bar.intersects(pill), "{bar:?} {pill:?}");
    assert!(!keys.intersects(bar) && !keys.intersects(pill), "{keys:?}");
}
