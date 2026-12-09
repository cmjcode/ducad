//! Panel Verify harus tergambar di setiap keadaan (kosong, berjalan, lulus,
//! gagal + regresi, galat muat) tanpa panic dan tanpa nama kunci terjemahan
//! mentah, dan yang gagal harus tampil sebelum yang lulus.

use ducad_ui::{
    RequirementStatusUi, VerdictUi, VerifyCounts, VerifyData, VerifyEvent, VerifyInputUi,
    VerifyPanel, VerifyPartSource, VerifyRegressionUi, VerifyRequirementUi, VerifyResultUi,
    VerifyRowStatus, VerifyRowUi, VerifyTab,
};

fn frame(ctx: &egui::Context, panel: &mut VerifyPanel, data: &VerifyData) -> Vec<String> {
    frame_with(ctx, panel, data, egui::RawInput::default()).0
}

fn frame_with(
    ctx: &egui::Context,
    panel: &mut VerifyPanel,
    data: &VerifyData,
    mut input: egui::RawInput,
) -> (Vec<String>, Option<VerifyEvent>) {
    input.screen_rect = Some(egui::Rect::from_min_size(
        egui::Pos2::ZERO,
        egui::vec2(1200.0, 900.0),
    ));
    let mut event = None;
    let mut out = ctx.run_ui(input, |ui| {
        event = panel.show(ui, data);
    });
    out.textures_delta.clear();
    let texts = out
        .shapes
        .into_iter()
        .filter_map(|cs| match cs.shape {
            egui::epaint::Shape::Text(t) => Some(t.galley.text().to_string()),
            _ => None,
        })
        .collect();
    (texts, event)
}

fn assert_no_raw_keys(texts: &[String]) {
    for t in texts {
        assert!(
            !t.starts_with("verify-") && !t.starts_with("palette-verify"),
            "kunci terjemahan mentah tampil: {t}"
        );
    }
}

fn row(status: VerifyRowStatus, label: &str, req: Option<&str>) -> VerifyRowUi {
    VerifyRowUi {
        status: Some(status),
        label: label.into(),
        reason: format!("ALASAN-{label}"),
        detail: format!("DETAIL-{label}"),
        measured: Some("3".into()),
        expected: Some("4".into()),
        reason_code: format!("KODE_{}", label.to_uppercase()),
        citation: None,
        requirement: req.map(Into::into),
        focusable: true,
    }
}

fn inputs() -> Vec<VerifyInputUi> {
    vec![VerifyInputUi {
        role: "part".into(),
        file: "PELAT-UJI.step".into(),
        sha256: "ab".repeat(32),
    }]
}

fn fail_result() -> VerifyResultUi {
    VerifyResultUi {
        generation: 1,
        verdict: VerdictUi::Fail,
        counts: VerifyCounts {
            pass: 1,
            fail: 1,
            error: 0,
            warn: 1,
            regression: 1,
        },
        checks: vec![
            row(VerifyRowStatus::Pass, "lulus-a", Some("R1")),
            row(VerifyRowStatus::Warning, "peringatan-b", None),
            row(VerifyRowStatus::Fail, "gagal-c", Some("R2")),
        ],
        requirements: vec![
            VerifyRequirementUi {
                id: "R1".into(),
                text: "PERSYARATAN-SATU".into(),
                status: RequirementStatusUi::Pass,
                checks: vec![0],
            },
            VerifyRequirementUi {
                id: "R2".into(),
                text: "PERSYARATAN-DUA".into(),
                status: RequirementStatusUi::Fail,
                checks: vec![2],
            },
            VerifyRequirementUi {
                id: "R3".into(),
                text: "PERSYARATAN-TIGA".into(),
                status: RequirementStatusUi::Untested,
                checks: vec![],
            },
        ],
        regression: Some(vec![VerifyRegressionUi {
            body: "plate".into(),
            metric: "METRIK-VOLUME".into(),
            baseline: "1000".into(),
            revision: "980".into(),
            limit: "0.5 %".into(),
            violation: true,
            message: "volume -2 %".into(),
        }]),
        op_changes: vec!["OP-BERUBAH".into()],
        not_checked: vec!["TIDAK-DIPERIKSA".into()],
        scope: "LINGKUP-LAPORAN".into(),
        inputs: inputs(),
        import_notes: vec!["CATATAN-IMPOR".into()],
        error_message: None,
        stale: false,
        duration_s: 1.25,
    }
}

fn data_with(result: Option<VerifyResultUi>) -> VerifyData {
    VerifyData {
        part_source: VerifyPartSource::File,
        open_model_label: "MODEL-TERBUKA".into(),
        part_file: Some("PELAT-UJI.step".into()),
        spec_file: Some("SPEC-UJI.verify.json".into()),
        spec_note: Some("RINGKASAN-SPEC".into()),
        result,
        ..VerifyData::default()
    }
}

fn has(texts: &[String], needle: &str) -> bool {
    texts.iter().any(|t| t.contains(needle))
}

fn pos(texts: &[String], needle: &str) -> usize {
    texts
        .iter()
        .position(|t| t.contains(needle))
        .unwrap_or_else(|| panic!("'{needle}' tidak tampil: {texts:?}"))
}

#[test]
fn empty_panel_explains_what_to_do() {
    let ctx = egui::Context::default();
    let mut panel = VerifyPanel::default();
    let data = VerifyData {
        open_model_label: "MODEL-TERBUKA".into(),
        blocked_reason: Some("ALASAN-TERBLOKIR".into()),
        ..VerifyData::default()
    };
    let texts = frame(&ctx, &mut panel, &data);
    assert!(has(&texts, "MODEL-TERBUKA"));
    assert!(has(&texts, "ALASAN-TERBLOKIR"), "alasan tombol nonaktif harus tampil");
    assert_no_raw_keys(&texts);
}

#[test]
fn running_shows_cancel_and_hides_result() {
    let ctx = egui::Context::default();
    let mut panel = VerifyPanel::default();
    let mut data = data_with(Some(fail_result()));
    data.running = Some(75.0);
    let texts = frame(&ctx, &mut panel, &data);
    assert!(has(&texts, "75"));
    assert!(!has(&texts, "ALASAN-gagal-c"), "hasil lama disembunyikan saat berjalan");
    assert_no_raw_keys(&texts);
}

#[test]
fn failing_result_puts_failures_first_and_folds_passes() {
    let ctx = egui::Context::default();
    let mut panel = VerifyPanel::default();
    let data = data_with(Some(fail_result()));
    let texts = frame(&ctx, &mut panel, &data);
    // Tab awal: persyaratan; yang gagal di atas yang belum diuji dan lulus.
    assert_eq!(panel.tab, VerifyTab::Requirements);
    assert!(pos(&texts, "PERSYARATAN-DUA") < pos(&texts, "PERSYARATAN-TIGA"));
    assert!(pos(&texts, "PERSYARATAN-TIGA") < pos(&texts, "PERSYARATAN-SATU"));
    // Alasan + terukur/harapan + kode alasan check yang gagal tampil.
    assert!(has(&texts, "ALASAN-gagal-c"));
    assert!(has(&texts, "KODE_GAGAL-C"));
    assert!(has(&texts, "3") && has(&texts, "4"));
    // Check lulus terlipat.
    assert!(!has(&texts, "ALASAN-lulus-a") && !texts.iter().any(|t| t == "lulus-a"));
    assert_no_raw_keys(&texts);

    // Tab Check: gagal sebelum peringatan.
    panel.tab = VerifyTab::Checks;
    let texts = frame(&ctx, &mut panel, &data);
    assert!(pos(&texts, "ALASAN-gagal-c") < pos(&texts, "ALASAN-peringatan-b"));
    panel.show_passed = true;
    let texts = frame(&ctx, &mut panel, &data);
    assert!(texts.iter().any(|t| t == "lulus-a"), "lulus tampil setelah dibuka");

    // Tab Regresi dan Cakupan.
    panel.tab = VerifyTab::Regression;
    let texts = frame(&ctx, &mut panel, &data);
    assert!(has(&texts, "METRIK-VOLUME (plate)"));
    assert!(has(&texts, "OP-BERUBAH"));
    panel.tab = VerifyTab::Scope;
    let texts = frame(&ctx, &mut panel, &data);
    for s in ["LINGKUP-LAPORAN", "TIDAK-DIPERIKSA", "CATATAN-IMPOR", "PELAT-UJI.step"] {
        assert!(has(&texts, s), "{s}");
    }
    assert_no_raw_keys(&texts);
}

#[test]
fn new_result_resets_tab_and_regression_only_opens_regression() {
    let ctx = egui::Context::default();
    let mut panel = VerifyPanel::default();
    let mut r = fail_result();
    r.generation = 7;
    r.counts.fail = 0;
    r.checks.retain(|c| c.status() != VerifyRowStatus::Fail);
    r.requirements.clear();
    frame(&ctx, &mut panel, &data_with(Some(r)));
    assert_eq!(panel.tab, VerifyTab::Regression);
}

#[test]
fn pass_and_load_error_render() {
    let ctx = egui::Context::default();
    let mut panel = VerifyPanel::default();
    let mut pass = fail_result();
    pass.generation = 2;
    pass.verdict = VerdictUi::Pass;
    pass.counts = VerifyCounts {
        pass: 3,
        ..VerifyCounts::default()
    };
    for c in &mut pass.checks {
        c.status = Some(VerifyRowStatus::Pass);
    }
    pass.regression = None;
    pass.stale = true;
    let texts = frame(&ctx, &mut panel, &data_with(Some(pass)));
    assert!(has(&texts, "3"));
    assert_no_raw_keys(&texts);

    let err = VerifyResultUi {
        generation: 3,
        verdict: VerdictUi::Error,
        counts: VerifyCounts::default(),
        checks: vec![],
        requirements: vec![],
        regression: None,
        op_changes: vec![],
        not_checked: vec!["TIDAK-DIPERIKSA".into()],
        scope: "LINGKUP-LAPORAN".into(),
        inputs: inputs(),
        import_notes: vec![],
        error_message: Some("PESAN-GALAT-MUAT".into()),
        stale: false,
        duration_s: 0.1,
    };
    let texts = frame(&ctx, &mut panel, &data_with(Some(err)));
    assert_eq!(panel.tab, VerifyTab::Scope);
    assert!(has(&texts, "PESAN-GALAT-MUAT"));
    assert_no_raw_keys(&texts);
}

#[test]
fn every_language_renders_without_raw_keys() {
    for lang in [ducad_i18n::Language::En, ducad_i18n::Language::Id] {
        ducad_i18n::set_language(lang);
        let ctx = egui::Context::default();
        let mut panel = VerifyPanel::default();
        panel.show_advanced = true;
        let data = data_with(Some(fail_result()));
        for tab in [
            VerifyTab::Requirements,
            VerifyTab::Checks,
            VerifyTab::Regression,
            VerifyTab::Scope,
        ] {
            frame(&ctx, &mut panel, &data);
            panel.tab = tab;
            assert_no_raw_keys(&frame(&ctx, &mut panel, &data));
        }
    }
}
