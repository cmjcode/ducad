//! Atestasi laporan verifikasi (PLAN_GERBANG_VERIFIKASI Fase 4): tanda
//! tangan Ed25519 atas bentuk kanonik `verify-report.json`.
//!
//! Atestasi menyatakan "laporan ini, dengan hash masukan di dalamnya,
//! dikeluarkan pemegang kunci ini". Ia bukan jaminan bahwa part benar.
//!
//! Format kunci (teks hex, satu baris):
//! - `<nama>.key`: dokumen PKCS#8 v2 Ed25519 (rahasia, mode 0600).
//! - `<nama>.pub`: kunci publik 32 byte.

use std::path::Path;

use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair, UnparsedPublicKey, ED25519};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::CliError;

pub const ATTESTATION_SCHEMA: &str = "ducad.verify-attestation/1";

/// Berkas `.sig` di samping laporan.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Attestation {
    pub schema: String,
    pub alg: String,
    /// Kunci publik penanda tangan, hex 32 byte.
    pub public_key: String,
    /// 16 hex pertama SHA-256 kunci publik.
    pub key_id: String,
    /// SHA-256 bentuk kanonik laporan.
    pub report_sha256: String,
    /// Tanda tangan Ed25519 atas bentuk kanonik laporan, hex.
    pub signature: String,
}

/// JSON kanonik: kunci objek terurut, tanpa spasi. Tidak bergantung pada
/// fitur `preserve_order` serde_json yang mungkin aktif di pohon dependensi.
pub fn canonical(v: &Value) -> String {
    let mut out = String::new();
    write_canonical(v, &mut out);
    out
}

fn write_canonical(v: &Value, out: &mut String) {
    match v {
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            out.push('{');
            for (i, k) in keys.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&Value::String((*k).clone()).to_string());
                out.push(':');
                if let Some(x) = m.get(*k) {
                    write_canonical(x, out);
                }
            }
            out.push('}');
        }
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_canonical(x, out);
            }
            out.push(']');
        }
        other => out.push_str(&other.to_string()),
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn key_id(public: &[u8]) -> String {
    sha256_hex(public).chars().take(16).collect()
}

fn read_hex_file(path: &Path, what: &str) -> Result<Vec<u8>, CliError> {
    let text = std::fs::read_to_string(path).map_err(|e| {
        CliError::usage(crate::tr2(
            format!("failed to read {what} {}: {e}", path.display()),
            format!("gagal membaca {what} {}: {e}", path.display()),
        ))
    })?;
    hex::decode(text.trim()).map_err(|e| {
        CliError::usage(crate::tr2(
            format!("{} is not a hex {what}: {e}", path.display()),
            format!("{} bukan {what} hex: {e}", path.display()),
        ))
    })
}

/// Buat pasangan kunci baru: `<prefix>.key` dan `<prefix>.pub`.
/// Menolak menimpa kunci yang sudah ada.
pub fn keygen(prefix: &Path) -> Result<(std::path::PathBuf, std::path::PathBuf, String), CliError> {
    let key_path = prefix.with_extension("key");
    let pub_path = prefix.with_extension("pub");
    if key_path.exists() || pub_path.exists() {
        return Err(CliError::usage(crate::tr2(
            format!(
                "{} or {} already exists; refusing to overwrite a key",
                key_path.display(),
                pub_path.display()
            ),
            format!(
                "{} atau {} sudah ada; kunci tidak ditimpa",
                key_path.display(),
                pub_path.display()
            ),
        )));
    }
    let rng = SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng)
        .map_err(|_| CliError::failed("failed to generate an Ed25519 key"))?;
    let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref())
        .map_err(|_| CliError::failed("generated key is not valid"))?;
    let public = pair.public_key().as_ref().to_vec();
    write_secret(&key_path, &hex::encode(pkcs8.as_ref()))?;
    std::fs::write(&pub_path, hex::encode(&public) + "\n")
        .map_err(|e| CliError::usage(format!("failed to write {}: {e}", pub_path.display())))?;
    Ok((key_path, pub_path, key_id(&public)))
}

fn write_secret(path: &Path, text: &str) -> Result<(), CliError> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
            .map_err(|e| CliError::usage(format!("failed to write {}: {e}", path.display())))?;
        f.write_all(text.as_bytes())
            .and_then(|_| f.write_all(b"\n"))
            .map_err(|e| CliError::usage(format!("failed to write {}: {e}", path.display())))
    }
    #[cfg(not(unix))]
    {
        std::fs::write(path, format!("{text}\n"))
            .map_err(|e| CliError::usage(format!("failed to write {}: {e}", path.display())))
    }
}

/// Tanda tangani laporan (sudah dalam bentuk `Value`).
pub fn sign(report: &Value, key_file: &Path) -> Result<Attestation, CliError> {
    let pkcs8 = read_hex_file(key_file, "signing key")?;
    let pair = Ed25519KeyPair::from_pkcs8(&pkcs8).map_err(|_| {
        CliError::usage(crate::tr2(
            format!(
                "{} is not an Ed25519 PKCS#8 key (make one with `ducad-cli keygen`)",
                key_file.display()
            ),
            format!(
                "{} bukan kunci Ed25519 PKCS#8 (buat dengan `ducad-cli keygen`)",
                key_file.display()
            ),
        ))
    })?;
    let body = canonical(report);
    let sig = pair.sign(body.as_bytes());
    let public = pair.public_key().as_ref();
    Ok(Attestation {
        schema: ATTESTATION_SCHEMA.into(),
        alg: "ed25519".into(),
        public_key: hex::encode(public),
        key_id: key_id(public),
        report_sha256: sha256_hex(body.as_bytes()),
        signature: hex::encode(sig.as_ref()),
    })
}

/// Hasil pemeriksaan atestasi.
#[derive(Debug, Serialize)]
pub struct AttestationCheck {
    pub valid: bool,
    pub key_id: String,
    /// `true` bila kunci cocok dengan `--pubkey` yang diberikan pemanggil.
    /// `false` = tanda tangan sah secara matematis, tetapi kuncinya belum
    /// dipercaya siapa pun.
    pub trusted_key: bool,
    pub verdict: Option<String>,
    pub message: String,
}

/// Periksa `sig` terhadap teks laporan. `trusted` = kunci publik yang
/// dipercaya pemanggil (hex), bila ada.
pub fn check(report_text: &str, sig: &Attestation, trusted: Option<&str>) -> AttestationCheck {
    let fail = |m: String| AttestationCheck {
        valid: false,
        key_id: sig.key_id.clone(),
        trusted_key: false,
        verdict: None,
        message: m,
    };
    if sig.schema != ATTESTATION_SCHEMA || sig.alg != "ed25519" {
        return fail(format!(
            "unsupported attestation {} / {}",
            sig.schema, sig.alg
        ));
    }
    let report: Value = match serde_json::from_str(report_text) {
        Ok(v) => v,
        Err(e) => return fail(format!("report is not JSON: {e}")),
    };
    let body = canonical(&report);
    if sha256_hex(body.as_bytes()) != sig.report_sha256 {
        return fail("report does not match the signed digest (it was changed)".into());
    }
    let (Ok(public), Ok(signature)) = (hex::decode(&sig.public_key), hex::decode(&sig.signature))
    else {
        return fail("public key or signature is not hex".into());
    };
    if key_id(&public) != sig.key_id {
        return fail("key_id does not belong to public_key".into());
    }
    if UnparsedPublicKey::new(&ED25519, &public)
        .verify(body.as_bytes(), &signature)
        .is_err()
    {
        return fail("signature is not valid".into());
    }
    let trusted_key = trusted.is_some_and(|t| t.trim().eq_ignore_ascii_case(&sig.public_key));
    let message = match (trusted, trusted_key) {
        (Some(_), false) => {
            "signature is valid but made with a different key than --pubkey".to_string()
        }
        (Some(_), true) => "signature is valid and made with the trusted key".to_string(),
        (None, _) => "signature is valid; pass --pubkey to require a known signer".to_string(),
    };
    AttestationCheck {
        valid: trusted.is_none() || trusted_key,
        key_id: sig.key_id.clone(),
        trusted_key,
        verdict: report
            .get("verdict")
            .and_then(Value::as_str)
            .map(str::to_string),
        message,
    }
}

/// Baca kunci publik tepercaya: hex langsung atau path berkas `.pub`.
pub fn read_trusted(arg: &str) -> Result<String, CliError> {
    let p = Path::new(arg);
    if p.exists() {
        Ok(hex::encode(read_hex_file(p, "public key")?))
    } else if hex::decode(arg.trim()).is_ok_and(|b| b.len() == 32) {
        Ok(arg.trim().to_ascii_lowercase())
    } else {
        Err(CliError::usage(format!(
            "--pubkey '{arg}' is neither a file nor a 32-byte hex key"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn canonical_sorts_keys_recursively() {
        let v = json!({"b": 1, "a": {"d": [2, {"z": 1, "y": 2}], "c": "x"}});
        assert_eq!(
            canonical(&v),
            r#"{"a":{"c":"x","d":[2,{"y":2,"z":1}]},"b":1}"#
        );
    }

    #[test]
    fn sign_then_check_and_tamper() {
        let dir = std::env::temp_dir().join(format!("ducad-attest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (key, pubf, id) = keygen(&dir.join("k")).unwrap();
        assert!(keygen(&dir.join("k")).is_err(), "must not overwrite");
        let report = json!({"schema": "ducad.verify-report/1", "verdict": "pass", "x": [1, 2]});
        let att = sign(&report, &key).unwrap();
        assert_eq!(att.key_id, id);
        // Teks berformat lain tetapi isi sama: tetap sah.
        let pretty = serde_json::to_string_pretty(&report).unwrap();
        let trusted = read_trusted(pubf.to_str().unwrap()).unwrap();
        let ok = check(&pretty, &att, Some(&trusted));
        assert!(ok.valid && ok.trusted_key, "{}", ok.message);
        assert_eq!(ok.verdict.as_deref(), Some("pass"));
        // Vonis diubah: ditolak.
        let tampered = pretty.replace("\"pass\"", "\"fail\"");
        assert!(!check(&tampered, &att, Some(&trusted)).valid);
        // Kunci lain sebagai --pubkey: tidak sah.
        let (_, other_pub, _) = keygen(&dir.join("other")).unwrap();
        let other = read_trusted(other_pub.to_str().unwrap()).unwrap();
        assert!(!check(&pretty, &att, Some(&other)).valid);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
