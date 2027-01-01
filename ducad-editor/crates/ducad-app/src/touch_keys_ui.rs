//! Tombol di layar untuk aksi yang di desktop hanya ada di keyboard.

use ducad_sketch::commands::TranslateEntities;
use ducad_ui::{NudgeDir, TouchKey};
use eframe::egui;
use glam::{DVec2, Vec3};

use crate::app::DuCADApp;
use crate::types::ToolKind;

const NUDGE_STEP_MM: f32 = 1.0;

fn nudge_delta(dir: NudgeDir) -> Vec3 {
    NUDGE_STEP_MM
        * match dir {
            NudgeDir::Left => Vec3::NEG_X,
            NudgeDir::Right => Vec3::X,
            NudgeDir::Up => Vec3::Y,
            NudgeDir::Down => Vec3::NEG_Y,
            NudgeDir::Raise => Vec3::Z,
            NudgeDir::Lower => Vec3::NEG_Z,
        }
}

impl DuCADApp {
    /// Tombol yang relevan untuk keadaan sekarang. Kosong = strip tidak tampil.
    pub fn touch_keys(&self) -> Vec<TouchKey> {
        use TouchKey::*;
        if self.drawing_sheet_state.is_open {
            let section = self.drawing_sheet_state.section_tool_active;
            return if section { vec![SteppedSection] } else { Vec::new() };
        }
        if self.canvas_selection_locked() {
            return Vec::new();
        }
        match self.tool {
            ToolKind::PenBezier if self.vector_state.pen.builder.last_point().is_some() => {
                vec![Finish, StepBack, Cancel, LockAngle]
            }
            ToolKind::NodeEdit if !self.vector_state.node_selection.is_empty() => {
                vec![Extend, DeleteNode]
            }
            ToolKind::Freehand if self.freehand.preview.is_some() => vec![Finish, Cancel],
            // Garis dan Spline punya HUD Selesai/Batal sendiri.
            ToolKind::Line | ToolKind::Spline => Vec::new(),
            _ if !self.pending_points.is_empty() => vec![Cancel],
            ToolKind::Select if self.is_sketching && !self.selected.is_empty() => {
                [NudgeDir::Left, NudgeDir::Right, NudgeDir::Up, NudgeDir::Down].map(Nudge).to_vec()
            }
            ToolKind::Select if !self.is_sketching => {
                let mut keys = Vec::new();
                if !self.selected_bodies.is_empty()
                    || self.active_face.is_some()
                    || !self.selected_faces.is_empty()
                {
                    keys.push(Extend);
                }
                if self.active_face.is_none() && self.selected_single_body_center().is_some() {
                    keys.push(FreeAngle);
                    keys.extend(
                        [
                            NudgeDir::Left,
                            NudgeDir::Right,
                            NudgeDir::Up,
                            NudgeDir::Down,
                            NudgeDir::Raise,
                            NudgeDir::Lower,
                        ]
                        .map(Nudge),
                    );
                }
                keys
            }
            _ => Vec::new(),
        }
    }

    pub fn press_touch_key(&mut self, key: TouchKey) {
        match (key, self.tool) {
            (TouchKey::Finish, ToolKind::PenBezier) => {
                self.pen_finish();
            }
            (TouchKey::Cancel, ToolKind::PenBezier) => self.vector_state.pen = Default::default(),
            (TouchKey::Finish, _) => self.freehand_accept(),
            (TouchKey::Cancel, ToolKind::Freehand) => self.freehand_reject(),
            (TouchKey::Cancel, _) => self.cancel_pending_points(),
            (TouchKey::StepBack, _) => {
                self.pen_undo_node();
            }
            (TouchKey::DeleteNode, _) => self.node_edit_delete_selected(),
            (TouchKey::Nudge(dir), _) => self.nudge_selection(dir),
            (
                TouchKey::Extend
                | TouchKey::SteppedSection
                | TouchKey::FreeAngle
                | TouchKey::LockAngle,
                _,
            ) => {}
        }
    }

    /// Geser 1 mm: entitas sketsa saat menyketsa, selain itu body terpilih.
    pub fn nudge_selection(&mut self, dir: NudgeDir) {
        let delta = nudge_delta(dir);
        if !self.is_sketching {
            self.translate_selected_body(delta);
            return;
        }
        let Some(ids) = self.nudge_target_ids() else { return };
        // Tekanan berulang digabung ke satu langkah undo.
        let (tag, key) = ducad_sketch::commands::nudge_coalesce_key(&ids);
        let delta = DVec2::new(delta.x.into(), delta.y.into());
        self.execute_sketch_command(Box::new(
            TranslateEntities::new("Geser Sketch (Panah)", ids, delta).with_coalesce_key(tag, key),
        ));
    }

    /// Strip di atas `bottom`; mengembalikan tepi atas tumpukan yang baru.
    pub fn show_touch_keys(&mut self, ctx: &egui::Context, center_x: f32, bottom: f32, max_width: f32) -> f32 {
        let keys = if self.layout.large_targets() { self.touch_keys() } else { Vec::new() };
        ducad_ui::release_hidden(ctx, &keys);
        if keys.is_empty() {
            return bottom;
        }
        let strip = egui::Area::new(egui::Id::unique("ducad-touch-keys"))
            .enabled(self.chrome_enabled())
            .fixed_pos(egui::pos2(center_x, bottom))
            .pivot(egui::Align2::CENTER_BOTTOM)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| ducad_ui::show_touch_keys(ui, &keys, max_width));
        if let Some(key) = strip.inner {
            self.press_touch_key(key);
        }
        strip.response.rect.min.y - 8.0
    }
}

pub(crate) fn arrow_key_pressed(ctx: &egui::Context) -> Option<NudgeDir> {
    ctx.input(|i| {
        [
            (egui::Key::ArrowLeft, NudgeDir::Left),
            (egui::Key::ArrowRight, NudgeDir::Right),
            (egui::Key::ArrowUp, NudgeDir::Up),
            (egui::Key::ArrowDown, NudgeDir::Down),
        ]
        .into_iter()
        .find_map(|(key, dir)| i.key_pressed(key).then_some(dir))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_rig::Rig;
    use crate::vector::input::{VectorMods, VectorPointer};
    use ducad_ui::StickyKeys;

    const IPAD: egui::Rect =
        egui::Rect { min: egui::Pos2::ZERO, max: egui::pos2(834.0, 1194.0) };

    fn vector_app(tool: ToolKind) -> DuCADApp {
        let mut app = DuCADApp::new_for_test();
        app.set_sketch_plane_by_index(0);
        app.set_app_mode(crate::mode::AppMode::Vector);
        app.set_tool(tool);
        app
    }

    fn pen_click(app: &mut DuCADApp, p: DVec2) {
        let mods = VectorMods { shift: false, alt: false };
        app.pen_pointer(VectorPointer::Down(p), mods, 0.5);
        app.pen_pointer(VectorPointer::Up(p), mods, 0.5);
    }

    #[test]
    fn pen_path_can_be_finished_stepped_back_and_discarded() {
        let mut app = vector_app(ToolKind::PenBezier);
        assert!(app.touch_keys().is_empty());
        for x in [0.0, 10.0, 20.0] {
            pen_click(&mut app, DVec2::new(x, 0.0));
        }
        assert!(app.touch_keys().starts_with(&[TouchKey::Finish, TouchKey::StepBack]));
        app.press_touch_key(TouchKey::StepBack);
        app.press_touch_key(TouchKey::Finish);
        assert_eq!(app.sketch().entities.len(), 1);

        pen_click(&mut app, DVec2::ZERO);
        pen_click(&mut app, DVec2::new(0.0, 9.0));
        app.press_touch_key(TouchKey::Cancel);
        assert_eq!(app.sketch().entities.len(), 1, "jalur dibuang, bukan disimpan");
        assert!(app.touch_keys().is_empty());
    }

    #[test]
    fn a_half_drawn_shape_can_be_cancelled() {
        for tool in [ToolKind::Polygon, ToolKind::Slot, ToolKind::Rectangle, ToolKind::Arc] {
            let mut app = DuCADApp::new_for_test();
            app.set_sketch_plane_by_index(0);
            app.set_tool(tool);
            app.pending_points.push(DVec2::ZERO);
            assert_eq!(app.touch_keys(), [TouchKey::Cancel], "{tool:?}");
            app.press_touch_key(TouchKey::Cancel);
            assert!(app.pending_points.is_empty());
            assert_eq!(app.tool, tool, "tool tetap aktif");
        }
    }

    fn rig_with_box() -> (Rig, ducad_core::BodyId) {
        let mut app = DuCADApp::new_for_test();
        let kind = ducad_ui::PrimitiveKind::Box;
        app.create_primitive(kind, [10.0, 10.0, 10.0], [0.0; 3], true);
        let id = app.model.geometry.iter().map(|(b, _)| b).next().unwrap();
        app.is_sketching = false;
        app.set_tool(ToolKind::Select);
        app.selected_bodies.insert(id);
        (Rig::with_screen(app, IPAD), id)
    }

    #[test]
    fn nudge_moves_the_selected_body_one_millimetre() {
        let (mut rig, id) = rig_with_box();
        let before = rig.app.body_bbox_center(id).unwrap();
        rig.app.press_touch_key(TouchKey::Nudge(NudgeDir::Raise));
        let after = rig.app.body_bbox_center(id).unwrap();
        assert!((after - before - glam::DVec3::Z).length() < 1e-6, "{before} -> {after}");
    }

    #[test]
    fn multi_select_is_switched_on_by_tapping_and_released_with_the_selection() {
        let (mut rig, _) = rig_with_box();
        rig.settle();
        let strip = rig.area("ducad-touch-keys");
        rig.click(egui::pos2(strip.left() + 40.0, strip.center().y));
        assert!(StickyKeys::of(&rig.ctx).extend);
        assert!(ducad_ui::extend_held(&rig.ctx));

        rig.app.selected_bodies.clear();
        rig.settle();
        assert_eq!(StickyKeys::of(&rig.ctx), StickyKeys::default());
    }

    #[test]
    fn the_strip_is_hidden_on_desktop() {
        let (rig, _) = rig_with_box();
        let desktop = Rig::new(rig.app);
        assert!(desktop.ctx.memory(|m| m.area_rect(egui::Id::unique("ducad-touch-keys"))).is_none());
    }

    /// Tool yang punya pintasan huruf harus juga ada di palet. Pen, Node Edit,
    /// dan Pipet hanya ada di mode Vektor, yang toolbarnya memuat ketiganya.
    #[test]
    fn every_tool_with_a_letter_shortcut_is_in_the_palette() {
        use crate::types::PaletteAction;
        let app = DuCADApp::new_for_test();
        let actions = app.palette_actions();
        for tool in [
            ToolKind::Line,
            ToolKind::Rectangle,
            ToolKind::Circle,
            ToolKind::Ellipse,
            ToolKind::Extend,
            ToolKind::Polygon,
            ToolKind::Arc,
            ToolKind::Offset,
            ToolKind::Mirror,
            ToolKind::Trim,
        ] {
            assert!(
                actions.iter().any(|(_, _, a)| matches!(a, PaletteAction::SetTool(t) if *t == tool)),
                "{tool:?} hanya bisa lewat keyboard"
            );
        }
    }
}
