//! Komponen UI bersama DUCAD bergaya Shapr3D (Floating Canvas-First UI):
//! - Tema Liquid Glass gelap & token warna Shapr3D (`theme`; material di crate `ducad-glass`)
//! - Interactive 3D ViewCube & Orientation Gizmo (`viewcube`)
//! - Bilah alat vertikal mengambang di sisi kiri (`left_toolbar`)
//! - Outliner drawer pohon item (`items_drawer`)
//! - Pohon fitur parametrik (`feature_tree_drawer`)
//! - Modular tool popups pojok kanan bawah (`tool_popups`)
//! - Baris ikon constraint di context bar bawah (`constraint_strip`)
//! - In-Canvas HUD & Dimension Pills (`canvas_hud`)
//! - Modern top bar & title header (`top_bar`)
//! - Command palette (`command_palette`)

// Prinsip "jangan pernah crash" (ADR 0009): tidak ada unwrap/expect/panic di
// kode produksi; modul tes dikecualikan.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::todo, clippy::unimplemented)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]
pub mod account_drawer;
pub mod assembly_drawer;
pub mod canvas_hud;
pub mod chat_panel;
pub mod brief_studio;
pub mod checks_panel;
pub mod verify_panel;
pub mod review_panel;
pub mod mass_properties_panel;
pub mod industry_panel;
pub mod sim_panel;
pub mod cmf_drawer;
pub mod command_palette;
pub mod constraint_strip;
pub mod bottom_sheet;
pub mod compact_keyboard;
pub mod context_bar;
pub mod datum_hud;
pub mod drawing_sheet_view;
pub mod assist_dialog;
pub mod error_card;
pub mod proposal_card;
pub mod feature_tree_drawer;
pub mod history_drawer;
pub mod sketch_hud;
pub mod items_drawer;
pub mod layout;
pub mod left_toolbar;
pub mod onboarding;
pub mod lighting_drawer;
pub mod planes_drawer;
pub mod revolve_dialog;
pub mod theme;
pub mod tool_guides;
pub mod tool_popups;
pub mod touch;
pub mod touch_keys;
pub mod top_bar;
pub mod vector;
pub mod ui_lock;
pub mod viewcube;

pub use vector::{
    ColorPickerAction, ColorPickerState, LayersPanelEvent, LayersPanelState,
    PropertiesPanelEvent, PropertiesPanelState, PropertyVal, StyleDiff, SwatchManager,
};

pub use account_drawer::{paint_avatar, AccountAvatar, AccountDrawer, AccountDrawerEvent, CloudView};
pub use assembly_drawer::{AssemblyDrawer, AssemblyDrawerEvent};
pub use canvas_hud::{
    BooleanHudAction, BooleanOpKind, CanvasHud, CanvasHudEvent, ChainHudAction, DatumPlaneHudAction,
    DatumPlaneMode, DatumPlanePicks,
    DraftHudAction, DraftInspectionHudAction, DraftPullDir, GizmoConfirmAction, LoftHudAction,
    MateHudAction, StatusLevel, StatusMessage,
    PatternAxisPreset, PatternHudAction, PatternKind, PolygonHudAction, RenamePopupEvent,
    RevolveHudAction, RibHudAction, RoundingHudAction, RoundingHudStyle, ShellHudAction,
    SlotHudAction, SplitHudAction, SplitMode, SplitPlaneKind, StudioHudAction,
    StudioLightingPresetUi, SweepHudAction, ZebraHudAction,
};
pub use chat_panel::{
    ChatItem, ChatPanel, ChatPanelEvent, ChatPanelState, ChatProviderForm, ChatRole, CliFormProfile,
    CliMeta,
};
pub use checks_panel::{checks_summary, CheckRowStatus, CheckRowUi, ChecksPanel, ChecksPanelEvent};
pub use verify_panel::{
    short_sha, RequirementStatusUi, VerdictUi, VerifyCounts, VerifyData, VerifyEvent,
    VerifyInputUi, VerifyPanel, VerifyPartSource, VerifyRegressionUi, VerifyRequirementUi,
    VerifyResultUi, VerifyRowStatus, VerifyRowUi, VerifyTab,
};
pub use brief_studio::{
    BriefLogUi, BriefMark, BriefPhase, BriefStage, BriefStepState, BriefStepUi, BriefStudio,
    BriefStudioData, BriefStudioEvent, BriefStudioState, SceneView, BRIEF_PROCESSES,
};
pub use review_panel::{
    ReviewItemUi, ReviewPanel, ReviewPanelData, ReviewPanelEvent, ReviewRedlineUi,
    ReviewRequirementUi, ReviewRevisionUi, ReviewStage, ReviewTrace,
};
pub use industry_panel::{
    stackup_of, valid_op_id, AdvStudyDraft, AdvStudyKind, CouplingKindUi, IndConfigRow,
    IndSheetRow, IndStudyRow, IndustryData, IndustryEvent, IndustryPanel, IndustryTab,
    SheetEdgesUi, SheetFeatureUi, StackLinkUi, ThermalBcDraft, ThermalBcUi,
};
pub use sim_panel::{
    turbo_color, FixtureDraft, FixtureKindUi, LoadDraft, LoadKindUi, SimOverlayUi, SimPanel,
    SimPanelData, SimPanelEvent, SimResultUi, SimRunStatus, SimStudyRow, StudyDraft,
};
pub use mass_properties_panel::{
    mass_table_rows, mass_table_text, MassLengthUnit, MassPanelData, MassPanelEvent,
    MassPropertiesPanel, MassUnit,
};
pub use cmf_drawer::{CmfDrawer, CmfDrawerEvent};
pub use command_palette::{CommandPalette, PaletteEntry};
pub use compact_keyboard::{CompactKeyboard, CompactKeyboardOutput, KeyboardLayout};
pub use constraint_strip::{ConstraintAction, ConstraintStrip};
pub use context_bar::{ContextAction, ContextActionBar, VectorExtrudeBarState};
pub use sketch_hud::{InkHudState, InkHudTool, SketchHud, SketchHudEvent};
pub use drawing_sheet_view::{DrawingSheetEvent, DrawingSheetView, DrawingSheetViewState};
pub use assist_dialog::{AssistDialog, AssistDialogEvent, AssistDialogState};
pub use error_card::{ErrorCard, ErrorCardEvent, ErrorCardState};
pub use proposal_card::{ProposalCard, ProposalCardEvent, ProposalCardState};
pub use feature_tree_drawer::{FeatureTreeDrawer, FeatureTreeEvent, OplogRowInfo, TimelineInfo};
pub use history_drawer::{ActivityItemInfo, ActivityKindUi};
pub use items_drawer::{
    BodyItemInfo, Entity2dItemInfo, ItemsDrawer, ItemsDrawerEvent, ItemsDrawerTab,
    VectorDrawerContext,
};
pub use left_toolbar::{
    phone_row, rail_button_side, rail_scroll, rail_square_btn, rail_square_btn_enabled, LeftToolbar, ToolbarEvent,
    ToolbarTool,
};
pub use lighting_drawer::{
    LightingDrawer, LightingDrawerEvent, PhotoPanelUi, PHOTO_ENVIRONMENT_KEYS,
};
pub use onboarding::{
    Onboarding, OnboardingChapter, OnboardingEvent, OnboardingGoal, OnboardingState,
    OnboardingStep, OnboardingStepKind, OnboardingTarget, OverviewPage, MOD_KEY,
    PALETTE_DEMO_COMMAND, STEPS as ONBOARDING_STEPS,
};
pub use datum_hud::{
    DatumAxisMode, DatumKind, DatumPointMode, DatumRefHudAction, DatumRefHudInput,
};
pub use planes_drawer::{DatumItemInfo, PlaneItemInfo, PlanesDrawer, PlanesDrawerEvent};
pub use revolve_dialog::{
    AlertModal, AlertModalState, RevolveAxisPreset, RevolveDialog, RevolveDialogEvent,
    RevolveDialogState,
};
pub use theme::{
    apply as apply_theme, apply_with_touch, card_frame, dimension_pill_frame, glass_frame,
    pill_frame, popup_frame, toolbar_frame, glass_menu, glass_window, ThemeMode, ACCENT_BLUE, ACCENT_GREEN, ACCENT_ORANGE, ACCENT_PURPLE, BG_CANVAS,
    BG_CARD_DARK, BG_HOVER_DARK, BG_PANEL_DARK, BG_POPUP_DARK, BORDER_SUBTLE, BOTTOM_RIGHT_PANEL_WIDTH,
    ICON_SIZE_DEFAULT, MIN_TOUCH_TARGET, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
    TOUCH_TARGET_IPAD,
};
// Material Liquid Glass (crate `ducad-glass`): aplikasi memasang backdrop GPU
// dan mengisi `GlassRuntime`; widget di sini cukup memakai `glass_frame()`.
pub use ducad_glass::{
    runtime as glass_runtime, set_runtime as set_glass_runtime, GlassFrame, GlassMaterial,
    GlassMode, GlassPreset, GlassRuntime,
};
pub use tool_guides::ToolGuides;
pub use tool_popups::{
    render_bottom_right_panel_custom, render_bottom_right_popup, DraftAnalysisPopup,
    DraftPopupState, HelixPopup, HelixPopupState, HelixPreset, HelixSectionType, HistoryPopup,
    HistoryPopupState, HoleOperationMode, HolePopup, HolePopupState, TextPopup, TextPopupState,
    ToolPopupEvent,
};
pub use tool_popups::body_tools_popup::{
    snap_angle_15, BodyToolEvent, BodyToolsPopup, MirrorBodyPopupState, MirrorPlaneChoice,
    PrimitiveKind, PrimitivePopupState, RotateAxisChoice, RotateBodyPopupState,
};
pub use top_bar::{
    TopBar, TopBarCommand, TopBarCommandGroup, TopBarEvent, TopBarFileOp, TopBarPanel, TopBarState,
    TopBarZoom, ZOOM_PRESETS, ZOOM_STEP, format_zoom_percent,
};
pub use bottom_sheet::{dialog_width, panel_width, settle, BottomSheet, Detent, FitPhone, PhoneOverlay};
pub use layout::{layout_class, touch_target, ChromeLayout, LayoutClass};
pub use touch_keys::{
    alt_clicked, angle_held, extend_held, key_hint_text, release_hidden, show_touch_keys,
    strip_key_hints, NudgeDir, StickyKeys, TouchKey,
};
pub use touch::{TapResponse, TouchDesignConfig, TouchDesignMode};
pub use ui_lock::{chrome_enabled, set_ui_lock, tool_panel_enabled, ui_lock_flags, UiLockFlags};
pub use viewcube::{ViewCube, ViewCubeAction};
pub use ducad_i18n::{current_language, set_language, t, Language};
