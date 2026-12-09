//! Tes integrasi gerbang verifikasi (`ducad-cli verify`, PLAN_GERBANG_VERIFIKASI).
//!
//! Fixture STEP di `tests/verify-corpus/fixtures` dibuat CadQuery lewat
//! `tests/verify-corpus/generate.py --small` (OpenCascade = CAD lain), jadi
//! tes ini juga menguji impor STEP asing.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

const FIX: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/verify-corpus/fixtures");
const PLATE_OPS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../ducad-engine/tests/fixtures/plate.ops.json"
);

fn cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ducad-cli"))
        .args(args)
        .env("DUCAD_LANG", "en")
        .output()
        .unwrap()
}

fn fx(name: &str) -> String {
    format!("{FIX}/{name}")
}

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ducad-verify-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

fn json_file(p: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn stdout_json(o: &Output) -> Value {
    serde_json::from_slice(&o.stdout).unwrap_or_else(|e| {
        panic!(
            "stdout is not JSON ({e}): {}\nstderr: {}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        )
    })
}

fn codes(report: &Value) -> Vec<String> {
    report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["status"] != "pass")
        .map(|c| c["reason_code"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn foreign_step_passes_and_report_is_byte_identical() {
    let (a, b) = (tmpdir("det-a"), tmpdir("det-b"));
    for d in [&a, &b] {
        let o = cli(&[
            "verify",
            &fx("plate-1-ok.step"),
            "--spec",
            &fx("plate-1.verify.json"),
            "--out",
            s(d),
        ]);
        assert_eq!(
            o.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&o.stdout)
        );
    }
    let ra = std::fs::read(a.join("verify-report.json")).unwrap();
    let rb = std::fs::read(b.join("verify-report.json")).unwrap();
    assert_eq!(ra, rb, "same inputs must give byte-identical reports");
    assert_eq!(
        std::fs::read(a.join("verify-report.md")).unwrap(),
        std::fs::read(b.join("verify-report.md")).unwrap()
    );
    let r = json_file(&a.join("verify-report.json"));
    assert_eq!(r["schema"], "ducad.verify-report/1");
    assert_eq!(r["verdict"], "pass");
    assert_eq!(r["part"]["format"], "step");
    assert_eq!(r["part"]["import"]["solids"], 1);
    let part = &r["inputs"][0];
    assert_eq!(part["role"], "part");
    assert_eq!(part["file"], "plate-1-ok.step");
    assert_eq!(part["sha256"].as_str().unwrap().len(), 64);
    // Semua persyaratan tertelusur dan lulus.
    for q in r["requirements"].as_array().unwrap() {
        assert_eq!(q["status"], "pass", "{q}");
    }
    // Kalimat lingkup dan daftar "tidak diperiksa" selalu ada.
    assert!(r["scope"]["en"]
        .as_str()
        .unwrap()
        .contains("not a guarantee"));
    assert!(!r["not_checked"].as_array().unwrap().is_empty());
}

#[test]
fn every_fixture_matches_its_expected_verdict() {
    let manifest = json_file(Path::new(&fx("manifest.json")));
    for m in manifest.as_array().unwrap() {
        let file = m["file"].as_str().unwrap();
        let o = cli(&[
            "verify",
            &fx(file),
            "--spec",
            &fx(m["spec"].as_str().unwrap()),
            "--json",
        ]);
        let r = stdout_json(&o);
        let want = m["expect"].as_str().unwrap();
        assert_eq!(r["verdict"], want, "{file}: {}", codes(&r).join(","));
        assert_eq!(
            o.status.code(),
            Some(if want == "pass" { 0 } else { 3 }),
            "{file}"
        );
    }
}

#[test]
fn dropped_hole_fails_with_stable_reason_codes() {
    let o = cli(&[
        "verify",
        &fx("plate-1-drop_hole.step"),
        "--spec",
        &fx("plate-1.verify.json"),
        "--json",
    ]);
    assert_eq!(o.status.code(), Some(3));
    let r = stdout_json(&o);
    let c = codes(&r);
    assert!(c.contains(&"HOLE_PATTERN_MISMATCH".to_string()), "{c:?}");
    assert!(
        c.contains(&"HOLE_MISSING_OR_MISPLACED".to_string()),
        "{c:?}"
    );
    // Persyaratan lubang gagal, persyaratan ukuran tetap lulus.
    let reqs = r["requirements"].as_array().unwrap();
    assert_eq!(reqs[0]["status"], "pass");
    assert_eq!(reqs[1]["status"], "fail");
    // Lokasi lubang yang hilang dilaporkan.
    let missing = r["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "hole-4")
        .unwrap();
    assert!(missing["location"].is_array());
}

#[test]
fn unreadable_part_is_error_not_pass() {
    let d = tmpdir("broken");
    let bad = d.join("broken.step");
    std::fs::write(
        &bad,
        "ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n",
    )
    .unwrap();
    let o = cli(&[
        "verify",
        s(&bad),
        "--spec",
        &fx("plate-1.verify.json"),
        "--out",
        s(&d),
    ]);
    assert_eq!(o.status.code(), Some(1));
    let r = json_file(&d.join("verify-report.json"));
    assert_eq!(r["verdict"], "error");
    assert!(r["error"]["message"].is_string());
    assert!(r["checks"].as_array().unwrap().is_empty());
}

#[test]
fn bad_spec_is_usage_error() {
    let d = tmpdir("badspec");
    let spec = d.join("x.verify.json");
    std::fs::write(
        &spec,
        r#"{"schema":"ducad.verify/1","units":"in","checks":[]}"#,
    )
    .unwrap();
    let o = cli(&["verify", &fx("plate-1-ok.step"), "--spec", s(&spec)]);
    assert_eq!(o.status.code(), Some(2));
    std::fs::write(
        &spec,
        r#"{"schema":"ducad.verify/1","rule_packs":["no-such-pack"]}"#,
    )
    .unwrap();
    let o = cli(&["verify", &fx("plate-1-ok.step"), "--spec", s(&spec)]);
    assert_eq!(o.status.code(), Some(2));
}

fn regression_spec(d: &Path) -> PathBuf {
    let spec = d.join("reg.verify.json");
    std::fs::write(
        &spec,
        r#"{"schema":"ducad.verify/1","regression":{"volume_pct":0.5,"bbox_mm":0.05}}"#,
    )
    .unwrap();
    spec
}

#[test]
fn regression_gate_on_foreign_step() {
    let d = tmpdir("reg-step");
    let spec = regression_spec(&d);
    let same = cli(&[
        "verify",
        &fx("plate-1-benign.step"),
        "--spec",
        s(&spec),
        "--baseline",
        &fx("plate-1-ok.step"),
        "--json",
    ]);
    // Chamfer 0,5 mm mengubah volume < 0,5 % dan tidak mengubah bbox/lubang.
    assert_eq!(
        same.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&same.stdout)
    );
    let o = cli(&[
        "verify",
        &fx("plate-1-drop_hole.step"),
        "--spec",
        s(&spec),
        "--baseline",
        &fx("plate-1-ok.step"),
        "--json",
    ]);
    assert_eq!(o.status.code(), Some(3));
    let r = stdout_json(&o);
    assert_eq!(r["inputs"][2]["role"], "baseline");
    let bad: Vec<&str> = r["regression"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["violation"] == true)
        .map(|i| i["metric"].as_str().unwrap())
        .collect();
    // Lubang yang hilang menambah volume (+1,5 %) dan mengubah inventaris
    // lubang; kotak pembatas tetap.
    assert_eq!(bad, vec!["volume", "holes"], "{r}");
    assert_eq!(r["summary"]["regression"], 2);
}

#[test]
fn regression_gate_on_ops_file_reports_param_change() {
    let d = tmpdir("reg-ops");
    let spec = regression_spec(&d);
    let text = std::fs::read_to_string(PLATE_OPS).unwrap();
    let rev = d.join("plate-t9.ops.json");
    std::fs::write(&rev, text.replace("\"t\": 8", "\"t\": 9")).unwrap();
    let o = cli(&[
        "verify",
        s(&rev),
        "--spec",
        s(&spec),
        "--baseline",
        PLATE_OPS,
        "--json",
    ]);
    assert_eq!(o.status.code(), Some(3));
    let r = stdout_json(&o);
    assert_eq!(r["part"]["format"], "ops");
    let bad: Vec<&str> = r["regression"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["violation"] == true)
        .map(|i| i["metric"].as_str().unwrap())
        .collect();
    assert!(bad.contains(&"volume") && bad.contains(&"bbox"), "{bad:?}");
    let changes = r["regression"]["op_changes"].as_array().unwrap();
    assert!(
        changes
            .iter()
            .any(|c| c.as_str().unwrap().starts_with("param t")),
        "{changes:?}"
    );
}

#[test]
fn intent_checks_on_native_ops_part() {
    let d = tmpdir("ops-intent");
    let spec = d.join("plate.verify.json");
    std::fs::write(
        &spec,
        r#"{"schema":"ducad.verify/1","checks":[
            {"id":"pattern","check":"hole_pattern","body":"*","diameter":5.5,"count":4,
             "spacing":20,"tol":0.1,"through":true},
            {"id":"top","check":"planar_face_at","body":"*","normal":[0,0,1],
             "through":[0,0,8],"min_area":100},
            {"id":"sym-x","check":"symmetry","body":"*","axis":"x"},
            {"id":"hole-gap","check":"feature_distance","body":"*",
             "a":{"hole":{"diameter":5.5,"near":[-20,-10,0],"tol":0.1}},
             "b":{"hole":{"diameter":5.5,"near":[20,-10,0],"tol":0.1}},"expect":40}
        ]}"#,
    )
    .unwrap();
    let o = cli(&["verify", PLATE_OPS, "--spec", s(&spec), "--json"]);
    let r = stdout_json(&o);
    assert_eq!(r["verdict"], "pass", "{}", codes(&r).join(","));
    assert_eq!(o.status.code(), Some(0));
}

#[test]
fn signed_report_round_trip_and_tamper() {
    let d = tmpdir("attest");
    let keys = d.join("keys");
    std::fs::create_dir_all(&keys).unwrap();
    let k = cli(&["keygen", s(&keys.join("ci"))]);
    assert_eq!(
        k.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&k.stderr)
    );
    assert_eq!(
        cli(&["keygen", s(&keys.join("ci"))]).status.code(),
        Some(2),
        "no overwrite"
    );
    let out = d.join("out");
    let o = cli(&[
        "verify",
        &fx("plate-1-ok.step"),
        "--spec",
        &fx("plate-1.verify.json"),
        "--out",
        s(&out),
        "--sign",
        s(&keys.join("ci.key")),
    ]);
    assert_eq!(o.status.code(), Some(0));
    let report = out.join("verify-report.json");
    let pubkey = keys.join("ci.pub");
    let ok = cli(&[
        "verify",
        "--check-attestation",
        s(&report),
        "--pubkey",
        s(&pubkey),
        &fx("plate-1-ok.step"),
    ]);
    assert_eq!(
        ok.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&ok.stdout)
    );
    let v = stdout_json(&ok);
    assert_eq!(v["valid"], true);
    assert_eq!(v["trusted_key"], true);
    assert_eq!(v["part_matches"], true);
    assert_eq!(v["verdict"], "pass");
    // Berkas part lain: hash tidak cocok.
    let other = cli(&[
        "verify",
        "--check-attestation",
        s(&report),
        "--pubkey",
        s(&pubkey),
        &fx("plate-1-drop_hole.step"),
    ]);
    assert_eq!(other.status.code(), Some(3));
    // Laporan diubah: tanda tangan tidak sah.
    let text = std::fs::read_to_string(&report).unwrap();
    std::fs::write(&report, text.replacen("\"pass\"", "\"fail\"", 1)).unwrap();
    let bad = cli(&[
        "verify",
        "--check-attestation",
        s(&report),
        "--pubkey",
        s(&pubkey),
    ]);
    assert_eq!(bad.status.code(), Some(3));
    assert_eq!(stdout_json(&bad)["valid"], false);
}

#[test]
fn package_is_built_only_on_pass() {
    let d = tmpdir("package");
    let o = cli(&[
        "verify",
        &fx("plate-1-ok.step"),
        "--spec",
        &fx("plate-1.verify.json"),
        "--out",
        s(&d),
        "--package",
    ]);
    assert_eq!(
        o.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let pkg = d.join("package");
    for f in [
        "plate-1-ok.step",
        "plate-1-ok-drawing.pdf",
        "plate-1-ok-bom.csv",
        "verify-report.json",
        "verify-report.md",
    ] {
        assert!(pkg.join(f).exists(), "missing {f}");
    }
    let d2 = tmpdir("package-fail");
    let o = cli(&[
        "verify",
        &fx("plate-1-drop_hole.step"),
        "--spec",
        &fx("plate-1.verify.json"),
        "--out",
        s(&d2),
        "--package",
    ]);
    assert_eq!(o.status.code(), Some(3));
    assert!(
        !d2.join("package").exists(),
        "no package for a failing part"
    );
}

#[test]
fn report_matches_published_schema_keys() {
    let o = cli(&["schema", "--verify-report"]);
    assert_eq!(o.status.code(), Some(0));
    let schema = stdout_json(&o);
    let props = schema["properties"].as_object().unwrap();
    let o = cli(&[
        "verify",
        &fx("plate-1-drop_hole.step"),
        "--spec",
        &fx("plate-1.verify.json"),
        "--json",
    ]);
    let r = stdout_json(&o);
    for k in r.as_object().unwrap().keys() {
        assert!(
            props.contains_key(k),
            "report key '{k}' missing from schema"
        );
    }
    for k in schema["required"].as_array().unwrap() {
        assert!(
            r.get(k.as_str().unwrap()).is_some(),
            "required key {k} missing"
        );
    }
    let spec = stdout_json(&cli(&["schema", "--verify-spec"]));
    assert!(spec["properties"]["checks"].is_object());
}

#[test]
fn timeout_exits_with_code_5() {
    let o = cli(&[
        "verify",
        &fx("bracket-1-ok.step"),
        "--spec",
        &fx("bracket-1.verify.json"),
        "--timeout",
        "0",
    ]);
    assert_eq!(o.status.code(), Some(5));
}

/// GUI memanggil `verify_bytes` + `report_files`; berkasnya harus identik
/// byte dengan `ducad-cli verify --out` untuk masukan yang sama.
#[test]
fn engine_bytes_path_matches_cli_files() {
    use ducad_engine::verify::{report_files, verify_bytes, NamedBytes, VerifyRequest};
    let named = |p: &str| NamedBytes {
        name: Path::new(p).file_name().unwrap().to_str().unwrap().to_string(),
        bytes: std::fs::read(p).unwrap(),
    };
    for (part, baseline) in [
        ("plate-1-ok.step", None),
        ("plate-1-drop_hole.step", Some("plate-1-ok.step")),
    ] {
        let d = tmpdir(&format!("bytes-{part}"));
        let mut args = vec![
            "verify".to_string(),
            fx(part),
            "--spec".into(),
            fx("plate-1.verify.json"),
            "--out".into(),
            s(&d).to_string(),
        ];
        if let Some(b) = baseline {
            args.extend(["--baseline".to_string(), fx(b)]);
        }
        let argv: Vec<&str> = args.iter().map(String::as_str).collect();
        cli(&argv);
        let report = verify_bytes(&VerifyRequest {
            part: named(&fx(part)),
            spec: named(&fx("plate-1.verify.json")),
            baseline: baseline.map(|b| named(&fx(b))),
        })
        .unwrap();
        let (json, md) = report_files(&report).unwrap();
        assert_eq!(
            json,
            std::fs::read_to_string(d.join("verify-report.json")).unwrap(),
            "{part}"
        );
        assert_eq!(
            md,
            std::fs::read_to_string(d.join("verify-report.md")).unwrap(),
            "{part}"
        );
    }
    // Part rusak: laporan `error`, bukan Err.
    let r = verify_bytes(&VerifyRequest {
        part: NamedBytes {
            name: "broken.step".into(),
            bytes: b"ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n".to_vec(),
        },
        spec: named(&fx("plate-1.verify.json")),
        baseline: None,
    })
    .unwrap();
    assert_eq!(r.verdict, ducad_engine::verify::Verdict::Error);
    // Spec rusak: Err.
    assert!(verify_bytes(&VerifyRequest {
        part: named(&fx("plate-1-ok.step")),
        spec: NamedBytes { name: "x.verify.json".into(), bytes: b"{}".to_vec() },
        baseline: None,
    })
    .is_err());
}
