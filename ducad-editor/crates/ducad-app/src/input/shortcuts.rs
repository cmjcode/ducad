use ducad_render::PlaneKind;
use ducad_sketch::DeleteEntities;
use eframe::egui;

use crate::app::DuCADApp;
use crate::types::{FileOp, PaletteAction, PaletteGroup, ToolKind};

impl DuCADApp {
    pub fn palette_actions(&self) -> Vec<(String, String, PaletteAction)> {
        let mut actions = vec![
            (
                ducad_i18n::t!("chat-open"),
                "⌘+Shift+A".to_string(),
                PaletteAction::OpenChat,
            ),
            (
                ducad_i18n::t!("assist-title"),
                String::new(),
                PaletteAction::OpenAssist,
            ),
            (
                ducad_i18n::t!("bridge-toggle"),
                String::new(),
                PaletteAction::ToggleAgentBridge,
            ),
            (
                ducad_i18n::t!("mass-open"),
                String::new(),
                PaletteAction::ToggleMassPanel,
            ),
            (
                ducad_i18n::t!("sim-open"),
                String::new(),
                PaletteAction::ToggleSimPanel,
            ),
            (
                ducad_i18n::t!("ind-open"),
                String::new(),
                PaletteAction::ToggleIndustryPanel,
            ),
            (
                ducad_i18n::t!("palette-review"),
                String::new(),
                PaletteAction::ToggleReviewPanel,
            ),
            (
                ducad_i18n::t!("palette-verify"),
                String::new(),
                PaletteAction::ToggleVerifyPanel,
            ),
            (
                ducad_i18n::t!("palette-brief"),
                String::new(),
                PaletteAction::OpenBriefStudio,
            ),
            (
                crate::mode::AppMode::Vector.label().to_string(),
                "⌘+Alt+4".to_string(),
                PaletteAction::SetAppMode(crate::mode::AppMode::Vector),
            ),
            (
                crate::mode::AppMode::Ink.label().to_string(),
                "⌘+Alt+5".to_string(),
                PaletteAction::SetAppMode(crate::mode::AppMode::Ink),
            ),
            (
                crate::mode::AppMode::Sketch.label().to_string(),
                "⌘+Alt+2".to_string(),
                PaletteAction::SetAppMode(crate::mode::AppMode::Sketch),
            ),
            (
                crate::mode::AppMode::Solid.label().to_string(),
                String::new(),
                PaletteAction::SetAppMode(crate::mode::AppMode::Solid),
            ),
            (
                "Dokumen Baru".to_string(),
                String::new(),
                PaletteAction::File(FileOp::New),
            ),
            (
                "Buka…".to_string(),
                "⌘O".to_string(),
                PaletteAction::File(FileOp::Open),
            ),
            (
                "Simpan".to_string(),
                "⌘S".to_string(),
                PaletteAction::File(FileOp::Save),
            ),
            (
                "Simpan Sebagai…".to_string(),
                "⌘+Shift+S".to_string(),
                PaletteAction::File(FileOp::SaveAs),
            ),
            (
                "Import STEP…".to_string(),
                String::new(),
                PaletteAction::File(FileOp::ImportStep),
            ),
            (
                "Import STL…".to_string(),
                String::new(),
                PaletteAction::File(FileOp::ImportStl),
            ),
            (
                "Import DXF…".to_string(),
                String::new(),
                PaletteAction::File(FileOp::ImportDxf),
            ),
            (
                "Export STEP… (semua body)".to_string(),
                String::new(),
                PaletteAction::File(FileOp::ExportStep),
            ),
            (
                "Export STL… (body visible)".to_string(),
                String::new(),
                PaletteAction::File(FileOp::ExportStl),
            ),
            (
                "Export OBJ… (body visible)".to_string(),
                String::new(),
                PaletteAction::File(FileOp::ExportObj),
            ),
            (
                "Export GLTF / GLB 3D Web & AR… (body visible)".to_string(),
                String::new(),
                PaletteAction::File(FileOp::ExportGlb),
            ),
            (
                "Export DXF… (sketch)".to_string(),
                String::new(),
                PaletteAction::File(FileOp::ExportDxf),
            ),
            (
                "Export SVG Vektor 2D… (sketch laser/grafis)".to_string(),
                String::new(),
                PaletteAction::File(FileOp::ExportSvg),
            ),
            (
                "Gambar Kerja 2D (Drawing Sheet)…".to_string(),
                "⌘D".to_string(),
                PaletteAction::OpenDrawingSheet,
            ),
            (
                "Ekspor PDF Gambar Teknik (Vektor)…".to_string(),
                String::new(),
                PaletteAction::File(FileOp::ExportPdf),
            ),
            (
                "Ekspor DXF Gambar Kerja 2D…".to_string(),
                String::new(),
                PaletteAction::File(FileOp::ExportDrawingDxf),
            ),
            (
                "Ekspor SVG Gambar Kerja 2D (Vektor)…".to_string(),
                String::new(),
                PaletteAction::File(FileOp::ExportDrawingSvg),
            ),
            (
                "Pilih".to_string(),
                String::new(),
                PaletteAction::SetTool(ToolKind::Select),
            ),
            (
                "Garis".to_string(),
                "L".to_string(),
                PaletteAction::SetTool(ToolKind::Line),
            ),
            (
                "Persegi".to_string(),
                "R".to_string(),
                PaletteAction::SetTool(ToolKind::Rectangle),
            ),
            (
                "Lingkaran".to_string(),
                "C".to_string(),
                PaletteAction::SetTool(ToolKind::Circle),
            ),
            (
                "Ellips".to_string(),
                "E".to_string(),
                PaletteAction::SetTool(ToolKind::Ellipse),
            ),
            (
                ducad_i18n::t!("tool-polygon"),
                "Y".to_string(),
                PaletteAction::SetTool(ToolKind::Polygon),
            ),
            (
                ducad_i18n::t!("tool-slot"),
                String::new(),
                PaletteAction::SetTool(ToolKind::Slot),
            ),
            (
                ducad_i18n::t!("tool-text"),
                "T".to_string(),
                PaletteAction::SetTool(ToolKind::Text),
            ),
            (
                "Arc".to_string(),
                "A".to_string(),
                PaletteAction::SetTool(ToolKind::Arc),
            ),
            (
                "Offset".to_string(),
                "O".to_string(),
                PaletteAction::SetTool(ToolKind::Offset),
            ),
            (
                "Mirror".to_string(),
                "M".to_string(),
                PaletteAction::SetTool(ToolKind::Mirror),
            ),
            (
                "Trim".to_string(),
                "T".to_string(),
                PaletteAction::SetTool(ToolKind::Trim),
            ),
            (
                "Extend (Perpanjang Garis)".to_string(),
                "Shift+E".to_string(),
                PaletteAction::SetTool(ToolKind::Extend),
            ),
            (
                "Fillet 2D".to_string(),
                "F".to_string(),
                PaletteAction::SetTool(ToolKind::Fillet2D),
            ),
            (
                "Chamfer 2D".to_string(),
                String::new(),
                PaletteAction::SetTool(ToolKind::Chamfer2D),
            ),
            (
                "Garis Konstruksi / Reference Line (Toggle)".to_string(),
                "X".to_string(),
                PaletteAction::ToggleConstruction,
            ),
            (
                ducad_ui::PALETTE_DEMO_COMMAND.to_string(),
                String::new(),
                PaletteAction::ExtrudeSelection,
            ),
            (
                "Revolve (Putar 3D)".to_string(),
                "V".to_string(),
                PaletteAction::OpenRevolveDialog,
            ),
            (
                "Sweep 3D (Sapu Sepanjang Jalur)".to_string(),
                String::new(),
                PaletteAction::SetTool(ToolKind::Sweep),
            ),
            (
                "Helix / Coil / Spring 3D (Kurva Spiral & Pegas Solid)".to_string(),
                "G".to_string(),
                PaletteAction::SetTool(ToolKind::Helix),
            ),
            (
                "Draft Angle (Kemiringan Cetakan)".to_string(),
                "D".to_string(),
                PaletteAction::SetTool(ToolKind::DraftAngle),
            ),
            (
                "Shell / Hollow (Rongga Casing)".to_string(),
                "H".to_string(),
                PaletteAction::SetTool(ToolKind::Shell),
            ),
            (
                "Rib / Tulang Penguat (Stiffener)".to_string(),
                "R".to_string(),
                PaletteAction::SetTool(ToolKind::Rib),
            ),
            (
                "Coincident (titik)".to_string(),
                String::new(),
                PaletteAction::SetTool(ToolKind::CoincidentPick),
            ),
            (
                "Fixed (titik)".to_string(),
                String::new(),
                PaletteAction::SetTool(ToolKind::FixedPick),
            ),
            (
                "Symmetric (titik)".to_string(),
                String::new(),
                PaletteAction::SetTool(ToolKind::SymmetricPick),
            ),
            (
                "Ukur Jarak".to_string(),
                String::new(),
                PaletteAction::SetTool(ToolKind::Measure),
            ),
            (
                "Ukur Sudut".to_string(),
                String::new(),
                PaletteAction::SetTool(ToolKind::MeasureAngle),
            ),
            (
                "Undo Sketch".to_string(),
                "⌘Z".to_string(),
                PaletteAction::Undo,
            ),
            (
                "Redo Sketch".to_string(),
                "⌘+Shift+Z".to_string(),
                PaletteAction::Redo,
            ),
            (
                "Undo Model".to_string(),
                String::new(),
                PaletteAction::ModelUndo,
            ),
            (
                "Redo Model".to_string(),
                String::new(),
                PaletteAction::ModelRedo,
            ),
            (
                "Sketch: Bidang Top (XY)".to_string(),
                String::new(),
                PaletteAction::SetSketchPlane(PlaneKind::Top),
            ),
            (
                "Sketch: Bidang Vertikal Front (XZ)".to_string(),
                String::new(),
                PaletteAction::SetSketchPlane(PlaneKind::Front),
            ),
            (
                "Sketch: Bidang Vertikal Right (YZ)".to_string(),
                String::new(),
                PaletteAction::SetSketchPlane(PlaneKind::Right),
            ),
            (
                "3D: Bidang Referensi Baru (Datum Plane)".to_string(),
                "P".to_string(),
                PaletteAction::CreateDatumPlane,
            ),
            (
                "Mode Sketch (2D)".to_string(),
                "⌘+Alt+2".to_string(),
                PaletteAction::EnterSketching,
            ),
            (
                "Mode 3D".to_string(),
                "⌘+Alt+3".to_string(),
                PaletteAction::ExitSketching,
            ),
            (
                "Inspeksi Garis Zebra (Zebra Reflection)".to_string(),
                "Z".to_string(),
                PaletteAction::ToggleZebraView,
            ),
            (
                "Studio Lighting & SSAO Visualizer".to_string(),
                "L".to_string(),
                PaletteAction::ToggleStudioLighting,
            ),
            (
                ducad_i18n::t!("photo-title"),
                String::new(),
                PaletteAction::TogglePhotoRender,
            ),
            (
                format!("Ganti Tema ({})", self.theme.toggled().label()),
                String::new(),
                PaletteAction::ToggleTheme,
            ),
            (
                format!(
                    "Liquid Glass: {}",
                    if self.liquid_glass { "Matikan" } else { "Nyalakan" }
                ),
                String::new(),
                PaletteAction::ToggleLiquidGlass,
            ),
            (
                format!(
                    "Kurangi Transparansi: {}",
                    if self.reduce_transparency { "Matikan" } else { "Nyalakan" }
                ),
                String::new(),
                PaletteAction::ToggleReduceTransparency,
            ),
            (
                "Mode Sentuh: Pencil & Jari (Hibrida)".to_string(),
                "Touch".to_string(),
                PaletteAction::SetTouchDesignMode(ducad_ui::TouchDesignMode::PencilAndFinger),
            ),
            (
                "Mode Sentuh: Hanya Apple Pencil (Jari Navigasi Kanvas)".to_string(),
                "Pencil".to_string(),
                PaletteAction::SetTouchDesignMode(ducad_ui::TouchDesignMode::PencilOnly),
            ),
            (
                "Mode Sentuh: Sentuh Jari (Target 44pt Apple HIG)".to_string(),
                "Finger".to_string(),
                PaletteAction::SetTouchDesignMode(ducad_ui::TouchDesignMode::FingerDesign),
            ),
            (
                if self.touch_config.palm_rejection {
                    ducad_i18n::t!("touch-palm-off")
                } else {
                    ducad_i18n::t!("touch-palm-on")
                },
                "Palm".to_string(),
                PaletteAction::TogglePalmRejection,
            ),
            (
                if self.touch_config.pressure_enabled {
                    ducad_i18n::t!("touch-pressure-off")
                } else {
                    ducad_i18n::t!("touch-pressure-on")
                },
                "Pressure".to_string(),
                PaletteAction::TogglePencilPressure,
            ),
            (ducad_i18n::t!("palette-perf-hud"), "FPS".to_string(), PaletteAction::TogglePerfHud),
            (
                ducad_i18n::t!("hud-close-objects"),
                String::new(),
                PaletteAction::ConvertToClosedObjects,
            ),
            (
                format!(
                    "{}: {}",
                    ducad_i18n::t!("ink-smart-shape"),
                    if self.ink_state.smart_shape { "ON » OFF" } else { "OFF » ON" }
                ),
                String::new(),
                PaletteAction::ToggleInkSmartShape,
            ),
            (
                ducad_i18n::t!("onboard-restart"),
                String::new(),
                PaletteAction::StartTutorial,
            ),
        ];
        for cmd in crate::types::ParityCmd::ALL {
            actions.push((cmd.label(), String::new(), PaletteAction::Parity(cmd)));
        }
        if self.update.enabled() {
            actions.push((
                ducad_i18n::t!("palette-check-updates"),
                String::new(),
                PaletteAction::CheckForUpdates,
            ));
        }
        if !self.selected.is_empty() {
            actions.push((
                format!("Hapus Seleksi ({} entitas)", self.selected.len()),
                "Del".to_string(),
                PaletteAction::DeleteSelection,
            ));
        }
        if !self.measurements.is_empty() {
            actions.push((
                format!("Hapus Semua Pengukuran ({})", self.measurements.len()),
                String::new(),
                PaletteAction::ClearMeasurements,
            ));
        }
        // Urut per grup (stabil) — palette dan burger menu menampilkan
        // judul grup sekali saja.
        if crate::platform::is_mobile() {
            actions.retain(|(_, _, action)| !Self::is_desktop_only(*action));
        }
        actions.sort_by_key(|(_, _, action)| action.group());
        actions
    }

    /// Perintah yang butuh soket lokal atau proses anak; tidak ada di tablet.
    pub fn is_desktop_only(action: PaletteAction) -> bool {
        matches!(action, PaletteAction::ToggleAgentBridge)
    }

    /// Grup palet yang TIDAK ditampilkan di burger menu: alat sketsa dan 3D
    /// sudah punya tombol sendiri di toolbar, jadi submenu "Sketch Tools" /
    /// "3D Tools" hanya menggandakan. Tetap bisa dicari lewat ⌘K.
    pub const BURGER_HIDDEN_GROUPS: [PaletteGroup; 2] = [PaletteGroup::Sketch, PaletteGroup::Solid];

    /// Perintah palet yang disembunyikan dari burger menu karena sudah
    /// terpampang di tempat lain: grup `BURGER_HIDDEN_GROUPS` (toolbar) dan
    /// Import/Export (submenu Import ▸ / Export ▸ di bagian atas burger menu).
    /// Semuanya tetap bisa dicari lewat ⌘K.
    pub fn is_hidden_in_burger_menu(action: PaletteAction) -> bool {
        if Self::BURGER_HIDDEN_GROUPS.contains(&action.group()) {
            return true;
        }
        matches!(
            action,
            PaletteAction::File(
                FileOp::ImportStep
                    | FileOp::ImportStl
                    | FileOp::ImportDxf
                    | FileOp::ExportStep
                    | FileOp::ExportStl
                    | FileOp::ExportObj
                    | FileOp::ExportGlb
                    | FileOp::ExportDxf
                    | FileOp::ExportSvg
                    | FileOp::ExportPdf
                    | FileOp::ExportDrawingDxf
                    | FileOp::ExportDrawingSvg
            )
        )
    }

    /// Daftar `palette_actions` sebagai submenu burger menu: setiap perintah
    /// palette (kecuali yang `is_hidden_in_burger_menu`) punya jalur klik di
    /// GUI. `index` menunjuk ke `actions`.
    pub fn topbar_command_groups(
        actions: &[(String, String, PaletteAction)],
    ) -> Vec<ducad_ui::TopBarCommandGroup> {
        PaletteGroup::ALL
            .iter()
            .filter(|group| !Self::BURGER_HIDDEN_GROUPS.contains(group))
            .map(|&group| ducad_ui::TopBarCommandGroup {
                icon: group.icon(),
                title: group.title(),
                items: actions
                    .iter()
                    .enumerate()
                    .filter(|(_, (_, _, action))| {
                        action.group() == group && !Self::is_hidden_in_burger_menu(*action)
                    })
                    .map(|(index, (label, hint, _))| ducad_ui::TopBarCommand {
                        label: label.clone(),
                        hint: hint.clone(),
                        index,
                    })
                    .collect(),
            })
            .filter(|g| !g.items.is_empty())
            .collect()
    }

    /// Perintah palet "Extrude": sama dengan tombol Extrude di bilah konteks.
    /// Sisi solid terpilih = tarik sisi; profil sketsa terpilih = extrude.
    pub fn extrude_from_palette(&mut self) {
        if self.active_face.is_some() {
            self.open_face_gizmo_precise_input();
        } else if !self.selected.is_empty() {
            self.extrude_selected();
        } else {
            self.model_status = Some(ducad_i18n::t!("extrude-needs-selection"));
        }
    }

    pub fn run_palette_action(&mut self, ctx: &egui::Context, action: PaletteAction) {
        match action {
            PaletteAction::SetTool(kind) => self.set_tool(kind),
            PaletteAction::OpenRevolveDialog => self.open_revolve_dialog(),
            PaletteAction::SetSketchPlane(kind) => self.set_sketch_plane(kind),
            PaletteAction::EnterSketching => self.enter_sketching(),
            PaletteAction::ExitSketching => self.exit_sketching(),
            PaletteAction::Undo => {
                self.undo();
            }
            PaletteAction::Redo => {
                self.redo();
            }
            PaletteAction::ModelUndo => self.undo_model(),
            PaletteAction::ModelRedo => self.redo_model(),
            PaletteAction::DeleteSelection => {
                if !self.selected.is_empty() {
                    let ids: Vec<_> = self.selected.drain().collect();
                    self.execute_sketch_command(Box::new(DeleteEntities::new(ids)));
                }
            }
            PaletteAction::ToggleTheme => {
                self.theme = self.theme.toggled();
            }
            PaletteAction::ToggleLiquidGlass => {
                self.liquid_glass = !self.liquid_glass;
            }
            PaletteAction::ToggleReduceTransparency => {
                self.reduce_transparency = !self.reduce_transparency;
            }
            PaletteAction::ToggleZebraView => {
                self.zebra_config.enabled = !self.zebra_config.enabled;
            }
            PaletteAction::ToggleStudioLighting => {
                self.lighting_drawer_open = !self.lighting_drawer_open;
                self.studio_config.enabled = self.lighting_drawer_open;
            }
            PaletteAction::TogglePhotoRender => {
                let active = !self.photo.active;
                self.photo.set_active(active);
            }
            PaletteAction::ToggleConstruction => {
                self.toggle_construction_action();
            }
            PaletteAction::CreateDatumPlane => {
                self.set_tool(ToolKind::DatumPlane);
            }
            PaletteAction::OpenDrawingSheet => {
                self.open_drawing_sheet();
            }
            PaletteAction::ClearMeasurements => {
                self.measurements.clear();
            }
            PaletteAction::SetTouchDesignMode(m) => {
                self.touch_config.set_mode(m);
                self.device_prefs_changed();
                self.model_status = Some(format!("Mode Sentuh aktif: {}", m.label()));
            }
            PaletteAction::TogglePalmRejection => {
                self.touch_config.palm_rejection = !self.touch_config.palm_rejection;
                self.device_prefs_changed();
            }
            PaletteAction::TogglePencilPressure => {
                self.touch_config.pressure_enabled = !self.touch_config.pressure_enabled;
                self.device_prefs_changed();
            }
            PaletteAction::TogglePerfHud => self.perf_hud.visible = !self.perf_hud.visible,
            PaletteAction::OpenAssist => self.open_assist_dialog(),
            PaletteAction::OpenChat => self.open_chat(),
            PaletteAction::ToggleAgentBridge => self.toggle_agent_bridge(ctx),
            PaletteAction::ToggleMassPanel => self.mass.panel_open = !self.mass.panel_open,
            PaletteAction::ToggleSimPanel => {
                self.sim.panel_open = !self.sim.panel_open;
                // Kedua panel menempati sudut yang sama.
                if self.sim.panel_open {
                    self.industry.panel_open = false;
                    self.verify.panel_open = false;
                }
            }
            PaletteAction::ToggleIndustryPanel => {
                self.industry.panel_open = !self.industry.panel_open;
                if self.industry.panel_open {
                    self.sim.panel_open = false;
                    self.review.panel_open = false;
                    self.verify.panel_open = false;
                }
            }
            PaletteAction::OpenBriefStudio => self.open_brief_studio(),
            PaletteAction::ToggleReviewPanel => {
                self.review.panel_open = !self.review.panel_open;
                // Panel-panel ini menempati sudut yang sama.
                if self.review.panel_open {
                    self.sim.panel_open = false;
                    self.industry.panel_open = false;
                    self.verify.panel_open = false;
                }
            }
            PaletteAction::ToggleVerifyPanel => self.toggle_verify_panel(),
            PaletteAction::SetAppMode(mode) => self.set_app_mode(mode),
            PaletteAction::ConvertToClosedObjects => {
                self.convert_to_closed_objects();
            }
            PaletteAction::ToggleInkSmartShape => {
                self.ink_state.smart_shape = !self.ink_state.smart_shape;
            }
            PaletteAction::StartTutorial => self.start_onboarding(),
            PaletteAction::CheckForUpdates => self.update.check_now(),
            PaletteAction::ExtrudeSelection => self.extrude_from_palette(),
            PaletteAction::Parity(cmd) => self.run_parity_cmd(cmd, ctx),
            PaletteAction::File(op) => match op {
                FileOp::New => self.request_replace(crate::save_flow::ReplaceAction::New),
                FileOp::Open => self.request_replace(crate::save_flow::ReplaceAction::OpenPicker),
                FileOp::Save => self.save_native(),
                FileOp::SaveAs => self.save_native_as(),
                FileOp::ImportStep => self.import_step(),
                FileOp::ImportStl => self.import_stl(),
                FileOp::ImportDxf => self.import_dxf(),
                FileOp::ExportStep => self.export_step(),
                FileOp::ExportStl => self.export_stl(),
                FileOp::ExportObj => self.export_obj(),
                FileOp::ExportGlb => self.export_glb(),
                FileOp::ExportDxf => self.export_dxf(),
                FileOp::ExportSvg => self.export_sketch_svg(),
                FileOp::ExportPdf => self.export_drawing_pdf(),
                FileOp::ExportDrawingDxf => self.export_drawing_dxf(),
                FileOp::ExportDrawingSvg => self.export_drawing_svg(),
                FileOp::OpenDrawingSheet => self.open_drawing_sheet(),
            },
        }
    }

    pub fn status_text(&self) -> String {
        let hint = match self.tool {
            ToolKind::Select => self
                .closed_objects
                .notice
                .clone()
                .unwrap_or_else(|| {
                    if crate::platform::key_hints() {
                        ducad_i18n::t!("status-prompt-select")
                    } else {
                        ducad_i18n::t!("status-prompt-select-touch")
                    }
                }),
            ToolKind::Freehand => self
                .closed_objects
                .notice
                .clone()
                .unwrap_or_else(|| ducad_i18n::t!("tool-freehand-desc")),
            ToolKind::Line => match self.pending_points.len() {
                0 => ducad_i18n::t!("status-prompt-line-0"),
                _ if self.line_chain_segments >= 2 => {
                    ducad_i18n::t!("status-prompt-line-close")
                }
                _ => ducad_i18n::t!("status-prompt-line-next"),
            },
            ToolKind::Rectangle if self.sketch_modes.rect == crate::sketch_modes::RectDrawMode::Center => {
                match self.pending_points.len() {
                    0 => ducad_i18n::t!("status-prompt-rect-center-0"),
                    _ => ducad_i18n::t!("status-prompt-rect-center-1"),
                }
            }
            ToolKind::Rectangle => match self.pending_points.len() {
                0 => ducad_i18n::t!("status-prompt-rect-0"),
                _ => ducad_i18n::t!("status-prompt-rect-opp"),
            },
            ToolKind::Circle => match self.pending_points.len() {
                0 => ducad_i18n::t!("status-prompt-circle-0"),
                _ => ducad_i18n::t!("status-prompt-circle-rad"),
            },
            ToolKind::Ellipse => match self.pending_points.len() {
                0 => ducad_i18n::t!("status-prompt-ellipse-0"),
                _ => ducad_i18n::t!("status-prompt-ellipse-box"),
            },
            ToolKind::Polygon => match self.pending_points.len() {
                0 => ducad_i18n::t!("status-prompt-polygon-0", sides = self.polygon_sides),
                _ => ducad_i18n::t!("status-prompt-polygon-1", sides = self.polygon_sides),
            },
            ToolKind::Slot => match self.pending_points.len() {
                0 => ducad_i18n::t!("status-prompt-slot-0"),
                1 => ducad_i18n::t!("status-prompt-slot-1"),
                _ => ducad_i18n::t!("status-prompt-slot-2"),
            },
            ToolKind::Text => ducad_i18n::t!("status-prompt-text-0"),
            ToolKind::Point => ducad_i18n::t!("status-prompt-point"),
            ToolKind::Spline => match self.pending_points.len() {
                0 => "Klik titik awal kurva Spline, atau tekan lalu geser".to_string(),
                1 => "Klik titik berikutnya; saat menggeser, tahan diam sejenak untuk menaruh titik".to_string(),
                _ => "Klik/geser-tahan titik berikutnya, klik titik awal untuk menutup, atau klik ulang titik akhir".to_string(),
            },
            ToolKind::Arc if self.sketch_modes.arc == crate::sketch_modes::ArcDrawMode::Center => {
                match self.pending_points.len() {
                    0 => ducad_i18n::t!("status-prompt-arc-center-0"),
                    1 => ducad_i18n::t!("status-prompt-arc-center-1"),
                    _ => ducad_i18n::t!("status-prompt-arc-center-2"),
                }
            }
            ToolKind::Arc => match self.pending_points.len() {
                0 => ducad_i18n::t!("status-prompt-arc-0"),
                1 => ducad_i18n::t!("status-prompt-arc-1"),
                _ => ducad_i18n::t!("status-prompt-arc-2"),
            },
            ToolKind::Offset => match self.offset_source {
                None => ducad_i18n::t!("status-prompt-offset-none"),
                Some(_) => ducad_i18n::t!("status-prompt-offset-side"),
            },
            ToolKind::Mirror => {
                if self.selected.is_empty() {
                    ducad_i18n::t!("status-prompt-mirror-empty")
                } else {
                    match self.pending_points.len() {
                        0 => ducad_i18n::t!("status-prompt-mirror-p1", count = self.selected.len()),
                        _ => ducad_i18n::t!("status-prompt-mirror-p2"),
                    }
                }
            }
            ToolKind::Trim => ducad_i18n::t!("status-prompt-trim"),
            ToolKind::Extend => ducad_i18n::t!("status-prompt-extend"),
            ToolKind::Break => ducad_i18n::t!("status-prompt-break"),
            ToolKind::Fillet2D => ducad_i18n::t!("status-prompt-fillet-2d"),
            ToolKind::Chamfer2D => ducad_i18n::t!("status-prompt-chamfer-2d"),
            ToolKind::Revolve => {
                if self.selected.is_empty() {
                    ducad_i18n::t!("status-prompt-revolve-empty")
                } else {
                    match self.pending_points.len() {
                        0 => ducad_i18n::t!("status-prompt-revolve-p1", count = self.selected.len()),
                        _ => ducad_i18n::t!("status-prompt-revolve-p2"),
                    }
                }
            }
            ToolKind::CoincidentPick => match self.pending_point_refs.len() {
                0 => ducad_i18n::t!("status-prompt-coincident-0"),
                _ => ducad_i18n::t!("status-prompt-coincident-1"),
            },
            ToolKind::FixedPick => ducad_i18n::t!("status-prompt-fixed"),
            ToolKind::SymmetricPick => match self.symmetric_axis() {
                None => ducad_i18n::t!("status-prompt-symmetric-axis"),
                Some(_) => match self.pending_point_refs.len() {
                    0 => ducad_i18n::t!("status-prompt-symmetric-0"),
                    _ => ducad_i18n::t!("status-prompt-symmetric-1"),
                },
            },
            ToolKind::Measure => match self.pending_points.len() {
                0 => ducad_i18n::t!("status-prompt-measure-0"),
                _ => ducad_i18n::t!("status-prompt-measure-1"),
            },
            ToolKind::MeasureAngle => match self.pending_points.len() {
                0 => ducad_i18n::t!("status-prompt-measure-ang-0"),
                1 => ducad_i18n::t!("status-prompt-measure-ang-1"),
                _ => ducad_i18n::t!("status-prompt-measure-ang-2"),
            },
            ToolKind::Extrude => ducad_i18n::t!("status-prompt-extrude"),
            ToolKind::Loft => ducad_i18n::t!("status-prompt-loft"),
            ToolKind::Sweep => ducad_i18n::t!("status-prompt-sweep"),
            ToolKind::Helix => ducad_i18n::t!("status-prompt-helix"),
            ToolKind::Shell => ducad_i18n::t!("status-prompt-shell"),
            ToolKind::Rib => "Pilih body casing & garis tulang penguat, atur tebal & kedalaman, lalu tekan Enter".to_string(),
            ToolKind::DraftAngle => ducad_i18n::t!("status-prompt-draft"),
            ToolKind::SplitBody => "Pilih bidang pemotong (plane) & offset jarak, lalu tekan Enter atau klik Potong".to_string(),
            ToolKind::Pattern => ducad_i18n::t!("status-prompt-pattern"),
            ToolKind::Boolean => ducad_i18n::t!("status-prompt-boolean"),
            ToolKind::SectionView => ducad_i18n::t!("status-prompt-section"),
            ToolKind::ZebraInspection => ducad_i18n::t!("tool-zebra-stripes-desc"),
            ToolKind::DraftAnalysis => ducad_i18n::t!("tool-draft-analysis-desc"),
            ToolKind::HoleWizard => ducad_i18n::t!("tool-hole-wizard-desc"),
            ToolKind::DatumPlane => ducad_i18n::t!("status-prompt-datum-plane"),
            ToolKind::PenBezier => ducad_i18n::t!("tool-pen-bezier-desc"),
            ToolKind::NodeEdit => ducad_i18n::t!("tool-node-edit-desc"),
            ToolKind::ShapeBuilder => ducad_i18n::t!("tool-shape-builder-desc"),
            ToolKind::Eyedropper => ducad_i18n::t!("tool-eyedropper-desc"),
            ToolKind::Gradient => ducad_i18n::t!("tool-gradient-desc"),
            ToolKind::History => ducad_i18n::t!("status-prompt-history"),
        };
        let hint = match self.sketch_status_text() {
            Some(status) => format!("{status}  ·  {hint}"),
            None => hint,
        };
        match &self.last_snap {
            Some(snap) => format!("{hint}  ·  snap: {:?}", snap.kind),
            None => hint,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_non_toolbar_palette_command_is_in_the_burger_menu() {
        let app = DuCADApp::new_for_test();
        let actions = app.palette_actions();
        let groups = DuCADApp::topbar_command_groups(&actions);
        let mut seen: Vec<usize> = groups
            .iter()
            .flat_map(|g| g.items.iter().map(|c| c.index))
            .collect();
        seen.sort_unstable();
        let expected: Vec<usize> = actions
            .iter()
            .enumerate()
            .filter(|(_, (_, _, a))| !DuCADApp::is_hidden_in_burger_menu(*a))
            .map(|(i, _)| i)
            .collect();
        assert_eq!(seen, expected);
        for group in &groups {
            for cmd in &group.items {
                assert_eq!(cmd.label, actions[cmd.index].0);
            }
        }
    }

    /// Alat sketsa dan 3D sudah ada di toolbar; burger menu tidak boleh
    /// menampilkan submenu "Sketch Tools" / "3D Tools" lagi.
    #[test]
    fn burger_menu_hides_sketch_and_solid_groups() {
        let app = DuCADApp::new_for_test();
        let actions = app.palette_actions();
        let groups = DuCADApp::topbar_command_groups(&actions);
        for hidden in DuCADApp::BURGER_HIDDEN_GROUPS {
            assert!(
                groups.iter().all(|g| g.title != hidden.title()),
                "grup {:?} masih tampil di burger menu",
                hidden
            );
        }
        assert!(!groups.is_empty());
    }

    /// Import/Export sudah ada di submenu Import ▸ / Export ▸, jadi grup
    /// "File" di "All Commands" tidak boleh menggandakannya.
    #[test]
    fn burger_menu_file_group_has_no_import_export() {
        let app = DuCADApp::new_for_test();
        let actions = app.palette_actions();
        let groups = DuCADApp::topbar_command_groups(&actions);
        let file_group = groups
            .iter()
            .find(|g| g.title == PaletteGroup::File.title())
            .expect("grup File masih harus tampil (Dokumen Baru, Buka, Simpan)");
        for cmd in &file_group.items {
            let is_io = matches!(
                actions[cmd.index].2,
                PaletteAction::File(
                    FileOp::ImportStep
                        | FileOp::ImportStl
                        | FileOp::ImportDxf
                        | FileOp::ExportStep
                        | FileOp::ExportStl
                        | FileOp::ExportObj
                        | FileOp::ExportGlb
                        | FileOp::ExportDxf
                        | FileOp::ExportSvg
                        | FileOp::ExportPdf
                        | FileOp::ExportDrawingDxf
                        | FileOp::ExportDrawingSvg
                )
            );
            assert!(!is_io, "{} masih tampil di grup File", cmd.label);
        }
        assert!(file_group
            .items
            .iter()
            .any(|c| matches!(actions[c.index].2, PaletteAction::File(FileOp::New))));
    }

    #[test]
    fn palette_actions_are_sorted_by_group() {
        let app = DuCADApp::new_for_test();
        let groups: Vec<_> = app.palette_actions().iter().map(|a| a.2.group()).collect();
        assert!(groups.windows(2).all(|w| w[0] <= w[1]));
    }
}
