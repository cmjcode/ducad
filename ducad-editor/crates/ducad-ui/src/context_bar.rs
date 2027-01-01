//! Floating Contextual Action Bar bergaya Shapr3D dengan Material Icons.
//!
//! Menampilkan bar aksi mengambang adaptif di dekat objek/di kanvas hanya ketika
//! pengguna memilih elemen geometri (sketch entity 2D, face 3D, atau body 3D).
//! Menggantikan radial menu acak dengan aksi kontekstual yang presisi.

use ducad_i18n::t;
use egui_icons::icons;
use egui::{Button, RichText, Ui, Vec2};
use egui_icons::icons::{
    ICON_ADJUST, ICON_ARCHITECTURE, ICON_ARROWS_OUTWARD, ICON_CALL_MERGE, ICON_CATEGORY,
    ICON_CLOSE, ICON_CONTENT_CUT, ICON_DELETE, ICON_DRIVE_FILE_RENAME_OUTLINE, ICON_EDIT,
    ICON_FLIP, ICON_GRID_VIEW, ICON_OPEN_IN_FULL, ICON_REFRESH, ICON_ROUTE, ICON_STRAIGHTEN,
    ICON_WARNING,
};
use crate::constraint_strip::{ConstraintAction, ConstraintStrip};
use crate::theme::{pill_frame, ACCENT_BLUE, ACCENT_ORANGE, TEXT_PRIMARY, TEXT_SECONDARY};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextAction {
    Extrude,
    Offset,
    Mirror,
    Trim,
    Extend,
    Pattern,
    Revolve,
    Sweep,
    Helix,
    Shell,
    Rib,
    DraftAngle,
    SplitBody,
    SplitFace,
    /// Paritas 2.1/2.2: direct editing face.
    OffsetFace,
    DeleteFace,
    Boolean,
    Fillet,
    SketchOnFace,
    HoleWizard,
    OffsetPlane,
    Delete,
    ClearSelection,
    Rename,
    MateConcentric,
    MateCoincident,
    MateDistance,
    MateAngle,
    OpenAssemblyTree,
    CheckClash,
    VectorUnion,
    VectorDifference,
    VectorIntersection,
    VectorXor,
    BringToFront,
    SendToBack,
    BringForward,
    SendBackward,
    Group,
    Ungroup,
    // Align/Distribute/Transform presisi Mode Vektor (M2.5).
    AlignLeft,
    AlignCenterHorizontal,
    AlignRight,
    AlignTop,
    AlignCenterVertical,
    AlignBottom,
    DistributeHorizontal,
    DistributeVertical,
    TransformPrecise,
    /// Cermin body 3D terhadap bidang (Paritas 0.2).
    MirrorBody,
    /// Putar body 3D mengelilingi sumbu (Paritas 0.3).
    RotateBody,
    /// Constraint sketsa dari baris constraint di bawah aksi pemodelan.
    Constraint(ConstraintAction),
}

/// State kontrol ekstrusi vektor pada contextual action bar (M3.4).
#[derive(Debug, Clone)]
pub struct VectorExtrudeBarState {
    pub depth_input: String,
    pub per_object: bool,
    pub material_from_style: bool,
    pub outline_only: bool,
}

impl Default for VectorExtrudeBarState {
    fn default() -> Self {
        Self {
            depth_input: "10.0".to_string(),
            per_object: false,
            material_from_style: true,
            outline_only: false,
        }
    }
}

#[derive(Default)]
pub struct ContextActionBar;

impl ContextActionBar {
    pub fn new() -> Self {
        Self
    }

    /// Render contextual action bar untuk seleksi vektor 2D dengan kontrol ekstrusi inline (M3.4).
    pub fn show_vector_selection(
        ui: &mut Ui,
        selected_count: usize,
        has_closed_profile: bool,
        state: &mut VectorExtrudeBarState,
        icon_size: f32,
    ) -> Option<ContextAction> {
        let mut action = None;
        let icon_sz = icon_size.clamp(12.0, 18.0);

        pill_frame().show(ui, |ui| {
            ui.spacing_mut().interact_size.y = crate::layout::touch_target(ui.ctx());
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 0.0);
            ui.horizontal(|ui| {
                // Header ringkas info seleksi
                ui.label(
                    RichText::new(format!("{} terpilih", selected_count))
                        .size(11.0)
                        .strong()
                        .color(ACCENT_BLUE),
                );

                ui.add_space(4.0);
                ui.separator();
                ui.add_space(2.0);

                if has_closed_profile {
                    // Tombol Ekstrusi Vektor
                    if context_action_btn(
                        ui,
                        ICON_OPEN_IN_FULL.codepoint,
                        "Ekstrusi",
                        ACCENT_BLUE,
                        icon_sz,
                        "Ekstrusi vektor terpilih ke 3D (Enter)",
                    )
                    .clicked()
                    {
                        action = Some(ContextAction::Extrude);
                    }

                    // Ketik tebal (mm) langsung
                    let depth_edit = ui.add_sized(
                        Vec2::new(46.0, 20.0),
                        egui::TextEdit::singleline(&mut state.depth_input),
                    );
                    if depth_edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        action = Some(ContextAction::Extrude);
                    }
                    ui.label(RichText::new("mm").size(10.5).color(TEXT_SECONDARY));

                    // Toggle "Per objek"
                    ui.checkbox(&mut state.per_object, RichText::new("Per objek").size(10.5))
                        .on_hover_text("Buat body terpisah untuk tiap path tertutup");

                    // Toggle "Warna dari fill" (default on)
                    ui.checkbox(&mut state.material_from_style, RichText::new("Warna fill").size(10.5))
                        .on_hover_text("Gunakan warna fill vektor sebagai warna material solid 3D");

                    // Toggle "Outline saja"
                    ui.checkbox(&mut state.outline_only, RichText::new("Outline saja").size(10.5))
                        .on_hover_text("Hanya ekstrusi garis luar (stroke) kurva");

                    // Global enter bila ada fokus
                    if ui.is_enabled() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && action.is_none() {
                        action = Some(ContextAction::Extrude);
                    }

                    ui.add_space(2.0);
                    ui.separator();
                    ui.add_space(2.0);
                }

                // 1. Offset
                if context_action_btn(ui, ICON_OPEN_IN_FULL.codepoint, "Offset", TEXT_PRIMARY, icon_sz, "Offset kurva / kontur terpilih (O)").clicked() {
                    action = Some(ContextAction::Offset);
                }

                // 3. Mirror
                if context_action_btn(ui, ICON_FLIP.codepoint, "Mirror", TEXT_PRIMARY, icon_sz, "Cerminkan elemen terpilih terhadap garis sumbu (M)").clicked() {
                    action = Some(ContextAction::Mirror);
                }

                // 4. Trim
                if context_action_btn(ui, ICON_CONTENT_CUT.codepoint, "Trim", TEXT_PRIMARY, icon_sz, "Pangkas segmen garis yang bersilangan (T)").clicked() {
                    action = Some(ContextAction::Trim);
                }

                if selected_count >= 2 {
                    ui.add_space(2.0);
                    ui.separator();
                    ui.add_space(2.0);

                    // Operasi Boolean Vektor (Shape Builder M2.4)
                    if context_action_btn(ui, ICON_CALL_MERGE.codepoint, "Gabung", TEXT_PRIMARY, icon_sz, "Gabungkan path terpilih (Union)").clicked() {
                        action = Some(ContextAction::VectorUnion);
                    }
                    if context_action_btn(ui, ICON_CONTENT_CUT.codepoint, "Potong", TEXT_PRIMARY, icon_sz, "Potong path bawah dengan path atas (Difference)").clicked() {
                        action = Some(ContextAction::VectorDifference);
                    }
                    if context_action_btn(ui, ICON_CATEGORY.codepoint, "Iris", TEXT_PRIMARY, icon_sz, "Irisan path terpilih (Intersection)").clicked() {
                        action = Some(ContextAction::VectorIntersection);
                    }
                    if context_action_btn(ui, ICON_FLIP.codepoint, "Kecualikan", TEXT_PRIMARY, icon_sz, "Kecualikan area tumpang tindih (Xor)").clicked() {
                        action = Some(ContextAction::VectorXor);
                    }
                }

                if selected_count >= 2 {
                    ui.add_space(2.0);
                    ui.separator();
                    ui.add_space(2.0);

                    // Align (M2.5) — acuan: kotak batas seleksi.
                    let aligns = [
                        (icons::ICON_ALIGN_HORIZONTAL_LEFT.codepoint, "Rata kiri", ContextAction::AlignLeft),
                        (icons::ICON_ALIGN_HORIZONTAL_CENTER.codepoint, "Rata tengah horizontal", ContextAction::AlignCenterHorizontal),
                        (icons::ICON_ALIGN_HORIZONTAL_RIGHT.codepoint, "Rata kanan", ContextAction::AlignRight),
                        (icons::ICON_ALIGN_VERTICAL_TOP.codepoint, "Rata atas", ContextAction::AlignTop),
                        (icons::ICON_ALIGN_VERTICAL_CENTER.codepoint, "Rata tengah vertikal", ContextAction::AlignCenterVertical),
                        (icons::ICON_ALIGN_VERTICAL_BOTTOM.codepoint, "Rata bawah", ContextAction::AlignBottom),
                    ];
                    for (icon, tip, act) in aligns {
                        if context_action_btn(ui, icon, "", TEXT_PRIMARY, icon_sz, tip).clicked() {
                            action = Some(act);
                        }
                    }
                    if selected_count >= 3 {
                        if context_action_btn(ui, icons::ICON_ALIGN_HORIZONTAL_DISTRIBUTE.codepoint, "", TEXT_PRIMARY, icon_sz, "Sebar merata horizontal (pusat)").clicked() {
                            action = Some(ContextAction::DistributeHorizontal);
                        }
                        if context_action_btn(ui, icons::ICON_ALIGN_VERTICAL_DISTRIBUTE.codepoint, "", TEXT_PRIMARY, icon_sz, "Sebar merata vertikal (pusat)").clicked() {
                            action = Some(ContextAction::DistributeVertical);
                        }
                    }
                }

                // Urutan tumpukan dan grup; tanpa ini hanya ada di ⌘[ ⌘] ⌘G.
                let mut arrange = vec![
                    (icons::ICON_FLIP_TO_FRONT.codepoint, t!("ctx-bring-forward"), ContextAction::BringForward),
                    (icons::ICON_FLIP_TO_BACK.codepoint, t!("ctx-send-backward"), ContextAction::SendBackward),
                ];
                if selected_count >= 2 {
                    arrange.push((icons::ICON_GROUP_WORK.codepoint, t!("ctx-group"), ContextAction::Group));
                }
                arrange.push((icons::ICON_WORKSPACES.codepoint, t!("ctx-ungroup"), ContextAction::Ungroup));
                for (icon, tip, act) in arrange {
                    if context_action_btn(ui, icon, "", TEXT_PRIMARY, icon_sz, &tip).clicked() {
                        action = Some(act);
                    }
                }

                // Transform presisi (posisi, ukuran, rotasi dalam mm/derajat).
                if context_action_btn(ui, icons::ICON_TRANSFORM.codepoint, "Transform", TEXT_PRIMARY, icon_sz, "Transformasi presisi: X/Y, lebar/tinggi, rotasi").clicked() {
                    action = Some(ContextAction::TransformPrecise);
                }

                ui.add_space(2.0);
                ui.separator();
                ui.add_space(2.0);

                // Rename
                if context_action_btn(ui, ICON_DRIVE_FILE_RENAME_OUTLINE.codepoint, "Nama", ACCENT_BLUE, icon_sz, "Beri nama / kelompokkan entitas terpilih").clicked() {
                    action = Some(ContextAction::Rename);
                }

                // Delete
                if context_action_btn(ui, ICON_DELETE.codepoint, "Hapus", egui::Color32::from_rgb(255, 110, 110), icon_sz, "Hapus elemen terpilih (Delete)").clicked() {
                    action = Some(ContextAction::Delete);
                }

                // Clear Selection
                if context_action_btn(ui, ICON_CLOSE.codepoint, "", TEXT_SECONDARY, icon_sz, "Batalkan Seleksi (Esc)").clicked() {
                    action = Some(ContextAction::ClearSelection);
                }
            });
        });

        action
    }

    /// Render contextual action bar untuk seleksi 2D (Sketch Entities).
    ///
    /// Baris 1: aksi pemodelan; dibungkus (wrap) bila melebihi `max_width`
    /// supaya tidak menumpuk di layar kecil. Baris 2: constraint yang berlaku
    /// untuk seleksi (`constraints`, hanya yang valid) — selalu tampil bila
    /// ada, tidak pernah lebih lebar dari baris 1.
    pub fn show_sketch_selection(
        ui: &mut Ui,
        selected_count: usize,
        has_closed_profile: bool,
        constraints: &[ConstraintAction],
        icon_size: f32,
        max_width: f32,
    ) -> Option<ContextAction> {
        let mut action = None;
        let icon_sz = icon_size.clamp(12.0, 18.0);

        // `horizontal_wrapped` selalu memakan seluruh lebar yang tersedia, jadi
        // ia hanya dipakai bila lebar alami baris (diukur frame sebelumnya)
        // memang melebihi `max_width`; selain itu pil tetap sekecil isinya.
        let max_width = max_width.max(160.0);
        // Kunci ukuran ke komposisi baris: bila tombol berubah (Ekstrusi,
        // grup boolean ≥2), lebar diukur ulang dalam mode tak-membungkus.
        let width_id = ui
            .scope_id()
            .with("sketch-context-row-width")
            .with((has_closed_profile, selected_count >= 2, icon_sz as i32));
        let natural_width: f32 = ui.ctx().data(|d| d.get_temp(width_id)).unwrap_or(0.0);
        let phone = crate::ChromeLayout::of(ui.ctx()).is_phone_sized();
        // Di ponsel satu baris yang digulir (`phone_row`), bukan dibungkus.
        let wrap = !phone && natural_width > max_width;

        pill_frame().show(ui, |ui| {
            if wrap {
                ui.set_max_width(max_width);
            }
            ui.spacing_mut().interact_size.y = crate::layout::touch_target(ui.ctx());
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
            let row = |ui: &mut Ui| {
                // Header ringkas info seleksi
                ui.label(
                    RichText::new(format!("{} terpilih", selected_count))
                        .size(11.0)
                        .strong()
                        .color(ACCENT_BLUE),
                );

                ui.add_space(4.0);
                ui.separator();
                ui.add_space(2.0);

                if has_closed_profile {
                    // Tombol Ekstrusi
                    if context_action_btn(
                        ui,
                        ICON_OPEN_IN_FULL.codepoint,
                        "Ekstrusi",
                        ACCENT_BLUE,
                        icon_sz,
                        "Ekstrusi profil tertutup menjadi solid 3D (E)",
                    )
                    .clicked()
                    {
                        action = Some(ContextAction::Extrude);
                    }
                }

                // 1. Offset
                if context_action_btn(ui, ICON_OPEN_IN_FULL.codepoint, "Offset", TEXT_PRIMARY, icon_sz, "Offset kurva / kontur terpilih (O)").clicked() {
                    action = Some(ContextAction::Offset);
                }

                // 3. Mirror
                if context_action_btn(ui, ICON_FLIP.codepoint, "Mirror", TEXT_PRIMARY, icon_sz, "Cerminkan elemen terpilih terhadap garis sumbu (M)").clicked() {
                    action = Some(ContextAction::Mirror);
                }

                // 4. Trim
                if context_action_btn(ui, ICON_CONTENT_CUT.codepoint, "Trim", TEXT_PRIMARY, icon_sz, "Pangkas segmen garis yang bersilangan (T)").clicked() {
                    action = Some(ContextAction::Trim);
                }

                // 4.1 Extend
                if context_action_btn(ui, ICON_ARROWS_OUTWARD.codepoint, "Extend", TEXT_PRIMARY, icon_sz, "Perpanjang garis sampai kurva batas terdekat (Shift+E)").clicked() {
                    action = Some(ContextAction::Extend);
                }

                // 4.5 Pattern
                if context_action_btn(ui, ICON_GRID_VIEW.codepoint, "Pattern", TEXT_PRIMARY, icon_sz, "Duplikasi entitas dalam kisi Linier / Sirkular (P)").clicked() {
                    action = Some(ContextAction::Pattern);
                }

                // 5. Revolve
                if context_action_btn(ui, ICON_REFRESH.codepoint, "Revolve", TEXT_PRIMARY, icon_sz, "Putar profil 360° mengelilingi sumbu (V)").clicked() {
                    action = Some(ContextAction::Revolve);
                }

                // 6. Sweep
                if context_action_btn(ui, ICON_ROUTE.codepoint, "Sweep", TEXT_PRIMARY, icon_sz, "Sapu profil 2D menyusuri kurva jalur pemandu (Sweep)").clicked() {
                    action = Some(ContextAction::Sweep);
                }

                // 7. Helix / Coil
                if context_action_btn(ui, egui_icons::icons::ICON_HEATING_COIL.codepoint, "Helix", TEXT_PRIMARY, icon_sz, "Buat pegas atau ulir spiral 3D (Helix / Coil)").clicked() {
                    action = Some(ContextAction::Helix);
                }

                if selected_count >= 2 {
                    ui.add_space(2.0);
                    ui.separator();
                    ui.add_space(2.0);

                    // Operasi Boolean Vektor (Shape Builder M2.4)
                    if context_action_btn(ui, ICON_CALL_MERGE.codepoint, "Gabung", TEXT_PRIMARY, icon_sz, "Gabungkan path terpilih (Union)").clicked() {
                        action = Some(ContextAction::VectorUnion);
                    }
                    if context_action_btn(ui, ICON_CONTENT_CUT.codepoint, "Potong", TEXT_PRIMARY, icon_sz, "Potong path bawah dengan path atas (Difference)").clicked() {
                        action = Some(ContextAction::VectorDifference);
                    }
                    if context_action_btn(ui, ICON_CATEGORY.codepoint, "Iris", TEXT_PRIMARY, icon_sz, "Irisan path terpilih (Intersection)").clicked() {
                        action = Some(ContextAction::VectorIntersection);
                    }
                    if context_action_btn(ui, ICON_FLIP.codepoint, "Kecualikan", TEXT_PRIMARY, icon_sz, "Kecualikan area tumpang tindih (Xor)").clicked() {
                        action = Some(ContextAction::VectorXor);
                    }
                }

                ui.add_space(2.0);
                ui.separator();
                ui.add_space(2.0);

                // Rename / Beri Nama Grup
                if context_action_btn(ui, ICON_DRIVE_FILE_RENAME_OUTLINE.codepoint, "Nama", ACCENT_BLUE, icon_sz, "Beri nama / kelompokkan entitas terpilih").clicked() {
                    action = Some(ContextAction::Rename);
                }

                ui.add_space(2.0);
                ui.separator();
                ui.add_space(2.0);

                // 6. Delete
                if context_action_btn(ui, ICON_DELETE.codepoint, "Hapus", egui::Color32::from_rgb(255, 110, 110), icon_sz, "Hapus elemen terpilih (Delete)").clicked() {
                    action = Some(ContextAction::Delete);
                }

                // 7. Deselect / Close
                if context_action_btn(ui, ICON_CLOSE.codepoint, "", TEXT_SECONDARY, icon_sz, "Batalkan Seleksi (Esc)").clicked() {
                    action = Some(ContextAction::ClearSelection);
                }
            };
            if wrap {
                ui.horizontal_wrapped(row);
            } else {
                let resp = ui.horizontal(row);
                ui.ctx().data_mut(|d| d.insert_temp(width_id, resp.response.rect.width()));
            }

            if !constraints.is_empty() {
                ui.separator();
                if let Some(c) = ConstraintStrip::show_row(ui, constraints, icon_size) {
                    action = Some(ContextAction::Constraint(c));
                }
            }
        });

        action
    }

    /// Render contextual action bar untuk seleksi 3D Face.
    pub fn show_face_selection(ui: &mut Ui, is_editing_hole: bool, icon_size: f32) -> Option<ContextAction> {
        let mut action = None;
        let icon_sz = icon_size.clamp(12.0, 18.0);

        pill_frame().show(ui, |ui| {
            ui.spacing_mut().interact_size.y = crate::layout::touch_target(ui.ctx());
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 0.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(if is_editing_hole {
                        t!("selection-hole-selected")
                    } else {
                        t!("selection-face-selected")
                    })
                    .size(11.0)
                    .strong()
                    .color(if is_editing_hole {
                        ACCENT_BLUE
                    } else {
                        ACCENT_ORANGE
                    }),
                );

                ui.add_space(4.0);
                ui.separator();
                ui.add_space(2.0);

                // Sketch On Face
                if context_action_btn(ui, ICON_EDIT.codepoint, "Sketsa di Face", TEXT_PRIMARY, icon_sz, "Jadikan bidang ini sebagai bidang sketsa baru").clicked() {
                    action = Some(ContextAction::SketchOnFace);
                }

                // Revolve Face
                if context_action_btn(ui, ICON_REFRESH.codepoint, "Revolve", TEXT_PRIMARY, icon_sz, "Putar bidang mengelilingi sumbu (V)").clicked() {
                    action = Some(ContextAction::Revolve);
                }

                // Helix / Coil Face
                if context_action_btn(ui, egui_icons::icons::ICON_HEATING_COIL.codepoint, "Helix", TEXT_PRIMARY, icon_sz, "Buat ulir spiral atau pegas dari permukaan ini (Helix)").clicked() {
                    action = Some(ContextAction::Helix);
                }

                // Shell / Hollow Face
                if context_action_btn(ui, ICON_OPEN_IN_FULL.codepoint, "Shell / Hollow", TEXT_PRIMARY, icon_sz, "Ronggakan benda 3D dengan ketebalan dinding (H)").clicked() {
                    action = Some(ContextAction::Shell);
                }

                // Rib / Tulang Penguat
                if context_action_btn(ui, egui_icons::icons::ICON_TIMELINE.codepoint, "Rib (Tulang)", TEXT_PRIMARY, icon_sz, "Buat tulang penguat (stiffener rib) pada casing ini (R)").clicked() {
                    action = Some(ContextAction::Rib);
                }

                // Draft Angle
                if context_action_btn(ui, ICON_ARCHITECTURE.codepoint, "Draft Angle", crate::theme::ACCENT_ORANGE, icon_sz, "Tambahkan kemiringan cetakan plastik (draft angle) ke face ini (D)").clicked() {
                    action = Some(ContextAction::DraftAngle);
                }

                // Split Face
                if context_action_btn(ui, ICON_CONTENT_CUT.codepoint, "Split Face", TEXT_PRIMARY, icon_sz, "Bagi permukaan (face) ini menjadi bagian terpisah (S)").clicked() {
                    action = Some(ContextAction::SplitFace);
                }

                // Offset Face / Delete Face (direct editing, Paritas 2.1/2.2)
                if context_action_btn(ui, egui_icons::icons::ICON_HEIGHT.codepoint, &t!("direct-offset-face"), TEXT_PRIMARY, icon_sz, &t!("direct-offset-face-help")).clicked() {
                    action = Some(ContextAction::OffsetFace);
                }
                if context_action_btn(ui, egui_icons::icons::ICON_DELETE_SWEEP.codepoint, &t!("direct-delete-face"), TEXT_PRIMARY, icon_sz, &t!("direct-delete-face-help")).clicked() {
                    action = Some(ContextAction::DeleteFace);
                }

                // Hole Wizard (Standar ISO Fastener)
                if context_action_btn(ui, ICON_ADJUST.codepoint, &t!("tool-hole-wizard"), ACCENT_BLUE, icon_sz, &t!("tool-hole-wizard-desc")).clicked() {
                    action = Some(ContextAction::HoleWizard);
                }

                // New Datum Plane from Face
                if context_action_btn(ui, egui_icons::icons::ICON_LAYERS_OFF.codepoint, "+ Offset Plane", crate::theme::ACCENT_ORANGE, icon_sz, "Buat bidang kerja referensi 3D (Datum Plane) dari permukaan ini").clicked() {
                    action = Some(ContextAction::OffsetPlane);
                }

                ui.add_space(2.0);
                ui.separator();
                ui.add_space(2.0);

                // Deselect
                if context_action_btn(ui, ICON_CLOSE.codepoint, "", TEXT_SECONDARY, icon_sz, "Batalkan Seleksi (Esc)").clicked() {
                    action = Some(ContextAction::ClearSelection);
                }
            });
        });

        action
    }

    /// Render contextual action bar untuk seleksi multi-face 3D (Mate Constraints Perakitan).
    pub fn show_multi_face_selection(ui: &mut Ui, count: usize, icon_size: f32) -> Option<ContextAction> {
        let mut action = None;
        let icon_sz = icon_size.clamp(12.0, 18.0);

        pill_frame().show(ui, |ui| {
            ui.spacing_mut().interact_size.y = crate::layout::touch_target(ui.ctx());
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 0.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("{} Face Terpilih (Mate)", count))
                        .size(11.0)
                        .strong()
                        .color(ACCENT_BLUE),
                );

                ui.add_space(4.0);
                ui.separator();
                ui.add_space(2.0);

                // 1. Concentric Mate (◎)
                if context_action_btn(ui, ICON_ADJUST.codepoint, "Concentric", TEXT_PRIMARY, icon_sz, &t!("assembly-mate-concentric-desc")).clicked() {
                    action = Some(ContextAction::MateConcentric);
                }

                // 2. Coincident Mate (⫦)
                if context_action_btn(ui, ICON_CALL_MERGE.codepoint, "Coincident", TEXT_PRIMARY, icon_sz, &t!("assembly-mate-coincident-desc")).clicked() {
                    action = Some(ContextAction::MateCoincident);
                }

                // 3. Distance Mate (↔)
                if context_action_btn(ui, ICON_STRAIGHTEN.codepoint, "Distance", TEXT_PRIMARY, icon_sz, &t!("assembly-mate-distance-desc")).clicked() {
                    action = Some(ContextAction::MateDistance);
                }

                // 4. Angle Mate (∡)
                if context_action_btn(ui, ICON_ARCHITECTURE.codepoint, "Angle", TEXT_PRIMARY, icon_sz, &t!("assembly-mate-angle-desc")).clicked() {
                    action = Some(ContextAction::MateAngle);
                }

                ui.add_space(2.0);
                ui.separator();
                ui.add_space(2.0);

                // Open Assembly Drawer
                if context_action_btn(ui, ICON_CATEGORY.codepoint, "Assembly", ACCENT_BLUE, icon_sz, &t!("topbar-assembly-tooltip")).clicked() {
                    action = Some(ContextAction::OpenAssemblyTree);
                }

                ui.add_space(2.0);
                ui.separator();
                ui.add_space(2.0);

                // Deselect
                if context_action_btn(ui, ICON_CLOSE.codepoint, "", TEXT_SECONDARY, icon_sz, "Batalkan Seleksi (Esc)").clicked() {
                    action = Some(ContextAction::ClearSelection);
                }
            });
        });

        action
    }

    /// Render contextual action bar untuk seleksi 3D Body.
    pub fn show_body_selection(ui: &mut Ui, count: usize, icon_size: f32) -> Option<ContextAction> {
        let mut action = None;
        let icon_sz = icon_size.clamp(12.0, 18.0);

        pill_frame().show(ui, |ui| {
            ui.spacing_mut().interact_size.y = crate::layout::touch_target(ui.ctx());
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 0.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("{} Body Terpilih", count))
                        .size(11.0)
                        .strong()
                        .color(ACCENT_BLUE),
                );

                ui.add_space(4.0);
                ui.separator();
                ui.add_space(2.0);

                // Split Body jika 1 body dipilih
                if count == 1 {
                    if context_action_btn(ui, ICON_CONTENT_CUT.codepoint, "Split Body", TEXT_PRIMARY, icon_sz, "Potong solid 3D menjadi 2 body terpisah menggunakan bidang pemotong (S)").clicked() {
                        action = Some(ContextAction::SplitBody);
                    }

                    ui.add_space(2.0);
                    ui.separator();
                    ui.add_space(2.0);
                }

                // Operasi Boolean jika minimal 2 body dipilih
                if count >= 2 {
                    if context_action_btn(ui, ICON_CALL_MERGE.codepoint, "Boolean", TEXT_PRIMARY, icon_sz, "Operasi Boolean: Union (Gabung), Subtract (Potong), Intersect (Irisan)").clicked() {
                        action = Some(ContextAction::Boolean);
                    }

                    // Uji Tabrakan / Clash Detection
                    if context_action_btn(ui, ICON_WARNING.codepoint, &t!("context-check-clash"), ACCENT_ORANGE, icon_sz, &t!("assembly-clash-desc")).clicked() {
                        action = Some(ContextAction::CheckClash);
                    }

                    ui.add_space(2.0);
                    ui.separator();
                    ui.add_space(2.0);
                }

                // Pattern Solid (1 or more bodies)
                if context_action_btn(ui, ICON_GRID_VIEW.codepoint, "Pattern", TEXT_PRIMARY, icon_sz, "Duplikasi solid 3D dalam kisi Linier / Sirkular (P)").clicked() {
                    action = Some(ContextAction::Pattern);
                }

                if count == 1 {
                    if context_action_btn(ui, ICON_FLIP.codepoint, &t!("mirror-body-title"), TEXT_PRIMARY, icon_sz, &t!("mirror-body-desc")).clicked() {
                        action = Some(ContextAction::MirrorBody);
                    }
                    if context_action_btn(ui, egui_icons::icons::ICON_ROTATE_RIGHT.codepoint, &t!("rotate-body-title"), TEXT_PRIMARY, icon_sz, &t!("rotate-body-desc")).clicked() {
                        action = Some(ContextAction::RotateBody);
                    }
                }

                ui.add_space(2.0);
                ui.separator();
                ui.add_space(2.0);

                // Rename Body
                if context_action_btn(ui, ICON_DRIVE_FILE_RENAME_OUTLINE.codepoint, "Nama", ACCENT_BLUE, icon_sz, "Beri nama / ganti nama body terpilih").clicked() {
                    action = Some(ContextAction::Rename);
                }

                ui.add_space(2.0);
                ui.separator();
                ui.add_space(2.0);

                // Delete Body
                if context_action_btn(ui, ICON_DELETE.codepoint, "Hapus Body", egui::Color32::from_rgb(255, 110, 110), icon_sz, "Hapus body terpilih (Delete)").clicked() {
                    action = Some(ContextAction::Delete);
                }

                // Deselect
                if context_action_btn(ui, ICON_CLOSE.codepoint, "", TEXT_SECONDARY, icon_sz, "Batalkan Seleksi (Esc)").clicked() {
                    action = Some(ContextAction::ClearSelection);
                }
            });
        });

        action
    }
}

/// Helper untuk membuat tombol aksi kontekstual dengan ikon berukuran dinamis dan label teks proporsional.
fn context_action_btn(
    ui: &mut Ui,
    icon: &str,
    label: &str,
    color: egui::Color32,
    icon_size: f32,
    tooltip: &str,
) -> egui::Response {
    let mut layout_job = egui::text::LayoutJob::default();
    layout_job.append(
        icon,
        0.0,
        egui::TextFormat {
            font_id: egui::FontId::proportional(icon_size),
            color,
            valign: egui::Align::Center,
            ..Default::default()
        },
    );
    if !label.is_empty() {
        layout_job.append(
            &format!(" {}", label),
            0.0,
            egui::TextFormat {
                font_id: egui::FontId::proportional(11.5),
                color,
                valign: egui::Align::Center,
                ..Default::default()
            },
        );
    }
    let resp = ui.add(Button::new(layout_job));
    if !tooltip.is_empty() {
        resp.on_hover_text(tooltip)
    } else {
        resp
    }
}
