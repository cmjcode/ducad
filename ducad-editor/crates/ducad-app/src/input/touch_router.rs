//! Gerbang tunggal untuk sentuhan: semua event `Touch` melewati
//! [`TouchRouter`] di `raw_input_hook` sebelum egui melihatnya.
//!
//! egui-winit menjadikan jari pertama sebagai pointer primer dan tetap
//! begitu walau jari kedua mendarat, sehingga cubit ikut menggambar dan
//! telapak tangan bisa merebut pointer dari Pencil. Router memutuskan:
//!
//! - sentuhan mana yang menjadi pointer (Pencil mengalahkan jari);
//! - jari mana yang dibuang sebagai telapak;
//! - kapan gestur dua jari memiliki kanvas, dan kapan ia hanya ketukan.

use std::collections::BTreeMap;

use ducad_sketch::constraint::PointRef;
use ducad_ui::{TouchDesignConfig, TouchDesignMode};
use eframe::egui;
use glam::DVec2;

use crate::app::DuCADApp;

/// Jari ditolak sebagai telapak selama ini (detik) setelah Pencil diangkat.
const PALM_GRACE_SECS: f64 = 0.5;
const TAP_MAX_SECS: f64 = 0.3;
const TAP_MOVE_TOLERANCE: f32 = 10.0;

/// Bolehkah sentuhan ini menggambar? `pencil_near` = Pencil sedang melayang
/// atau baru saja diangkat.
pub fn touch_may_draw(cfg: &TouchDesignConfig, is_pencil: bool, pencil_near: bool) -> bool {
    match cfg.mode {
        _ if is_pencil => true,
        TouchDesignMode::PencilOnly => false,
        TouchDesignMode::PencilAndFinger => !(cfg.palm_rejection && pencil_near),
        TouchDesignMode::FingerDesign => true,
    }
}

/// Jarak (poin) titik aktif di atas jari saat menggambar di ponsel.
const CURSOR_OFFSET: f32 = 40.0;

/// Titik yang ditunjuk jari. Ketukan tepat di bawah jari; begitu jari
/// digeser, titiknya naik berangsur sampai `offset` di atas jari supaya
/// posisi snap terlihat.
pub fn effective_pointer(start: egui::Pos2, pos: egui::Pos2, offset: f32) -> egui::Pos2 {
    let lift = ((start.distance(pos) - TAP_MOVE_TOLERANCE) / 30.0).clamp(0.0, 1.0);
    pos - egui::vec2(0.0, offset * lift)
}

#[derive(Clone, Copy, Debug)]
struct Contact {
    pencil: bool,
    may_draw: bool,
    on_canvas: bool,
    start: egui::Pos2,
    pos: egui::Pos2,
}

impl Contact {
    fn aim(&self, offset: f32) -> egui::Pos2 {
        if offset > 0.0 && self.on_canvas && self.may_draw && !self.pencil {
            effective_pointer(self.start, self.pos, offset)
        } else {
            self.pos
        }
    }
}

/// Ketukan beberapa jari sekaligus di kanvas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FingerTap {
    pub fingers: usize,
    pub center: egui::Pos2,
}

/// Apa yang harus dilakukan aplikasi setelah event satu frame dirutekan.
#[derive(Debug, Default, PartialEq)]
pub struct Routed {
    /// Pointer baru menekan kanvas: simpan titik pulih.
    pub pressed: bool,
    /// Gestur satu jari yang sedang jalan harus dibatalkan.
    pub cancel: bool,
}

/// Keadaan di luar router yang memengaruhi keputusan.
pub struct RouteInput<'a> {
    pub cfg: &'a TouchDesignConfig,
    pub modifiers: egui::Modifiers,
    pub pencil_hovering: bool,
    pub over_canvas: &'a dyn Fn(egui::Pos2) -> bool,
    /// Geseran titik aktif di atas jari; 0 = mati.
    pub finger_offset: f32,
}

#[derive(Default)]
pub struct TouchRouter {
    contacts: BTreeMap<egui::TouchId, Contact>,
    /// Jari yang dibuang sebagai telapak; event-nya tidak diteruskan.
    rejected: std::collections::BTreeSet<egui::TouchId>,
    primary: Option<egui::TouchId>,
    pencil_lifted_at: Option<f64>,
    multi: bool,
    gesture_start: f64,
    max_fingers: usize,
    still: bool,
    tap_center: egui::Pos2,
    /// Ketukan banyak-jari yang selesai di frame ini.
    pub tap: Option<FingerTap>,
    /// Titik aktif yang sedang digeser dari jari (untuk digambar).
    pub lifted: Option<egui::Pos2>,
    /// Persegi kanvas frame sebelumnya.
    pub canvas: Option<egui::Rect>,
}

impl TouchRouter {
    /// Dua jari atau lebih memiliki kanvas; tetap benar sampai frame
    /// pelepasan jari terakhir supaya pelepasan itu tidak terbaca klik.
    pub fn multi_touch(&self) -> bool {
        self.multi
    }

    /// Semua jari gestur ini mendarat di kanvas, bukan di panel.
    pub fn multi_on_canvas(&self) -> bool {
        self.multi && self.contacts.values().all(|c| c.on_canvas)
    }

    pub fn may_draw(&self, id: egui::TouchId) -> bool {
        self.contacts.get(&id).is_none_or(|c| c.may_draw)
    }

    fn pencil_down(&self) -> bool {
        self.contacts.values().any(|c| c.pencil)
    }

    pub fn route(&mut self, raw: &mut egui::RawInput, cx: &RouteInput<'_>) -> Routed {
        let mut routed = Routed::default();
        self.tap = None;
        if self.contacts.is_empty() {
            self.multi = false;
        }
        let now = raw.time.unwrap_or(0.0);
        let modifiers = cx.modifiers;
        let mut out = Vec::with_capacity(raw.events.len());
        // egui-winit menaruh emulasi pointer tepat setelah `Touch`; router
        // membuat ulang emulasi itu dari sentuhan primer pilihannya sendiri.
        let mut after_touch = false;
        for event in std::mem::take(&mut raw.events) {
            let egui::Event::Touch { device_id, id, phase, pos, force } = event else {
                let emulated = matches!(
                    event,
                    egui::Event::PointerMoved(_)
                        | egui::Event::PointerButton { .. }
                        | egui::Event::PointerGone
                );
                if !(after_touch && emulated) {
                    after_touch = false;
                    out.push(event);
                }
                continue;
            };
            after_touch = true;
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers,
            };
            match phase {
                egui::TouchPhase::Start => {
                    let pencil = crate::platform::force_means_pencil(force);
                    let palm_rejection =
                        cx.cfg.palm_rejection || cx.cfg.mode == TouchDesignMode::PencilOnly;
                    if !pencil && palm_rejection && self.pencil_down() {
                        self.rejected.insert(id);
                        continue;
                    }
                    if pencil && palm_rejection && !self.contacts.is_empty() {
                        // Telapak mendarat lebih dulu: Pencil mengambil alih.
                        for (fid, f) in std::mem::take(&mut self.contacts) {
                            out.push(egui::Event::Touch {
                                device_id,
                                id: fid,
                                phase: egui::TouchPhase::Cancel,
                                pos: f.pos,
                                force: None,
                            });
                            self.rejected.insert(fid);
                        }
                        out.push(egui::Event::PointerGone);
                        self.primary = None;
                        self.multi = false;
                        routed.cancel = true;
                    }
                    let recent = self.pencil_lifted_at.is_some_and(|t| now - t < PALM_GRACE_SECS);
                    let on_canvas = (cx.over_canvas)(pos);
                    let may_draw = touch_may_draw(cx.cfg, pencil, recent || cx.pencil_hovering);
                    // Jari navigasi (Hanya Pencil) tetap menjadi pointer; yang
                    // ditahan hanya kemungkinan telapak di kanvas.
                    let held = on_canvas
                        && !may_draw
                        && (cx.cfg.mode != TouchDesignMode::PencilOnly || recent);
                    if self.contacts.is_empty() {
                        self.gesture_start = now;
                        self.max_fingers = 0;
                        self.still = true;
                    }
                    self.contacts.insert(
                        id,
                        Contact { pencil, may_draw, on_canvas, start: pos, pos },
                    );
                    self.max_fingers = self.max_fingers.max(self.contacts.len());
                    out.push(egui::Event::Touch { device_id, id, phase, pos, force });
                    if self.contacts.len() >= 2 {
                        if !self.multi {
                            self.multi = true;
                            routed.cancel = true;
                        }
                        let n = self.contacts.len() as f32;
                        let sum = self
                            .contacts
                            .values()
                            .fold(egui::Vec2::ZERO, |s, c| s + c.pos.to_vec2());
                        self.tap_center = (sum / n).to_pos2();
                    } else if !held {
                        self.primary = Some(id);
                        routed.pressed |= on_canvas;
                        out.push(egui::Event::PointerMoved(pos));
                        out.push(button(true));
                    }
                }
                egui::TouchPhase::Move => {
                    if self.rejected.contains(&id) {
                        continue;
                    }
                    let mut aim = pos;
                    if let Some(c) = self.contacts.get_mut(&id) {
                        c.pos = pos;
                        self.still &= c.start.distance(pos) <= TAP_MOVE_TOLERANCE;
                        aim = c.aim(cx.finger_offset);
                    }
                    out.push(egui::Event::Touch { device_id, id, phase, pos, force });
                    if self.primary == Some(id) {
                        self.lifted = (aim != pos).then_some(aim);
                        out.push(egui::Event::PointerMoved(aim));
                    }
                }
                egui::TouchPhase::End | egui::TouchPhase::Cancel => {
                    if self.rejected.remove(&id) {
                        continue;
                    }
                    let contact = self.contacts.remove(&id);
                    if contact.is_some_and(|c| c.pencil) {
                        self.pencil_lifted_at = Some(now);
                    }
                    self.still &= phase == egui::TouchPhase::End
                        && contact.is_some_and(|c| c.on_canvas);
                    out.push(egui::Event::Touch { device_id, id, phase, pos, force });
                    if self.primary == Some(id) {
                        self.primary = None;
                        self.lifted = None;
                        if phase == egui::TouchPhase::End {
                            let aim = contact
                                .map_or(pos, |c| Contact { pos, ..c }.aim(cx.finger_offset));
                            out.push(egui::Event::PointerButton {
                                pos: aim,
                                button: egui::PointerButton::Primary,
                                pressed: false,
                                modifiers,
                            });
                        } else {
                            routed.cancel = true;
                        }
                        out.push(egui::Event::PointerGone);
                    }
                    if self.multi
                        && self.contacts.is_empty()
                        && self.still
                        && now - self.gesture_start <= TAP_MAX_SECS
                    {
                        self.tap = Some(FingerTap {
                            fingers: self.max_fingers,
                            center: self.tap_center,
                        });
                    }
                }
            }
        }
        raw.events = out;
        routed
    }
}

/// Masukan kanvas yang belum selesai, direkam saat pointer menekan; dipakai
/// memulihkan keadaan bila tekanan itu ternyata awal gestur dua jari.
#[derive(Clone, Default)]
pub struct InputCheckpoint {
    pending_points: Vec<DVec2>,
    pending_point_refs: Vec<PointRef>,
    line_chain_start: Option<DVec2>,
    line_chain_segments: u32,
    pen: crate::vector::PenState,
    ink_stamp: Option<u64>,
    gizmo: Option<(f64, bool)>,
    face_gizmo: Option<(f64, bool)>,
}

impl DuCADApp {
    /// Rutekan sentuhan frame ini; dipanggil dari `raw_input_hook`.
    pub fn route_touches(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let canvas = self.mobile.touches.canvas;
        let over_canvas = |pos: egui::Pos2| {
            canvas.is_some_and(|r| r.contains(pos))
                && ctx.layer_id_at(pos).is_none_or(|l| l.order == egui::Order::Background)
        };
        let drags_points = self.is_sketching && Self::drag_creates_points(self.tool);
        let lift = self.layout.is_phone_sized() && self.touch_config.offset_cursor && drags_points;
        let cx = RouteInput {
            finger_offset: if lift { CURSOR_OFFSET } else { 0.0 },
            cfg: &self.touch_config,
            modifiers: ctx.input(|i| i.modifiers),
            pencil_hovering: self.mobile.pencil_hover.is_some(),
            over_canvas: &over_canvas,
        };
        let routed = self.mobile.touches.route(raw, &cx);
        if routed.cancel {
            self.cancel_in_progress_input();
            ctx.stop_dragging();
        }
        if routed.pressed {
            self.mobile.checkpoint = Some(self.input_checkpoint());
        }
    }

    fn input_checkpoint(&self) -> InputCheckpoint {
        InputCheckpoint {
            pending_points: self.pending_points.clone(),
            pending_point_refs: self.pending_point_refs.clone(),
            line_chain_start: self.line_chain_start,
            line_chain_segments: self.line_chain_segments,
            pen: self.vector_state.pen.clone(),
            ink_stamp: self.ink_undo.top_undo_stamp(),
            gizmo: self.extruding_from_gizmo.then_some((self.gizmo_distance, self.gizmo_staged)),
            face_gizmo: self
                .extruding_face_from_gizmo
                .then_some((self.face_gizmo_distance, self.face_gizmo_staged)),
        }
    }

    /// Batalkan gestur satu jari yang sedang berjalan dan kembali ke keadaan
    /// saat pointer menekan, tanpa meninggalkan geometri atau entri undo.
    pub fn cancel_in_progress_input(&mut self) {
        self.drag_create_active = false;
        self.drag_dwell = None;
        self.selection_box = None;
        self.canvas_press = None;
        self.canvas_tap = false;
        self.canvas_short_drag_ended = false;
        self.freehand.stroke.clear();
        self.freehand.pressure.clear();
        self.vector_state.drag = None;
        if let Some(id) = self.ink_state.active_touch_id {
            self.handle_ink_touch(egui::TouchPhase::Cancel, glam::Vec2::ZERO, None, id);
        }
        let Some(cp) = self.mobile.checkpoint.take() else {
            return;
        };
        self.pending_points = cp.pending_points;
        self.pending_point_refs = cp.pending_point_refs;
        self.line_chain_start = cp.line_chain_start;
        self.line_chain_segments = cp.line_chain_segments;
        self.vector_state.pen = cp.pen;
        // Geser/pindah tinta menulis perintah selagi diseret.
        while self.ink_undo.top_undo_stamp() > cp.ink_stamp {
            self.undo_active_ink();
        }
        match cp.gizmo {
            Some((distance, staged)) => {
                self.gizmo_distance = distance;
                self.gizmo_staged = staged;
                self.gizmo_dimension_editing = staged;
            }
            None if self.extruding_from_gizmo => self.cancel_gizmo_extrusion(),
            None => {}
        }
        match cp.face_gizmo {
            Some((distance, staged)) => {
                self.face_gizmo_distance = distance;
                self.face_gizmo_staged = staged;
                self.face_gizmo_dimension_editing = staged;
            }
            None if self.extruding_face_from_gizmo => self.cancel_face_gizmo_extrusion(),
            None => {}
        }
    }

    /// Ketuk dua jari = urungkan, tiga jari = ulangi. Ketukan dua jari di
    /// bidang sketsa lain sudah dipakai untuk mengaktifkan bidang itu dan
    /// didahulukan (`handle_plane_activation`).
    pub(crate) fn handle_finger_tap(&mut self) {
        let Some(tap) = self.mobile.touches.tap.take() else {
            return;
        };
        if self.ui_lock() != crate::ui_lock::UiLock::None {
            return;
        }
        match tap.fingers {
            2 => self.undo(),
            3 => self.redo(),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_rig::Rig;
    use crate::types::ToolKind;
    use egui::{pos2, Pos2, TouchPhase};

    /// Event persis seperti kiriman egui-winit: `Touch` diikuti emulasi
    /// pointer bila sentuhan itu yang pertama.
    fn touch(id: u64, phase: TouchPhase, pos: Pos2, force: Option<f32>, primary: bool) -> Vec<egui::Event> {
        let mut ev = vec![egui::Event::Touch {
            device_id: egui::TouchDeviceId(0),
            id: egui::TouchId(id),
            phase,
            pos,
            force,
        }];
        if primary {
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            match phase {
                TouchPhase::Start => ev.extend([egui::Event::PointerMoved(pos), button(true)]),
                TouchPhase::Move => ev.push(egui::Event::PointerMoved(pos)),
                TouchPhase::End => ev.extend([button(false), egui::Event::PointerGone]),
                TouchPhase::Cancel => ev.push(egui::Event::PointerGone),
            }
        }
        ev
    }

    fn sketch_rig(tool: ToolKind) -> Rig {
        let mut app = DuCADApp::new_for_test();
        app.set_sketch_plane_by_index(0);
        app.set_tool(tool);
        let mut rig = Rig::new(app);
        assert_eq!(rig.app.tool, tool);
        rig.dt = 0.02;
        rig
    }

    /// Dua jari mendarat berurutan, menjauh `factor` kali, lalu lepas.
    fn pinch(rig: &mut Rig, lead_drag: f32, factor: f32) {
        let c = rig.screen.center();
        let d = 100.0;
        let a = pos2(c.x - d, c.y);
        rig.step(touch(1, TouchPhase::Start, pos2(a.x, a.y + lead_drag), None, true));
        rig.step(touch(1, TouchPhase::Move, a, None, true));
        rig.step(touch(2, TouchPhase::Start, pos2(c.x + d, c.y), None, false));
        rig.step(vec![]);
        let mut ev = touch(1, TouchPhase::Move, pos2(c.x - d * factor, c.y), None, true);
        ev.extend(touch(2, TouchPhase::Move, pos2(c.x + d * factor, c.y), None, false));
        rig.step(ev);
        rig.step(vec![]);
        rig.step(touch(1, TouchPhase::End, pos2(c.x - d * factor, c.y), None, true));
        rig.step(touch(2, TouchPhase::End, pos2(c.x + d * factor, c.y), None, false));
        rig.step(vec![]);
    }

    #[test]
    fn pinch_zooms_the_camera_exactly_once() {
        let mut rig = sketch_rig(ToolKind::Line);
        let mut expected = rig.app.camera.clone();
        expected.zoom_at(1.2, glam::Vec2::ZERO, 1.0);
        let before = rig.app.camera.distance;
        pinch(&mut rig, 0.0, 1.2);
        let (got, want) = (rig.app.camera.distance, expected.distance);
        assert!((got - before).abs() > 1e-3, "cubit tidak sampai ke kamera");
        assert!((got - want).abs() / want < 1e-3, "{got} bukan {want}");
    }

    #[test]
    fn pinching_with_a_drawing_tool_never_draws() {
        for tool in [
            ToolKind::Line,
            ToolKind::Rectangle,
            ToolKind::Circle,
            ToolKind::Spline,
            ToolKind::Point,
            ToolKind::Freehand,
            ToolKind::PenBezier,
        ] {
            let mut rig = sketch_rig(tool);
            for _ in 0..10 {
                pinch(&mut rig, 60.0, 1.1);
            }
            assert_eq!(rig.app.sketch().entities.len(), 0, "{tool:?}");
            assert!(rig.app.pending_points.is_empty(), "{tool:?} menyisakan titik");
            assert!(!rig.app.can_undo(), "{tool:?} meninggalkan entri undo");
        }
    }

    #[test]
    fn pinch_keeps_a_line_chain_that_was_already_started() {
        let mut rig = sketch_rig(ToolKind::Line);
        let c = rig.screen.center();
        rig.step(touch(9, TouchPhase::Start, c, None, true));
        rig.step(touch(9, TouchPhase::End, c, None, true));
        rig.step(vec![]);
        assert_eq!(rig.app.pending_points.len(), 1, "ketukan menaruh titik pertama");
        let kept = rig.app.pending_points.clone();
        rig.time += 1.0;
        pinch(&mut rig, 60.0, 1.3);
        assert_eq!(rig.app.pending_points, kept);
    }

    #[test]
    fn pinch_discards_the_ink_stroke_of_the_first_finger() {
        let mut rig = sketch_rig(ToolKind::Select);
        rig.app.app_mode = crate::mode::AppMode::Ink;
        rig.settle();
        pinch(&mut rig, 60.0, 1.2);
        assert!(rig.app.ink.strokes.is_empty());
        assert!(!rig.app.can_undo());
    }

    #[test]
    fn pencil_takes_over_from_a_resting_palm() {
        let mut rig = sketch_rig(ToolKind::Line);
        let c = rig.screen.center();
        let palm = pos2(c.x + 200.0, c.y + 200.0);
        // Telapak lebih dulu dan menjadi pointer versi egui-winit.
        rig.step(touch(1, TouchPhase::Start, palm, None, true));
        rig.step(touch(1, TouchPhase::Move, palm + egui::vec2(9.0, 9.0), None, true));
        // Pencil bertekanan nol pada awal kontak tetap dikenali.
        rig.step(touch(2, TouchPhase::Start, c, Some(0.0), false));
        for i in 1..=6 {
            rig.step(touch(2, TouchPhase::Move, c + egui::vec2(i as f32 * 20.0, 0.0), Some(0.3), false));
        }
        rig.step(touch(2, TouchPhase::End, c + egui::vec2(120.0, 0.0), Some(0.0), false));
        rig.step(vec![]);
        assert_eq!(rig.app.sketch().entities.len(), 1, "Pencil menggambar satu garis");
        rig.step(touch(1, TouchPhase::End, palm, None, true));
        rig.step(vec![]);
        assert_eq!(rig.app.sketch().entities.len(), 1, "telapak tidak menambah apa pun");
    }

    #[test]
    fn zero_force_pencil_start_still_inks_in_pencil_only_mode() {
        let mut rig = sketch_rig(ToolKind::Select);
        rig.app.app_mode = crate::mode::AppMode::Ink;
        rig.app.touch_config.set_mode(TouchDesignMode::PencilOnly);
        rig.settle();
        let c = rig.screen.center();
        rig.step(touch(1, TouchPhase::Start, c, Some(0.0), true));
        for i in 1..=5 {
            rig.step(touch(1, TouchPhase::Move, c + egui::vec2(i as f32 * 15.0, 0.0), Some(0.4), true));
        }
        rig.step(touch(1, TouchPhase::End, c + egui::vec2(75.0, 0.0), Some(0.0), true));
        assert_eq!(rig.app.ink.strokes.len(), 1);
    }

    #[test]
    fn finger_right_after_the_pencil_is_a_palm() {
        let mut rig = sketch_rig(ToolKind::Point);
        let c = rig.screen.center();
        rig.step(touch(1, TouchPhase::Start, c, Some(0.2), true));
        rig.step(touch(1, TouchPhase::End, c, Some(0.0), true));
        rig.step(vec![]);
        assert_eq!(rig.app.sketch().entities.len(), 1);
        let p = c + egui::vec2(150.0, 90.0);
        rig.step(touch(2, TouchPhase::Start, p, None, true));
        rig.step(touch(2, TouchPhase::End, p, None, true));
        rig.step(vec![]);
        assert_eq!(rig.app.sketch().entities.len(), 1, "telapak 40 ms setelah Pencil");
        rig.time += 1.0;
        rig.step(touch(3, TouchPhase::Start, p, None, true));
        rig.step(touch(3, TouchPhase::End, p, None, true));
        rig.step(vec![]);
        assert_eq!(rig.app.sketch().entities.len(), 2, "jari menggambar lagi sesudahnya");
    }

    #[test]
    fn multi_finger_taps_undo_and_redo() {
        let mut rig = sketch_rig(ToolKind::Point);
        let c = rig.screen.center();
        rig.click(c);
        assert_eq!(rig.app.sketch().entities.len(), 1);
        let tap = |rig: &mut Rig, n: u64| {
            rig.time += 1.0;
            let at = |i: u64| c + egui::vec2(100.0 + 40.0 * i as f32, 60.0);
            for i in 0..n {
                rig.step(touch(i, TouchPhase::Start, at(i), None, i == 0));
            }
            for i in 0..n {
                rig.step(touch(i, TouchPhase::End, at(i), None, i == 0));
            }
            rig.step(vec![]);
        };
        tap(&mut rig, 2);
        assert_eq!(rig.app.sketch().entities.len(), 0, "dua jari = urungkan");
        tap(&mut rig, 3);
        assert_eq!(rig.app.sketch().entities.len(), 1, "tiga jari = ulangi");
    }

    #[test]
    fn a_dragged_point_ends_above_the_finger_on_phones_only() {
        for (w, h, lift) in [(393.0, 852.0, CURSOR_OFFSET), (834.0, 1194.0, 0.0)] {
            let mut app = DuCADApp::new_for_test();
            app.set_sketch_plane_by_index(0);
            app.set_tool(ToolKind::Line);
            let screen = egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(w, h));
            let mut rig = Rig::with_screen(app, screen);
            rig.dt = 0.02;
            let a = pos2(120.0, 520.0);
            rig.step(touch(1, TouchPhase::Start, a, None, true));
            for i in 1..=8 {
                rig.step(touch(1, TouchPhase::Move, a + egui::vec2(15.0 * i as f32, 0.0), None, true));
            }
            let finger = pos2(240.0, 520.0);
            let aim = finger - egui::vec2(0.0, lift);
            assert_eq!(rig.app.mobile.touches.lifted, (lift > 0.0).then_some(aim));
            assert_eq!(rig.ctx.input(|i| i.pointer.latest_pos()), Some(aim));
            rig.step(touch(1, TouchPhase::End, finger, None, true));
            rig.step(vec![]);
            assert_eq!(rig.app.sketch().entities.len(), 1, "garis jadi di {w}x{h}");
            assert!(rig.app.mobile.touches.lifted.is_none());
        }
        assert_eq!(effective_pointer(pos2(0.0, 0.0), pos2(5.0, 0.0), 40.0), pos2(5.0, 0.0));
    }

    #[test]
    fn who_may_draw() {
        let mut cfg = TouchDesignConfig::default();
        for (mode, palm, pencil, near, want) in [
            (TouchDesignMode::PencilOnly, true, true, false, true),
            (TouchDesignMode::PencilOnly, true, false, false, false),
            (TouchDesignMode::PencilAndFinger, true, false, false, true),
            (TouchDesignMode::PencilAndFinger, true, false, true, false),
            (TouchDesignMode::PencilAndFinger, false, false, true, true),
            (TouchDesignMode::PencilAndFinger, true, true, true, true),
            (TouchDesignMode::FingerDesign, true, false, true, true),
        ] {
            cfg.mode = mode;
            cfg.palm_rejection = palm;
            assert_eq!(touch_may_draw(&cfg, pencil, near), want, "{mode:?} {palm} {pencil} {near}");
        }
    }
}
