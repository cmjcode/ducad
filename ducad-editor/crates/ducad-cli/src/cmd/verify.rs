//! `ducad-cli verify` (PLAN_GERBANG_VERIFIKASI): gerbang verifikasi part.
//!
//! ```text
//! ducad-cli verify PART --spec SPEC.verify.json [--baseline PART] [--out DIR]
//!                  [--json] [--sign KEY] [--package] [--timeout SECS]
//! ducad-cli verify --check-attestation REPORT [--sig SIG] [--pubkey PUB] [PART]
//! ducad-cli keygen PREFIX
//! ```
//!
//! Kode keluar: 0 lulus · 1 part/baseline gagal dimuat (laporan `error`
//! tetap ditulis) · 2 salah pakai · 3 vonis gagal / atestasi tidak sah ·
//! 5 batas waktu terlampaui.

use std::path::{Path, PathBuf};

use ducad_engine::verify::{
    run_verify, InputDigest, StepImportInfo, VerifyInput, VerifyReport, VerifySpec,
};
use ducad_engine::{OpError, Session};
use serde_json::Value;

use super::{print_json, write_json};
use crate::attest;
use crate::{CliError, CliResult, Exit};

#[derive(clap::Args)]
pub struct Args {
    /// Part to verify: `.ducad`, `.ops.json`, `.step` or `.stp`.
    #[arg(required_unless_present = "check_attestation")]
    part: Option<PathBuf>,
    /// Verify spec (`ducad.verify/1` JSON).
    #[arg(long, required_unless_present = "check_attestation")]
    spec: Option<PathBuf>,
    /// Earlier revision of the part; enables the regression gate.
    #[arg(long)]
    baseline: Option<PathBuf>,
    /// Write `verify-report.json` and `verify-report.md` (and the signature/package) here.
    #[arg(long)]
    out: Option<PathBuf>,
    /// Print the full report JSON to stdout.
    #[arg(long)]
    json: bool,
    /// Sign the report with this Ed25519 key (`ducad-cli keygen`); needs `--out`.
    #[arg(long, requires = "out")]
    sign: Option<PathBuf>,
    /// On pass, also build a release package (STEP, drawing PDF, BOM) into `<out>/package`.
    #[arg(long, requires = "out")]
    package: bool,
    /// Abort with exit code 5 after this many seconds.
    #[arg(long)]
    timeout: Option<u64>,
    /// Check a signed report instead of verifying a part.
    #[arg(long, value_name = "REPORT", conflicts_with_all = ["spec", "baseline", "out", "sign", "package"])]
    check_attestation: Option<PathBuf>,
    /// Signature file (default: `<REPORT>.sig`).
    #[arg(long, requires = "check_attestation")]
    sig: Option<PathBuf>,
    /// Trusted public key (hex or `.pub` file) the signature must be made with.
    #[arg(long, requires = "check_attestation")]
    pubkey: Option<String>,
}

#[derive(clap::Args)]
pub struct KeygenArgs {
    /// Path prefix: writes `<PREFIX>.key` (secret, 0600) and `<PREFIX>.pub`.
    prefix: PathBuf,
}

#[derive(clap::Args)]
pub struct SchemaArgs {
    /// Print the verify spec schema (`ducad.verify/1`).
    #[arg(long, conflicts_with = "verify_report")]
    verify_spec: bool,
    /// Print the verify report schema (`ducad.verify-report/1`).
    #[arg(long)]
    verify_report: bool,
}

pub fn schema(a: SchemaArgs) -> CliResult {
    if a.verify_spec {
        print_json(&ducad_engine::verify::spec_json_schema())?;
    } else if a.verify_report {
        let v: Value = serde_json::from_str(ducad_engine::verify::REPORT_JSON_SCHEMA)
            .map_err(|e| CliError::failed(format!("report schema is not JSON: {e}")))?;
        print_json(&v)?;
    } else {
        print_json(&ducad_engine::ops::op_schema())?;
    }
    Ok(Exit::Ok)
}

pub fn keygen(a: KeygenArgs) -> CliResult {
    let (key, public, id) = attest::keygen(&a.prefix)?;
    print_json(&serde_json::json!({
        "key": key, "public_key": public, "key_id": id,
        "note": crate::tr(
            "keep the .key file secret; publish the .pub file",
            "rahasiakan berkas .key; terbitkan berkas .pub"),
    }))?;
    Ok(Exit::Ok)
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_string()
}

fn digest(role: &'static str, p: &Path) -> Result<InputDigest, CliError> {
    let bytes = std::fs::read(p).map_err(|e| {
        CliError::usage(crate::tr2(
            format!("failed to read {}: {e}", p.display()),
            format!("gagal membaca {}: {e}", p.display()),
        ))
    })?;
    Ok(ducad_engine::verify::input_digest(
        role,
        file_name(p),
        &bytes,
    ))
}

type LoadedPart = (
    Result<Session, OpError>,
    &'static str,
    Option<StepImportInfo>,
);

/// Muat part apa pun yang didukung. `Err` di dalam tuple = part rusak
/// (laporan `error`); `CliError` = salah pakai.
pub(crate) fn load_part(path: &Path) -> Result<LoadedPart, CliError> {
    if super::is_step(path) {
        let text = super::read_step_text(path)?;
        return Ok(match ducad_engine::verify::session_from_step(&text) {
            Ok((s, info)) => (Ok(s), "step", Some(info)),
            Err(e) => (Err(e), "step", None),
        });
    }
    let (res, mode) = super::build::load(path)?;
    let format = if mode == "ops" { "ops" } else { "ducad" };
    Ok((res, format, None))
}

fn start_watchdog(secs: u64) {
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(secs));
        eprintln!(
            "ducad-cli: {}",
            crate::tr2(
                format!("verify timed out after {secs} s"),
                format!("verify melewati batas waktu {secs} detik"),
            )
        );
        std::process::exit(Exit::Timeout as i32);
    });
}

pub fn exec(a: Args) -> CliResult {
    if let Some(report) = &a.check_attestation {
        return check_attestation(
            report,
            a.sig.as_deref(),
            a.pubkey.as_deref(),
            a.part.as_deref(),
        );
    }
    let (Some(part), Some(spec_path)) = (a.part.as_ref(), a.spec.as_ref()) else {
        return Err(CliError::usage("verify needs PART and --spec"));
    };
    if let Some(secs) = a.timeout {
        start_watchdog(secs);
    }
    let spec_text = std::fs::read_to_string(spec_path)
        .map_err(|e| CliError::usage(format!("failed to read {}: {e}", spec_path.display())))?;
    let spec = VerifySpec::parse(&spec_text).map_err(|e| CliError::usage(e.message))?;

    let mut inputs = vec![digest("part", part)?, digest("spec", spec_path)?];
    if let Some(b) = &a.baseline {
        inputs.push(digest("baseline", b)?);
    }
    if let Some(out) = &a.out {
        std::fs::create_dir_all(out)
            .map_err(|e| CliError::usage(format!("failed to create {}: {e}", out.display())))?;
    }

    let (loaded, format, import) = load_part(part)?;
    let mut session = match loaded {
        Ok(s) => s,
        Err(e) => {
            let report = VerifyReport::load_failed(inputs, &e);
            emit(&a, &report)?;
            eprintln!("ducad-cli: {}", e.message);
            return Ok(Exit::OpFailed);
        }
    };
    let baseline = match &a.baseline {
        None => None,
        Some(b) => match load_part(b)?.0 {
            Ok(s) => Some(s),
            Err(e) => {
                let mut err = e;
                err.message = format!("baseline: {}", err.message);
                let report = VerifyReport::load_failed(inputs, &err);
                emit(&a, &report)?;
                eprintln!("ducad-cli: {}", err.message);
                return Ok(Exit::OpFailed);
            }
        },
    };
    let report = run_verify(
        &spec,
        VerifyInput {
            part: &mut session,
            format,
            import,
            baseline: baseline.as_ref(),
            inputs,
        },
    )
    .map_err(|e| CliError::usage(e.message))?;
    emit(&a, &report)?;
    if a.package && !report.is_blocking() {
        if let Some(out) = &a.out {
            package(part, out)?;
        }
    }
    Ok(if report.is_blocking() {
        Exit::ChecksFailed
    } else {
        Exit::Ok
    })
}

/// Tulis laporan (+md, +tanda tangan) dan cetak ringkasan.
fn emit(a: &Args, report: &VerifyReport) -> Result<(), CliError> {
    let value = serde_json::to_value(report)
        .map_err(|e| CliError::failed(format!("failed to serialize report: {e}")))?;
    if let Some(out) = &a.out {
        write_json(&out.join("verify-report.json"), &value)?;
        let md = ducad_engine::verify::report_markdown(&value);
        let p = out.join("verify-report.md");
        std::fs::write(&p, md)
            .map_err(|e| CliError::usage(format!("failed to write {}: {e}", p.display())))?;
        if let Some(key) = &a.sign {
            let att = attest::sign(&value, key)?;
            write_json(&out.join("verify-report.json.sig"), &att)?;
        }
    }
    if a.json {
        print_json(&value)?;
    } else {
        print_human(&value);
    }
    Ok(())
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

fn n(v: &Value, k: &str) -> u64 {
    v.get(k).and_then(Value::as_u64).unwrap_or(0)
}

fn print_human(r: &Value) {
    let verdict = s(r, "verdict").to_uppercase();
    let part = r["inputs"]
        .as_array()
        .and_then(|a| a.iter().find(|i| s(i, "role") == "part"))
        .map(|i| s(i, "file").to_string())
        .unwrap_or_default();
    let sm = &r["summary"];
    println!(
        "{verdict}  {part}  ({} {} · {} {} · {} error · {} {} · {} {})",
        n(sm, "pass"),
        crate::tr("pass", "lulus"),
        n(sm, "fail"),
        crate::tr("fail", "gagal"),
        n(sm, "error"),
        n(sm, "warn"),
        crate::tr("warn", "peringatan"),
        n(sm, "regression"),
        crate::tr("regression", "regresi"),
    );
    for c in r["checks"].as_array().into_iter().flatten() {
        let mark = match (s(c, "status"), s(c, "severity")) {
            ("pass", _) => "✓",
            (_, "warning") => "~",
            ("fail", _) => "✗",
            _ => "!",
        };
        let label = c
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_else(|| s(c, "kind"));
        let reason = if crate::is_id() {
            s(&c["reason"], "id")
        } else {
            s(&c["reason"], "en")
        };
        if s(c, "status") == "pass" {
            println!("{mark} {label}");
        } else {
            println!(
                "{mark} {label} [{}] {reason} {}",
                s(c, "reason_code"),
                s(c, "message")
            );
        }
    }
    if let Some(items) = r["regression"]["items"].as_array() {
        for i in items
            .iter()
            .filter(|i| i["violation"].as_bool() == Some(true))
        {
            println!(
                "✗ regression {} {}: {}",
                s(i, "body"),
                s(i, "metric"),
                s(i, "message")
            );
        }
    }
    if let Some(e) = r.get("error").filter(|e| !e.is_null()) {
        println!("! {}", s(e, "message"));
    }
}

/// Paket rilis setelah lulus: STEP, gambar kerja PDF, BOM, plus laporan.
fn package(part: &Path, out: &Path) -> Result<(), CliError> {
    let dir = out.join("package");
    let argv: Vec<String> = vec![
        "build".into(),
        part.display().to_string(),
        "--out".into(),
        dir.display().to_string(),
        "--formats".into(),
        "step,pdf,bom".into(),
        "--no-checks".into(),
    ];
    let args = super::build::args_from(&argv)?;
    match super::build::exec(args)? {
        Exit::Ok => {}
        other => {
            return Err(CliError {
                exit: other,
                message: crate::tr2(
                    "verify passed but the release package could not be built".into(),
                    "verify lulus tetapi paket rilis gagal dibuat".into(),
                ),
            })
        }
    }
    for f in [
        "verify-report.json",
        "verify-report.json.sig",
        "verify-report.md",
    ] {
        let src = out.join(f);
        if src.exists() {
            std::fs::copy(&src, dir.join(f))
                .map_err(|e| CliError::usage(format!("failed to copy {f}: {e}")))?;
        }
    }
    Ok(())
}

fn check_attestation(
    report: &Path,
    sig: Option<&Path>,
    pubkey: Option<&str>,
    part: Option<&Path>,
) -> CliResult {
    let text = std::fs::read_to_string(report)
        .map_err(|e| CliError::usage(format!("failed to read {}: {e}", report.display())))?;
    let sig_path = sig
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from(format!("{}.sig", report.display())));
    let sig_text = std::fs::read_to_string(&sig_path)
        .map_err(|e| CliError::usage(format!("failed to read {}: {e}", sig_path.display())))?;
    let att: attest::Attestation = serde_json::from_str(&sig_text).map_err(|e| {
        CliError::usage(format!("{} is not an attestation: {e}", sig_path.display()))
    })?;
    let trusted = pubkey.map(attest::read_trusted).transpose()?;
    let mut result = serde_json::to_value(attest::check(&text, &att, trusted.as_deref()))
        .map_err(|e| CliError::failed(e.to_string()))?;
    let mut ok = result["valid"].as_bool() == Some(true);
    if let Some(p) = part {
        let d = digest("part", p)?;
        let report: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        let listed = report["inputs"]
            .as_array()
            .and_then(|a| a.iter().find(|i| s(i, "role") == "part"))
            .map(|i| s(i, "sha256").to_string())
            .unwrap_or_default();
        let matches = listed == d.sha256;
        result["part_matches"] = Value::Bool(matches);
        ok &= matches;
    }
    print_json(&result)?;
    Ok(if ok { Exit::Ok } else { Exit::ChecksFailed })
}
