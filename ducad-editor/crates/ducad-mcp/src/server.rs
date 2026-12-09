//! Transport MCP: JSON-RPC 2.0, satu pesan per baris (pola
//! `MNEMONIC/src/api/mcp.rs`). stdout hanya berisi balasan protokol.

use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::path::{Component, Path, PathBuf};

use ducad_engine::{OpError, OpErrorCode, OpResult, Session};
use serde_json::{json, Value};

pub const PROTOCOL_VERSION: &str = "2025-06-18";
pub const SERVER_NAME: &str = "ducad";

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

/// Tambahan `instructions` khusus mode `--attach`.
pub const ATTACH_INSTRUCTIONS: &str = " LIVE MODE: you are connected to the DUCAD app that is open right now; every change is visible to the user immediately and each `run_ops`/`set_params`/`replace_op`/`remove_op` is one undo step. `new_part`/`open_part`/`close_part`, `undo`/`redo`, `export`, `diff`, and `list_parts` are not available (ask the user to do it in the app). `propose_ops` shows the user a colored preview and only returns after the user presses Accept/Reject; `accept_proposal` and `approve_package` are not available to agents. When the user says \"this\"/\"the selected one\", call `get_selection`; `document_info` gives the document state; after creating geometry, call `set_view` so the result is visible; `screenshot` shows what the user sees.";

pub const INSTRUCTIONS: &str = "DUCAD is a parametric B-rep CAD. Units: mm, angles in degrees. Workflow: (1) call `get_schema` with no arguments once: a summary of every op kind (required/optional fields), the selector cheatsheet, and the list of tested examples; get one kind in detail with `get_schema {\"op\":\"hole\"}` and a full example with `{\"example\":\"flange\"}`; (2) `new_part` or `open_part`; (3) turn the user's requirements into checks with `set_checks` before modeling; (4) `run_ops` with `dry_run: true` to validate, then without `dry_run`; (5) `inspect`, `run_checks`, and `render_view` to verify the result against the spec; (6) `save_part`; (7) before calling a part done, run `verify` with a spec written from the user's requirements (not from your model) and fix every failing check; report the verdict and its `not_checked` list. `verify` also checks STEP files from any CAD system. Bodies are referenced by the `id` of the op that created them; a boolean consumes bodies `a` and `b` (use the boolean's `id` afterwards). Faces/edges are referenced with selectors such as `>Z`, `|Z`, `of(>Z)`, `all[kind=cylinder][r=2.75]`; test a selector with `query_geometry` before using it. A `run_ops` batch is atomic: if one op fails the whole batch is rolled back and `error` explains the cause, `op_index`, and a `hint`; when `error.fixes` is present, resend the batch with `patched_op` replacing the failed op. Change dimensions with `set_params`; fix an existing op with `replace_op` and drop it with `remove_op` (both replay the oplog) — do not stack corrective ops or undo repeatedly. Strength questions: give the body a mechanical material with op `set_material`, store fixtures and loads with op `study`, then call `simulate_static` (max von Mises stress, displacement, safety factor, color-map image) and assert with checks `max_stress` / `max_displacement` / `min_safety_factor`; a study `kind` of `frequency`, `buckling`, `thermal` or `thermal_stress` gives natural frequencies, buckling load factors or temperatures (checks `min_natural_frequency` / `min_buckling_factor` / `max_temperature`); results are engineering estimates (about +/-10 % on the default voxel mesh). DESIGN PACKAGE workflow (brief -> compliant document set -> revision): (a) `set_brief` first: function, loads, process, numbered requirements; (b) `set_checks` with one or more checks per requirement (`requirement: \"R2\"`) plus the `rule_packs` for the process (`get_schema {\"rule_packs\":true}`); every pack rule carries its citation; (c) model until `run_checks` shows no blocking failure and every requirement verified; (d) `build_package` writes the multi-page PDF (cover, drawings, BOM, compliance); (e) `submit_for_review` with a description; the user approves; (f) for a revision read `list_redlines`, change the design with `set_params`/`replace_op`/`propose_ops`, close each note with `resolve_redline`, rebuild and submit again (revision A -> B). Never claim the design is certified: reports are automatic checks that a qualified engineer must review. Full guide + error code table: resource `ducad://guide`. Reply to the user in their own language.";

/// Satu part terbuka.
pub struct Part {
    pub session: Session,
    /// Path asal (open/save) untuk `save_part` tanpa `path`.
    pub path: Option<PathBuf>,
    pub name: Option<String>,
}

pub struct Server {
    pub sessions: BTreeMap<String, Part>,
    pub next_id: u32,
    /// Semua path tool harus berada di dalam direktori ini.
    pub root: PathBuf,
    /// Mode `--attach` (P5.2): tool diteruskan ke aplikasi yang terbuka
    /// dan server ini tidak memiliki sesi sendiri.
    pub attach: Option<crate::attach::AttachClient>,
    /// Tier lisensi pengguna. Bawaan `Free` (gagal menutup); `main` dan
    /// `ducad-cli chat` mengisinya dari sesi login aplikasi lewat
    /// [`cached_license_tier`]. Tidak dipakai di mode attach: aplikasi yang
    /// menerima tool menegakkan tier-nya sendiri.
    pub tier: ducad_engine::LicenseTier,
}

/// Tier dari sesi login aplikasi DUCAD (`~/.ducad/session.json`, ditulis
/// `ducad-cloud`). Tidak login, berkas rusak, atau tier tak dikenal → `Free`.
pub fn cached_license_tier() -> ducad_engine::LicenseTier {
    let Some(home) = dirs::home_dir() else {
        return ducad_engine::LicenseTier::Free;
    };
    std::fs::read_to_string(home.join(".ducad").join("session.json"))
        .map(|text| license_tier_from_session_json(&text))
        .unwrap_or_default()
}

fn license_tier_from_session_json(text: &str) -> ducad_engine::LicenseTier {
    serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|v| v.get("license_tier")?.as_str().map(ducad_engine::LicenseTier::parse))
        .unwrap_or_default()
}

/// Pagar path berbasis satu direktori root.
pub struct RootPaths(pub PathBuf);

impl ducad_engine::tooling::ToolPaths for RootPaths {
    fn resolve(&self, p: &str) -> OpResult<PathBuf> {
        resolve_in_root(&self.0, p)
    }
}

/// Resolusi path tool relatif ke `root`; hasil kanonik HARUS di dalam
/// `root` (pagar keamanan). Path yang belum ada dikanonisasi lewat induknya.
pub fn resolve_in_root(root: &Path, p: &str) -> OpResult<PathBuf> {
    let outside = || OpError::new(OpErrorCode::Io, format!("path outside root: {p}"));
    let raw = Path::new(p);
    let joined = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        root.join(raw)
    };
    let canonical = match joined.canonicalize() {
        Ok(c) => c,
        Err(_) => {
            let file = joined.file_name().ok_or_else(outside)?;
            if Path::new(file)
                .components()
                .any(|c| matches!(c, Component::ParentDir))
            {
                return Err(outside());
            }
            let parent = joined.parent().ok_or_else(outside)?;
            let parent = parent.canonicalize().map_err(|e| {
                OpError::new(
                    OpErrorCode::Io,
                    format!("directory {} does not exist: {e}", parent.display()),
                )
            })?;
            parent.join(file)
        }
    };
    if !canonical.starts_with(root) {
        return Err(outside());
    }
    Ok(canonical)
}

impl Server {
    pub fn new(root: PathBuf) -> anyhow::Result<Self> {
        let root = root.canonicalize()?;
        Ok(Self {
            sessions: BTreeMap::new(),
            next_id: 1,
            root,
            attach: None,
            tier: ducad_engine::LicenseTier::Free,
        })
    }

    /// Server mode attach: seluruh tool diteruskan ke soket jembatan.
    pub fn attached(root: PathBuf, socket: PathBuf) -> anyhow::Result<Self> {
        let mut s = Self::new(root)?;
        s.attach = Some(crate::attach::AttachClient::new(socket));
        Ok(s)
    }

    /// Resolusi path tool relatif ke `root`; hasil kanonik HARUS di dalam
    /// `root` (pagar keamanan). Path yang belum ada dikanonisasi lewat
    /// induknya.
    pub fn resolve(&self, p: &str) -> OpResult<PathBuf> {
        resolve_in_root(&self.root, p)
    }

    /// Pagar path yang bisa dipegang tanpa meminjam `Server` (dipakai saat
    /// sesi sudah dipinjam secara mutable).
    pub fn paths(&self) -> RootPaths {
        RootPaths(self.root.clone())
    }

    /// Pilih sesi: eksplisit, atau satu-satunya sesi yang ada.
    pub fn pick(&mut self, id: Option<&str>) -> OpResult<(String, &mut Part)> {
        let key = match id {
            Some(k) => k.to_string(),
            None => match self.sessions.len() {
                0 => {
                    return Err(OpError::new(OpErrorCode::UnknownRef, "no part is open")
                        .with_hint("call new_part or open_part"))
                }
                1 => self.sessions.keys().next().cloned().unwrap_or_default(),
                _ => {
                    let ids: Vec<&String> = self.sessions.keys().collect();
                    return Err(OpError::new(
                        OpErrorCode::InvalidParam,
                        format!("several parts are open {ids:?}; pass the 'session' argument"),
                    ));
                }
            },
        };
        let known: Vec<String> = self.sessions.keys().cloned().collect();
        match self.sessions.get_mut(&key) {
            Some(p) => Ok((key, p)),
            None => Err(OpError::new(
                OpErrorCode::UnknownRef,
                format!("unknown session '{key}' (open: {known:?})"),
            )),
        }
    }

    pub fn insert(&mut self, part: Part) -> String {
        let id = format!("s{}", self.next_id);
        self.next_id += 1;
        self.sessions.insert(id.clone(), part);
        id
    }
}

/// Baca permintaan baris demi baris sampai EOF; satu baris balasan per
/// permintaan (notifikasi tidak dibalas).
pub fn serve(
    server: &mut Server,
    input: impl BufRead,
    mut output: impl Write,
) -> anyhow::Result<()> {
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(reply) = handle_message(server, &line) {
            serde_json::to_writer(&mut output, &reply)?;
            output.write_all(b"\n")?;
            output.flush()?;
        }
    }
    Ok(())
}

/// Tangani satu pesan JSON-RPC mentah. `None` = tidak ada balasan.
pub fn handle_message(server: &mut Server, raw: &str) -> Option<Value> {
    let msg: Value = match serde_json::from_str(raw) {
        Ok(v) => v,
        Err(e) => {
            return Some(error_reply(
                Value::Null,
                PARSE_ERROR,
                &format!("parse error: {e}"),
            ))
        }
    };
    let Some(obj) = msg.as_object() else {
        return Some(error_reply(
            Value::Null,
            INVALID_REQUEST,
            "request must be an object",
        ));
    };
    let id = obj.get("id").cloned();
    let Some(method) = obj.get("method").and_then(Value::as_str) else {
        return Some(error_reply(
            id.unwrap_or(Value::Null),
            INVALID_REQUEST,
            "missing method",
        ));
    };
    let params = obj.get("params").cloned().unwrap_or(Value::Null);
    let result = dispatch(server, method, params);
    let Some(id) = id else {
        if let Err((code, m)) = &result {
            log::warn!("mcp: notifikasi {method} gagal ({code}): {m}");
        }
        return None;
    };
    Some(match result {
        Ok(v) => json!({ "jsonrpc": "2.0", "id": id, "result": v }),
        Err((code, m)) => error_reply(id, code, &m),
    })
}

/// Panduan lengkap (resource `ducad://guide`), dibangkitkan dari engine
/// supaya selalu sama dengan skema dan kode error yang berlaku.
fn guide_text() -> String {
    let examples: String = ducad_engine::ops::EXAMPLES
        .iter()
        .map(|(n, _, covers)| format!("- `ducad://example/{n}` — {covers}\n"))
        .collect();
    format!(
        "# Modeling with DUCAD\n\n{INSTRUCTIONS}\n\n## Op kinds\n\n{}\n\
         Full fields of one kind: `get_schema {{\"op\":\"<kind>\"}}`.\n\n\
         ## Selectors\n\n```text\n{}```\n\n## Error codes\n\n{}\n## Anti-patterns\n\n{}\n\
         ## Tested examples\n\n{examples}",
        ducad_engine::tooling::op_catalog_markdown(),
        ducad_engine::select::SELECTOR_CHEATSHEET,
        ducad_engine::tooling::ERROR_GUIDE,
        ducad_engine::tooling::ANTI_PATTERNS,
    )
}

fn resource_list(server: &Server) -> Vec<Value> {
    let mut out = vec![
        json!({ "uri": "ducad://schema", "name": "Op schema (JSON Schema)", "mimeType": "application/json" }),
        json!({ "uri": "ducad://guide", "name": "DUCAD modeling guide", "mimeType": "text/markdown" }),
        json!({ "uri": "ducad://rule-packs", "name": "Rule packs (cited DFM and standard checks)", "mimeType": "application/json" }),
        json!({ "uri": "ducad://firm", "name": "Firm profile (title block, tolerances, prices, stock)", "mimeType": "application/json" }),
    ];
    for (name, _, covers) in ducad_engine::ops::EXAMPLES {
        out.push(json!({ "uri": format!("ducad://example/{name}"), "name": format!("Example OpFile {name}"),
                         "description": covers, "mimeType": "application/json" }));
    }
    for id in server.sessions.keys() {
        out.push(json!({ "uri": format!("ducad://part/{id}/oplog"), "name": format!("Oplog {id}"), "mimeType": "application/json" }));
        out.push(json!({ "uri": format!("ducad://part/{id}/summary"), "name": format!("Summary {id}"), "mimeType": "application/json" }));
        out.push(json!({ "uri": format!("ducad://part/{id}/brief"), "name": format!("Design brief {id}"), "mimeType": "application/json" }));
    }
    out
}

fn read_resource(server: &Server, uri: &str) -> Result<Value, String> {
    let text_of = |mime: &str, text: String| json!({ "contents": [{ "uri": uri, "mimeType": mime, "text": text }] });
    match uri {
        "ducad://schema" => Ok(text_of(
            "application/json",
            ducad_engine::ops::op_schema().to_string(),
        )),
        "ducad://guide" => Ok(text_of("text/markdown", guide_text())),
        "ducad://rule-packs" => Ok(text_of(
            "application/json",
            json!({ "rule_packs": ducad_engine::check::rule_pack_catalog(),
                    "disclaimer": ducad_engine::check::RULE_DISCLAIMER })
            .to_string(),
        )),
        "ducad://firm" => {
            // Profil firma di root server, lalu vault memori; tanpa profil
            // dikembalikan bawaan beserta petunjuk tempat menaruhnya.
            let path = ducad_engine::firm::find_firm_profile(None, Some(&server.root));
            let profile = match &path {
                Some(p) => ducad_engine::firm::FirmProfile::load(p).map_err(|e| e.message)?,
                None => ducad_engine::firm::FirmProfile::default(),
            };
            Ok(text_of(
                "application/json",
                json!({ "path": path.map(|p| p.display().to_string()),
                        "profile": profile,
                        "hint": "put firm.json next to the parts or in ~/DUCAD-Memory/Standards/firm.json" })
                .to_string(),
            ))
        }
        _ if uri.starts_with("ducad://example/") => {
            let name = uri.trim_start_matches("ducad://example/");
            ducad_engine::ops::example(name)
                .map(|t| text_of("application/json", t.to_string()))
                .ok_or_else(|| format!("unknown example: {name}"))
        }
        _ => {
            let rest = uri
                .strip_prefix("ducad://part/")
                .ok_or_else(|| format!("unknown resource: {uri}"))?;
            let (id, what) = rest
                .split_once('/')
                .ok_or_else(|| format!("unknown resource: {uri}"))?;
            let part = server
                .sessions
                .get(id)
                .ok_or_else(|| format!("unknown session '{id}'"))?;
            let v = match what {
                "oplog" => {
                    let d = part.session.design();
                    let ops = ducad_engine::oplog_view::oplog_display_json(&d.oplog);
                    json!({ "params": d.params, "ops": ops })
                }
                "summary" => {
                    serde_json::to_value(part.session.summary()).map_err(|e| e.to_string())?
                }
                "brief" => json!({
                    "brief": part.session.design().brief,
                    "traceability": part.session.traceability(),
                }),
                _ => return Err(format!("unknown resource: {uri}")),
            };
            Ok(text_of("application/json", v.to_string()))
        }
    }
}

fn prompt_list() -> Vec<Value> {
    vec![
        json!({
            "name": "model_part",
            "description": "Create a new part from a spec with the DUCAD workflow (params, checks, dry run, verification).",
            "arguments": [
                { "name": "spec", "description": "Part spec (dimensions, features, material).", "required": true },
                { "name": "path", "description": "Target .ducad file.", "required": false }
            ]
        }),
        json!({
            "name": "fix_error",
            "description": "Recover from a DUCAD tool error (fixes, replace_op, query_geometry) without looping.",
            "arguments": [
                { "name": "error", "description": "The error JSON object from the tool result.", "required": true }
            ]
        }),
        json!({
            "name": "edit_part",
            "description": "Change an existing part without rewriting the oplog (prefer set_params / replace_op).",
            "arguments": [
                { "name": "path", "description": ".ducad file.", "required": true },
                { "name": "change", "description": "The requested change.", "required": true }
            ]
        }),
        json!({
            "name": "design_package",
            "description": "From a design brief to a compliant document set: brief, traced checks, rule packs, model, multi-page package, review.",
            "arguments": [
                { "name": "brief", "description": "What to design: function, loads, interfaces, material, process, quantity, standards.", "required": true },
                { "name": "path", "description": "Target .ducad file.", "required": false }
            ]
        }),
        json!({
            "name": "revise_from_redlines",
            "description": "Apply the reviewer's redlines to a part and prepare the next revision without starting over.",
            "arguments": [
                { "name": "path", "description": ".ducad file (omit in a live session).", "required": false }
            ]
        }),
    ]
}

fn get_prompt(name: &str, args: &Value) -> Result<Value, String> {
    let arg = |k: &str| {
        args.get(k)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let (description, text) = match name {
        "model_part" => {
            let spec = arg("spec");
            if spec.trim().is_empty() {
                return Err("argument 'spec' is required".into());
            }
            let path = match arg("path") {
                p if p.is_empty() => "part.ducad".to_string(),
                p => p,
            };
            (
                "Create a new part",
                format!(
                    "Create a DUCAD part from the following spec, then save it to {path}.\n\nSPEC:\n{spec}\n\n\
                     Steps: get_schema → new_part → set_params (every dimension) → set_checks from the requirements → \
                     run_ops dry_run then commit in small batches → inspect + run_checks + render_view (iso and top) → \
                     compare the numbers with the spec → save_part → verify with a spec written from the SPEC above \
                     (hole_at / hole_pattern / bbox_size / min_wall …, one requirement per spec line), fix every \
                     failing check and verify again. Do not call the part done unless the verdict is pass. \
                     Report the main dimensions, your assumptions, the verdict and what verify did not check."
                ),
            )
        }
        "edit_part" => {
            let (path, change) = (arg("path"), arg("change"));
            if path.is_empty() || change.trim().is_empty() {
                return Err("arguments 'path' and 'change' are required".into());
            }
            (
                "Change a part",
                format!(
                    "Open {path} with open_part, read get_oplog, then make this change: {change}\n\n\
                     Prefer set_params when a matching param exists; change old ops with replace_op \
                     and drop them with remove_op (dry_run first) — do not stack corrective ops. \
                     Verify with run_checks and render_view, then save_part to the same path."
                ),
            )
        }
        "design_package" => {
            let brief = arg("brief");
            if brief.trim().is_empty() {
                return Err("argument 'brief' is required".into());
            }
            let path = match arg("path") {
                p if p.is_empty() => "part.ducad".to_string(),
                p => p,
            };
            (
                "Design a part and build its document set",
                format!(
                    "Design the following and deliver a reviewed-ready design package, saved to {path}.\n\nBRIEF:\n{brief}\n\n                     Steps: (1) ask for any missing load, interface, material, process or quantity instead of inventing it;                      (2) read resource ducad://firm (title block, tolerance class, stock, preferred fasteners) and recall similar projects from memory;                      (3) new_part, then set_brief with numbered requirements R1..Rn;                      (4) get_schema {{\"rule_packs\":true}}, then set_checks: at least one check per requirement (field `requirement`) plus the rule pack of the process, and `fea-safety` when loads are given;                      (5) model with params and small run_ops batches; with loads add set_material + a study op and call simulate_static;                      (6) run_checks until nothing blocks and get_brief shows every requirement verified; explain each remaining warning;                      (7) build_package with reports_dir; read the returned sheet index and warnings;                      (8) save_part, submit_for_review with a one-line description, and tell the user what they must review and approve.                      State clearly that the checks are automatic and need sign-off by a qualified engineer."
                ),
            )
        }
        "revise_from_redlines" => {
            let open = match arg("path") {
                p if p.is_empty() => "The part is already open.".to_string(),
                p => format!("Open {p} with open_part."),
            };
            (
                "Revise a part from review redlines",
                format!(
                    "{open} Then: (1) package_status and list_redlines; (2) for each open redline decide the smallest change that satisfies it                      (set_params first, then replace_op; new ops only for new features) and show it with propose_ops when the session is live;                      (3) after the change is applied, run_checks: a redline must not break a requirement, and if it does, say so instead of forcing it;                      (4) resolve_redline with a resolution that names the param or op you changed;                      (5) build_package again (unchanged sheets stay identical), save_part, and submit_for_review describing the revision.                      Do not rebuild the model from scratch and do not approve the package yourself."
                ),
            )
        }
        "fix_error" => {
            let error = arg("error");
            if error.trim().is_empty() {
                return Err("argument 'error' is required".into());
            }
            (
                "Recover from an error",
                format!(
                    "A DUCAD tool failed with this error:\n\n{error}\n\n\
                     Steps: (1) read code, message, op_index/op_id, hint, and context; \
                     (2) if fixes is present, resend the batch with fixes[0].patched_op replacing the op at op_index \
                     (mind patch.op_id — a fix may patch another op, e.g. a sketch); \
                     (3) selector_empty/selector_syntax → test a new selector with query_geometry first; \
                     (4) unknown_ref/body_consumed → check names with inspect/get_oplog; \
                     (5) a mistake in an op that is ALREADY committed → replace_op with dry_run:true, then without dry_run. \
                     Do not repeat the same op unchanged more than once."
                ),
            )
        }
        other => return Err(format!("unknown prompt: {other}")),
    };
    Ok(json!({
        "description": description,
        "messages": [{ "role": "user", "content": { "type": "text", "text": text } }]
    }))
}

fn error_reply(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn dispatch(server: &mut Server, method: &str, params: Value) -> Result<Value, (i64, String)> {
    match method {
        "initialize" => {
            let instructions = match server.attach {
                Some(_) => format!("{INSTRUCTIONS}{ATTACH_INSTRUCTIONS}"),
                None => INSTRUCTIONS.to_string(),
            };
            Ok(json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": { "tools": {}, "resources": {}, "prompts": {} },
                "serverInfo": { "name": SERVER_NAME, "version": env!("CARGO_PKG_VERSION") },
                "instructions": instructions,
            }))
        }
        m if m.starts_with("notifications/") => Ok(Value::Null),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": match server.attach {
            Some(_) => crate::tools::chat_tools(true),
            None => crate::tools::definitions(),
        } })),
        "resources/list" => Ok(json!({ "resources": resource_list(server) })),
        "resources/read" => {
            let uri = params
                .get("uri")
                .and_then(Value::as_str)
                .ok_or((INVALID_PARAMS, "resources/read requires 'uri'".to_string()))?;
            read_resource(server, uri).map_err(|m| (INVALID_PARAMS, m))
        }
        "prompts/list" => Ok(json!({ "prompts": prompt_list() })),
        "prompts/get" => {
            let name = params
                .get("name")
                .and_then(Value::as_str)
                .ok_or((INVALID_PARAMS, "prompts/get requires 'name'".to_string()))?;
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            get_prompt(name, &args).map_err(|m| (INVALID_PARAMS, m))
        }
        "tools/call" => {
            let name = params
                .get("name")
                .and_then(Value::as_str)
                .ok_or((INVALID_PARAMS, "tools/call requires 'name'".to_string()))?;
            let live_ok = server.attach.is_some() && crate::tools::LIVE_TOOL_NAMES.contains(&name);
            if !crate::tools::TOOL_NAMES.contains(&name) && !live_ok {
                return Err((INVALID_PARAMS, format!("unknown tool: {name}")));
            }
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            Ok(crate::tools::call(server, name, args))
        }
        _ => Err((METHOD_NOT_FOUND, format!("method not found: {method}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server() -> (Server, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "ducad-mcp-unit-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = Server::new(dir.clone()).unwrap();
        // Tes alur kerja penuh (package, ekspor STEP) memakai tier Pro;
        // penolakan Free diuji tersendiri.
        s.tier = ducad_engine::LicenseTier::Pro;
        (s, dir)
    }

    #[test]
    fn free_tier_is_refused_licensed_tools_with_license_required() {
        let (mut s, _dir) = server();
        s.tier = ducad_engine::LicenseTier::Free;
        let _ = call(&mut s, 1, "new_part", json!({}));
        let r = call(&mut s, 2, "build_package", json!({ "path": "x.pdf" }));
        assert_eq!(r["isError"], true);
        let text = r["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("license_required"), "{text}");
        let r = call(&mut s, 3, "export", json!({ "format": "step", "path": "x.step" }));
        assert_eq!(r["isError"], true);
    }

    #[test]
    fn license_tier_is_read_from_session_json_and_fails_closed() {
        use ducad_engine::LicenseTier;
        assert_eq!(license_tier_from_session_json(r#"{"license_tier":"Pro"}"#), LicenseTier::Pro);
        assert_eq!(license_tier_from_session_json(r#"{"license_tier":"Free"}"#), LicenseTier::Free);
        assert_eq!(license_tier_from_session_json(r#"{}"#), LicenseTier::Free);
        assert_eq!(license_tier_from_session_json("rusak"), LicenseTier::Free);
    }

    fn call(s: &mut Server, id: u64, name: &str, args: Value) -> Value {
        let msg = json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": name, "arguments": args } });
        handle_message(s, &msg.to_string()).unwrap()["result"].clone()
    }

    fn text(result: &Value) -> Value {
        serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
    }

    #[test]
    fn initialize_and_tools_list() {
        let (mut s, _) = server();
        let r = handle_message(
            &mut s,
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        )
        .unwrap();
        assert_eq!(r["result"]["protocolVersion"], PROTOCOL_VERSION);
        assert_eq!(r["result"]["instructions"], INSTRUCTIONS);
        let r =
            handle_message(&mut s, r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#).unwrap();
        let tools = r["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), crate::tools::TOOL_NAMES.len());
        for t in tools {
            assert!(t["inputSchema"].is_object(), "{}", t["name"]);
            assert_eq!(t["inputSchema"]["additionalProperties"], false);
            assert!(t["description"].as_str().unwrap().len() > 10);
        }
    }

    #[test]
    fn full_flow() {
        let (mut s, dir) = server();
        let plate: Value = serde_json::from_str(ducad_engine::ops::EXAMPLE_PLATE).unwrap();
        let ops = plate["ops"].as_array().unwrap().clone();

        let r = call(&mut s, 1, "new_part", json!({}));
        assert_eq!(r["isError"], false);
        assert_eq!(text(&r)["session"], "s1");
        let r = call(
            &mut s,
            2,
            "set_params",
            json!({ "params": plate["params"] }),
        );
        assert_eq!(r["isError"], false, "{r}");
        let r = call(&mut s, 3, "run_ops", json!({ "ops": ops[..2] }));
        assert_eq!(r["isError"], false, "{r}");
        let r = call(
            &mut s,
            4,
            "query_geometry",
            json!({ "body": "plate", "edges": "|Z" }),
        );
        assert_eq!(text(&r)["count"], 4);
        let r = call(&mut s, 5, "run_ops", json!({ "ops": ops[2..] }));
        assert_eq!(r["isError"], false, "{r}");

        let r = call(&mut s, 6, "inspect", json!({}));
        let v = text(&r)["bodies"][0]["volume"].as_f64().unwrap();
        let pi = std::f64::consts::PI;
        let expected =
            60.0 * 40.0 * 8.0 - 4.0 * (1.0 - pi / 4.0) * 9.0 * 8.0 - 4.0 * pi * 2.75 * 2.75 * 8.0;
        assert!((v - expected).abs() / expected < 1e-3, "{v}");
        // P16: properti massa ikut di `inspect` tanpa tool baru.
        let body = &text(&r)["bodies"][0];
        let inertia = body["inertia_com"].as_array().expect("inertia_com");
        assert_eq!(inertia.len(), 3);
        assert!(inertia[2][2].as_f64().unwrap() > inertia[0][0].as_f64().unwrap());
        assert_eq!(body["center_of_mass"][2], 4.0);
        assert_eq!(body["principal_moments"].as_array().unwrap().len(), 3);

        let r = call(&mut s, 7, "render_view", json!({ "view": "iso" }));
        assert_eq!(r["content"][1]["type"], "image");
        assert_eq!(r["content"][1]["mimeType"], "image/png");

        // Gaya foto: path tracer dipasang biner lewat `ducad_photoreal::install`
        // (GPU bila ada adapter, selain itu CPU — keduanya memberi PNG).
        ducad_photoreal::install();
        let r = call(
            &mut s,
            70,
            "render_view",
            json!({ "view": "iso", "style": "photo", "width": 64, "height": 48, "samples": 4 }),
        );
        assert_eq!(r["isError"], false, "{r}");
        assert_eq!(r["content"][1]["mimeType"], "image/png");
        let payload = text(&r);
        assert_eq!(payload["style"], "photo");
        assert_eq!(payload["samples"], 4);
        assert!(matches!(payload["backend"].as_str(), Some("gpu" | "cpu")));
        // `samples`/`environment` hanya berarti untuk gaya foto.
        let r = call(&mut s, 71, "render_view", json!({ "samples": 4 }));
        assert_eq!(r["isError"], true);
        // Gaya foto tidak digabung dengan opsi renderer garis.
        let r = call(
            &mut s,
            72,
            "render_view",
            json!({ "style": "photo", "hidden_lines": true }),
        );
        assert_eq!(r["isError"], true);
        let r = call(
            &mut s,
            73,
            "render_view",
            json!({ "style": "photo", "environment": "disko" }),
        );
        assert_eq!(r["isError"], true);
        assert!(text(&r)["error"]["hint"]
            .as_str()
            .is_some_and(|h| h.contains("studio_soft")));

        let r = call(
            &mut s,
            8,
            "measure",
            json!({ "a": { "body": "plate", "face": ">Z" }, "b": { "body": "plate", "face": "<Z" } }),
        );
        assert_eq!(text(&r)["plane_gap"], 8.0);

        let r = call(&mut s, 9, "save_part", json!({ "path": "plate.ducad" }));
        assert_eq!(r["isError"], false, "{r}");
        assert!(dir.join("plate.ducad").exists());
        let r = call(&mut s, 10, "open_part", json!({ "path": "plate.ducad" }));
        assert_eq!(text(&r)["session"], "s2");
        let r = call(&mut s, 11, "get_oplog", json!({ "session": "s2" }));
        assert_eq!(text(&r)["ops"].as_array().unwrap().len(), 4);

        // Dua sesi terbuka → argumen session wajib.
        let r = call(&mut s, 12, "inspect", json!({}));
        assert_eq!(r["isError"], true);
        let r = call(&mut s, 13, "undo", json!({ "session": "s1" }));
        assert_eq!(text(&r)["changed"], true);
        let r = call(
            &mut s,
            20,
            "set_checks",
            json!({ "session": "s2", "checks": [
            {"check": "hole_count", "body": "*", "diameter": 5.5, "expect": 4},
            {"check": "min_wall", "body": "*", "min": 2}
        ] }),
        );
        assert_eq!(r["isError"], false, "{r}");
        assert_eq!(text(&r)["pass"], 2);
        let r = call(
            &mut s,
            21,
            "run_checks",
            json!({ "session": "s2", "checks": [{"check": "body_count", "expect": 5}] }),
        );
        assert_eq!(text(&r)["fail"], 1);
        let r = call(
            &mut s,
            22,
            "run_ops",
            json!({ "session": "s2", "ops": [
            {"op": "primitive", "id": "extra", "shape": {"sphere": {"r": 1}}, "at": [200, 0, 0]}
        ] }),
        );
        assert!(
            text(&r)["checks"].is_array(),
            "BatchReport memuat checks: {r}"
        );
        let r = call(
            &mut s,
            30,
            "propose_ops",
            json!({ "session": "s2", "ops": [
            {"op": "shell", "id": "sh", "body": "plate", "remove_faces": "<Z", "thickness": 1}
        ] }),
        );
        assert_eq!(r["isError"], false, "{r}");
        assert_eq!(r["content"][1]["type"], "image");
        let pid = text(&r)["proposal_id"].as_str().unwrap().to_string();
        let r = call(
            &mut s,
            31,
            "accept_proposal",
            json!({ "session": "s2", "proposal_id": pid }),
        );
        assert_eq!(r["isError"], false, "{r}");
        assert_eq!(text(&r)["committed"], true);
        let r = call(
            &mut s,
            32,
            "reject_proposal",
            json!({ "session": "s2", "proposal_id": "p99" }),
        );
        assert_eq!(text(&r)["rejected"], false);
        let r = call(&mut s, 14, "get_schema", json!({}));
        let schema = text(&r);
        assert!(schema["selector_cheatsheet"]
            .as_str()
            .unwrap()
            .contains("of(>Z)"));
        assert!(schema["ops"].as_array().is_some_and(|a| a.len() >= 19));
        let r = call(&mut s, 15, "get_schema", json!({ "full": true }));
        assert!(text(&r)["op_schema"]["definitions"]["Op"].is_object());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tools_list_is_compact_and_annotated() {
        let (mut s, _) = server();
        let r =
            handle_message(&mut s, r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#).unwrap();
        let size = r.to_string().len();
        // Anggaran konteks agent. Dinaikkan dari 40 KiB ke 42 KiB saat
        // `render_view` mendapat `style`/`samples`/`environment` (Mode Render,
        // ADR 0012): daftar sebelumnya sudah tinggal ±100 byte dari batas.
        assert!(size < 42 * 1024, "tools/list terlalu besar: {size} byte");
        for t in r["result"]["tools"].as_array().unwrap() {
            let name = t["name"].as_str().unwrap();
            assert!(t["title"].is_string(), "{name}");
            let a = &t["annotations"];
            assert!(a["readOnlyHint"].is_boolean(), "{name}");
            assert_eq!(a["openWorldHint"], false, "{name}");
        }
        let find = |n: &str| {
            r["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["name"] == n)
                .cloned()
                .unwrap()
        };
        assert_eq!(find("inspect")["annotations"]["readOnlyHint"], true);
        assert_eq!(find("remove_op")["annotations"]["destructiveHint"], true);
        let kinds = &find("run_ops")["inputSchema"]["properties"]["ops"]["items"]["properties"]
            ["op"]["enum"];
        assert!(kinds.as_array().unwrap().contains(&json!("helix")));
    }

    /// P17: `simulate_static` — error terstruktur tanpa fixture, lalu studi
    /// tersimpan yang memberi hasil + gambar dan menghidupkan check tegangan.
    #[test]
    fn simulate_static_reports_errors_and_results() {
        let (mut s, _dir) = server();
        assert_eq!(call(&mut s, 1, "new_part", json!({}))["isError"], false);
        let r = call(
            &mut s,
            2,
            "run_ops",
            json!({ "ops": [
                { "op": "primitive", "id": "bar", "shape": { "box": { "size": [10, 10, 40] } } },
                { "op": "set_material", "id": "mat", "body": "bar", "material": "s235" }
            ] }),
        );
        assert_eq!(r["isError"], false, "{r}");

        let load = json!({ "id": "pull", "faces": ">Z", "kind": "force", "newton": [0, 0, 1000] });
        let free = json!({ "body": "bar", "fixtures": [], "loads": [load], "mesh": { "cell_mm": 2.5 } });
        let r = call(&mut s, 3, "simulate_static", json!({ "setup": free }));
        assert_eq!(r["isError"], true, "{r}");
        let e = &text(&r)["error"];
        assert_eq!(e["code"], "sim_underconstrained");
        assert!(e["hint"].as_str().unwrap().contains("fixture"));
        assert!(e["message"].as_str().unwrap().is_ascii());

        let setup = json!({ "body": "bar",
            "fixtures": [{ "id": "base", "faces": "<Z", "kind": "fixed" }],
            "loads": [load], "mesh": { "cell_mm": 2.5 } });
        let r = call(
            &mut s,
            4,
            "run_ops",
            json!({ "ops": [{ "op": "study", "id": "pull_test", "setup": setup }] }),
        );
        assert_eq!(r["isError"], false, "{r}");
        let r = call(
            &mut s,
            5,
            "set_checks",
            json!({ "checks": [{ "check": "max_stress", "max_mpa": 30 }] }),
        );
        assert_eq!(text(&r)["error"], 1, "belum dijalankan → error: {r}");

        let r = call(&mut s, 6, "simulate_static", json!({}));
        assert_eq!(r["isError"], false, "{r}");
        let out = text(&r);
        assert_eq!(out["study"], "pull_test");
        // Tarik aksial 1000 N pada 100 mm² → 10 MPa nominal.
        let sigma = out["max_von_mises_mpa"].as_f64().unwrap();
        assert!(sigma > 8.0 && sigma < 20.0, "{sigma}");
        assert!(out["safety_factor"].as_f64().unwrap() > 10.0);
        assert_eq!(out["checks"]["pass"], 1, "{out}");
        assert!(out.get("nodal_field").is_none());
        assert_eq!(r["content"][1]["mimeType"], "image/png");

        let r = call(&mut s, 7, "render_view", json!({ "overlay": "displacement", "view": "front" }));
        assert_eq!(r["isError"], false, "{r}");
        assert_eq!(r["content"][1]["type"], "image");
        let r = call(&mut s, 8, "render_view", json!({ "deform_scale": 2 }));
        assert_eq!(r["isError"], true);

        // P18: jenis studi lain lewat tool yang sama (nama lama tetap).
        let r = call(
            &mut s,
            9,
            "simulate_static",
            json!({ "setup": setup, "kind": "frequency", "modes": 2 }),
        );
        assert_eq!(r["isError"], false, "{r}");
        let out = text(&r);
        assert_eq!(out["kind"], "frequency");
        let hz = out["frequencies_hz"].as_array().unwrap();
        assert_eq!(hz.len(), 2);
        assert!(hz[0].as_f64().unwrap() > 1000.0, "{out}");
        assert!(r["content"].as_array().unwrap().len() == 1, "tanpa gambar");

        let hot = json!({ "boundary": [
            { "id": "hot", "faces": "<Z", "kind": "temperature", "celsius": 80 },
            { "id": "air", "faces": ">Z", "kind": "convection", "h_w_mm2k": 2e-5, "ambient_c": 25 }
        ] });
        let r = call(
            &mut s,
            10,
            "simulate_static",
            json!({ "setup": setup, "kind": "thermal", "thermal": hot }),
        );
        assert_eq!(r["isError"], false, "{r}");
        let out = text(&r);
        assert!((out["max_temperature_c"].as_f64().unwrap() - 80.0).abs() < 1e-6);
        let coolest = out["min_temperature_c"].as_f64().unwrap();
        assert!(coolest > 25.0 && coolest < 80.0, "{coolest}");

        // `kind` tidak boleh menimpa studi tersimpan.
        let r = call(&mut s, 11, "simulate_static", json!({ "kind": "buckling" }));
        assert_eq!(r["isError"], true, "{r}");
        assert!(text(&r)["error"]["message"].as_str().unwrap().is_ascii());
    }

    /// P19: `set_params {configuration}` membuat/mengaktifkan varian dan
    /// `inspect` mendaftarkannya.
    #[test]
    fn set_params_switches_configurations() {
        let (mut s, _dir) = server();
        assert_eq!(call(&mut s, 1, "new_part", json!({}))["isError"], false);
        let r = call(&mut s, 1, "set_params", json!({ "params": { "w": 20 } }));
        assert_eq!(r["isError"], false, "{r}");
        let r = call(
            &mut s,
            2,
            "run_ops",
            json!({ "ops": [{ "op": "primitive", "id": "blk", "shape": { "box": { "size": ["$w", 10, 5] } } }] }),
        );
        assert_eq!(r["isError"], false, "{r}");
        let r = call(&mut s, 3, "set_params", json!({ "params": { "w": 40 }, "configuration": "wide" }));
        assert_eq!(r["isError"], false, "{r}");
        let sum = text(&call(&mut s, 4, "inspect", json!({})));
        assert_eq!(sum["bodies"][0]["size"][0], 40.0);
        assert_eq!(sum["active_configuration"], "wide");
        assert_eq!(sum["configurations"][0]["params"]["w"], 40.0);
        // Param dasar tetap 20: kembali ke Default mengembalikannya.
        let r = call(&mut s, 5, "set_params", json!({ "configuration": "Default" }));
        assert_eq!(r["isError"], false, "{r}");
        let sum = text(&call(&mut s, 6, "inspect", json!({})));
        assert_eq!(sum["bodies"][0]["size"][0], 20.0);
        assert!(sum.get("active_configuration").is_none());
        let r = call(&mut s, 7, "set_params", json!({ "configuration": "ghost" }));
        assert_eq!(r["isError"], true);
        assert_eq!(text(&r)["error"]["code"], "unknown_ref");
    }

    #[test]
    fn edit_tools_change_existing_ops() {
        let (mut s, dir) = server();
        let plate: Value = serde_json::from_str(ducad_engine::ops::EXAMPLE_PLATE).unwrap();
        call(&mut s, 1, "new_part", json!({}));
        call(
            &mut s,
            2,
            "set_params",
            json!({ "params": plate["params"] }),
        );
        let r = call(&mut s, 3, "run_ops", json!({ "ops": plate["ops"] }));
        assert_eq!(r["isError"], false, "{r}");
        let vol = |r: &Value| text(r)["summary"]["bodies"][0]["volume"].as_f64().unwrap();
        let v0 = vol(&r);

        // Salah ketik field → op_index menunjuk op yang salah.
        let r = call(
            &mut s,
            4,
            "run_ops",
            json!({ "ops": [
            {"op":"primitive","id":"x","shape":{"sphere":{"r":1}}},
            {"op":"chamfer","id":"c","body":"plate","edges":"|Z","distanse":1}
        ] }),
        );
        assert_eq!(r["isError"], true);
        assert_eq!(text(&r)["error"]["op_index"], 1, "{r}");

        let fillet = json!({"op":"fillet","id":"f1","body":"plate","edges":"|Z","radius":1});
        let r = call(
            &mut s,
            5,
            "replace_op",
            json!({ "id": "f1", "op": fillet, "dry_run": true }),
        );
        assert_eq!(text(&r)["committed"], false, "{r}");
        assert!(vol(&r) > v0);
        let r = call(&mut s, 6, "replace_op", json!({ "id": "f1", "op": fillet }));
        assert_eq!(text(&r)["committed"], true, "{r}");
        let v1 = vol(&r);
        assert!(v1 > v0);

        let r = call(&mut s, 7, "remove_op", json!({ "ids": ["base"] }));
        assert_eq!(r["isError"], true);
        assert!(
            text(&r)["error"]["hint"]
                .as_str()
                .unwrap()
                .contains("replace_op"),
            "{r}"
        );
        let r = call(&mut s, 8, "remove_op", json!({ "ids": ["h1"] }));
        assert_eq!(text(&r)["committed"], true, "{r}");
        let r = call(&mut s, 9, "get_oplog", json!({}));
        assert_eq!(text(&r)["ops"].as_array().unwrap().len(), 3);

        // Proposal edit: params + ganti op, diterapkan lewat accept.
        let r = call(
            &mut s,
            10,
            "propose_ops",
            json!({
                "params": { "t": 10 },
                "replace": [{ "id": "f1", "op": {"op":"fillet","id":"f1","body":"plate","edges":"|Z","radius":2} }]
            }),
        );
        assert_eq!(r["isError"], false, "{r}");
        assert_eq!(r["content"][1]["type"], "image");
        let pid = text(&r)["proposal_id"].as_str().unwrap().to_string();
        let r = call(&mut s, 11, "accept_proposal", json!({ "proposal_id": pid }));
        assert_eq!(text(&r)["committed"], true, "{r}");
        let r = call(&mut s, 12, "get_oplog", json!({}));
        assert_eq!(text(&r)["params"]["t"], 10.0);
        assert_eq!(text(&r)["params"]["w"], 60.0, "params lama tetap");

        let r = call(&mut s, 13, "propose_ops", json!({}));
        assert_eq!(r["isError"], true);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn guide_and_examples_resources() {
        let (mut s, _) = server();
        let r = handle_message(
            &mut s,
            r#"{"jsonrpc":"2.0","id":1,"method":"resources/read","params":{"uri":"ducad://guide"}}"#,
        )
        .unwrap();
        let guide = r["result"]["contents"][0]["text"].as_str().unwrap();
        for needle in [
            "**helix**",
            "fillet_radius_too_large",
            "replace_op",
            "ducad://example/flange",
        ] {
            assert!(guide.contains(needle), "panduan tanpa {needle}");
        }
        for (name, _, _) in ducad_engine::ops::EXAMPLES {
            let msg = json!({ "jsonrpc": "2.0", "id": 2, "method": "resources/read",
                              "params": { "uri": format!("ducad://example/{name}") } });
            let r = handle_message(&mut s, &msg.to_string()).unwrap();
            assert!(
                r["result"]["contents"][0]["text"].is_string(),
                "{name}: {r}"
            );
        }
        let r = handle_message(
            &mut s,
            r#"{"jsonrpc":"2.0","id":3,"method":"prompts/get","params":{"name":"fix_error","arguments":{"error":"{\"code\":\"selector_empty\"}"}}}"#,
        )
        .unwrap();
        assert!(r["result"]["messages"][0]["content"]["text"]
            .as_str()
            .unwrap()
            .contains("query_geometry"));
    }

    #[test]
    fn failing_run_is_error_with_code() {
        let (mut s, dir) = server();
        call(&mut s, 1, "new_part", json!({}));
        let r = call(
            &mut s,
            2,
            "run_ops",
            json!({ "ops": [{"op":"fillet","id":"f","body":"none","edges":"all","radius":1}] }),
        );
        assert_eq!(r["isError"], true);
        let t = r["content"][0]["text"].as_str().unwrap();
        assert!(t.contains("\"code\":\"unknown_ref\""), "{t}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn protocol_edge_cases_and_path_fence() {
        let (mut s, dir) = server();
        assert!(handle_message(
            &mut s,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#
        )
        .is_none());
        let r = handle_message(&mut s, "{rusak").unwrap();
        assert_eq!(r["error"]["code"], -32700);
        let r = handle_message(&mut s, r#"{"jsonrpc":"2.0","id":3,"method":"tidak/ada"}"#).unwrap();
        assert_eq!(r["error"]["code"], -32601);
        call(&mut s, 4, "new_part", json!({}));
        let r = call(&mut s, 5, "save_part", json!({ "path": "../luar.ducad" }));
        assert_eq!(r["isError"], true);
        assert!(r["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("outside root"));
        let r = call(&mut s, 6, "save_part", json!({ "path": "/etc/luar.ducad" }));
        assert_eq!(r["isError"], true);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resources_prompts_and_new_tools() {
        let (mut s, dir) = server();
        let r = handle_message(
            &mut s,
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        )
        .unwrap();
        assert!(r["result"]["capabilities"]["resources"].is_object());
        call(&mut s, 2, "new_part", json!({}));
        let r = handle_message(
            &mut s,
            r#"{"jsonrpc":"2.0","id":3,"method":"resources/list"}"#,
        )
        .unwrap();
        let uris: Vec<String> = r["result"]["resources"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["uri"].as_str().unwrap().to_string())
            .collect();
        assert!(
            uris.contains(&"ducad://part/s1/oplog".to_string()),
            "{uris:?}"
        );
        let r = handle_message(
            &mut s,
            r#"{"jsonrpc":"2.0","id":4,"method":"resources/read","params":{"uri":"ducad://guide"}}"#,
        )
        .unwrap();
        assert!(r["result"]["contents"][0]["text"]
            .as_str()
            .unwrap()
            .contains("of(>Z)"));
        let r = handle_message(
            &mut s,
            r#"{"jsonrpc":"2.0","id":5,"method":"resources/read","params":{"uri":"ducad://part/zz/oplog"}}"#,
        )
        .unwrap();
        assert_eq!(r["error"]["code"], -32602);
        let r = handle_message(
            &mut s,
            r#"{"jsonrpc":"2.0","id":6,"method":"prompts/get","params":{"name":"model_part","arguments":{"spec":"plat 60x40x8"}}}"#,
        )
        .unwrap();
        assert!(r["result"]["messages"][0]["content"]["text"]
            .as_str()
            .unwrap()
            .contains("plat 60x40x8"));

        // Part: blok → gambar kerja PDF → ekspor STEP → impor ulang → diff.
        let r = call(
            &mut s,
            7,
            "run_ops",
            json!({ "ops": [
            {"op":"primitive","id":"blok","shape":{"box":{"size":[30,20,10]}}}
        ] }),
        );
        assert_eq!(r["isError"], false, "{r}");
        let r = call(
            &mut s,
            8,
            "drawing",
            json!({ "format": "pdf", "path": "blok.pdf", "title": "Blok" }),
        );
        assert_eq!(r["isError"], false, "{r}");
        assert!(dir.join("blok.pdf").metadata().unwrap().len() > 500);
        // P19: anotasi GD&T/toleransi menambah isi PDF; anotasi tak sah ditolak.
        let plain = dir.join("blok.pdf").metadata().unwrap().len();
        let r = call(
            &mut s,
            8,
            "drawing",
            json!({ "format": "pdf", "path": "blok-gdt.pdf", "annotations": [
                { "type": "datum_feature", "position": [40, 40], "datum": { "label": "A" } },
                { "type": "feature_control_frame", "position": [60, 40], "frame": {
                    "symbol": "position", "value": 0.1, "diameter_zone": true,
                    "modifiers": ["mmc"], "datums": ["A"] } },
                { "type": "dimension_tolerance", "position": [80, 60], "dimension": {
                    "nominal": 25, "tolerance": { "fit": "H7" }, "diameter": true } }
            ] }),
        );
        assert_eq!(r["isError"], false, "{r}");
        assert_eq!(text(&r)["annotations"], 3);
        assert!(dir.join("blok-gdt.pdf").metadata().unwrap().len() > plain);
        let r = call(
            &mut s,
            8,
            "drawing",
            json!({ "format": "pdf", "path": "bad.pdf", "annotations": [
                { "type": "feature_control_frame", "position": [60, 40], "frame": {
                    "symbol": "flatness", "value": 0.05, "datums": ["A"] } }
            ] }),
        );
        assert_eq!(r["isError"], true, "flatness tidak boleh berdatum: {r}");
        assert!(!dir.join("bad.pdf").exists());
        let r = call(
            &mut s,
            9,
            "export",
            json!({ "format": "step", "path": "blok.step" }),
        );
        assert_eq!(r["isError"], false, "{r}");
        let r = call(&mut s, 10, "save_part", json!({ "path": "v1.ducad" }));
        assert_eq!(r["isError"], false, "{r}");
        let r = call(
            &mut s,
            11,
            "import_step",
            json!({ "path": "blok.step", "name": "salinan" }),
        );
        assert_eq!(r["isError"], false, "{r}");
        assert!((text(&r)["volume"].as_f64().unwrap() - 6000.0).abs() < 1e-3);
        let r = call(
            &mut s,
            12,
            "import_step",
            json!({ "path": "blok.step", "name": "salinan" }),
        );
        assert_eq!(r["isError"], true, "nama ganda ditolak");
        let r = call(&mut s, 13, "diff", json!({ "against_path": "v1.ducad" }));
        assert_eq!(r["isError"], false, "{r}");
        let r = call(&mut s, 14, "list_parts", json!({}));
        assert_eq!(text(&r)["parts"][0]["bodies"], 2);
        // Impor tersimpan di part dan ikut di-replay.
        call(&mut s, 15, "save_part", json!({ "path": "v2.ducad" }));
        let r = call(&mut s, 16, "open_part", json!({ "path": "v2.ducad" }));
        assert_eq!(
            text(&r)["summary"]["bodies"].as_array().unwrap().len(),
            2,
            "{r}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// W0–W5 lewat MCP: brief → checks bersitasi → model → paket PDF →
    /// review → redline → revisi B. `approve_package` hanya headless.
    #[test]
    fn design_package_workflow() {
        let (mut s, dir) = server();
        assert_eq!(call(&mut s, 1, "new_part", json!({}))["isError"], false);
        let r = call(
            &mut s,
            2,
            "set_brief",
            json!({ "brief": { "title": "Mounting plate", "process": "cnc",
                "requirements": [{ "id": "R1", "text": "Plate 60 x 40 x $t mm" },
                                 { "id": "R2", "text": "Millable on 3 axes" }] } }),
        );
        assert_eq!(r["isError"], false, "{r}");
        assert_eq!(text(&r)["suggested_rule_pack"], "dfm-cnc");
        let r = call(
            &mut s,
            3,
            "set_params",
            json!({ "params": { "t": 8 } }),
        );
        assert_eq!(r["isError"], false, "{r}");
        let r = call(
            &mut s,
            4,
            "run_ops",
            json!({ "ops": [{ "op": "primitive", "id": "plate",
                              "shape": { "box": { "size": [60, 40, "$t"] } } }] }),
        );
        assert_eq!(r["isError"], false, "{r}");
        let r = call(
            &mut s,
            5,
            "set_checks",
            json!({ "checks": [{ "id": "size", "requirement": "R1", "check": "bbox_size",
                                 "body": "plate", "expect": [60, 40, "$t"] }],
                    "rule_packs": [{ "pack": "dfm-cnc", "requirement": "R2" }] }),
        );
        assert_eq!(r["isError"], false, "{r}");
        let checks = text(&r);
        assert_eq!(checks["fail"], 0, "{checks}");
        assert_eq!(checks["traceability"]["verified"], 2);
        assert!(checks["results"][1]["citation"].is_string());

        let r = call(
            &mut s,
            6,
            "build_package",
            json!({ "path": "plate-package.pdf", "date": "2026-10-13", "reports_dir": "reports" }),
        );
        assert_eq!(r["isError"], false, "{r}");
        let built = text(&r);
        let kinds: Vec<&str> = built["sheets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["kind"].as_str().unwrap())
            .collect();
        assert_eq!(kinds, ["cover", "part", "compliance"]);
        assert!(dir.join("plate-package.pdf").is_file());
        assert!(dir.join("reports/traceability.md").is_file());
        // Pagar path tetap berlaku untuk tool baru.
        let r = call(&mut s, 7, "build_package", json!({ "path": "/tmp/keluar.pdf" }));
        assert_eq!(r["isError"], true);

        let r = call(&mut s, 8, "submit_for_review", json!({ "description": "First issue", "by": "ana" }));
        assert_eq!(text(&r)["state"], "in_review");
        let r = call(&mut s, 9, "add_redline", json!({ "text": "Make it 10 thick", "position": [40, 250] }));
        assert_eq!(text(&r)["added"]["id"], "RL1");
        // Redline terbuka menghalangi persetujuan.
        let r = call(&mut s, 10, "approve_package", json!({ "by": "budi" }));
        assert_eq!(r["isError"], true, "{r}");
        assert!(text(&r)["error"]["message"].as_str().unwrap().contains("redline"));
        let r = call(&mut s, 11, "set_params", json!({ "params": { "t": 10 } }));
        assert_eq!(r["isError"], false, "{r}");
        let r = call(&mut s, 12, "resolve_redline", json!({ "id": "RL1", "resolution": "set_params t = 10" }));
        assert_eq!(text(&r)["open"], 0);
        let r = call(&mut s, 13, "approve_package", json!({ "by": "budi", "date": "2026-10-13" }));
        assert_eq!(r["isError"], false, "{r}");
        assert_eq!(text(&r)["state"], "approved");

        // Perubahan setelah disetujui → draf lagi; pengajuan berikutnya revisi B.
        call(&mut s, 14, "set_params", json!({ "params": { "t": 12 } }));
        let r = call(&mut s, 15, "package_status", json!({}));
        assert_eq!(text(&r)["state"], "draft");
        assert_eq!(text(&r)["approval_stale"], true);
        let r = call(&mut s, 16, "submit_for_review", json!({ "description": "Thicker plate" }));
        assert_eq!(text(&r)["revision"], "B");

        // Status rilis, brief, dan redline ikut tersimpan di berkas.
        call(&mut s, 17, "save_part", json!({ "path": "plate.ducad" }));
        let r = call(&mut s, 18, "open_part", json!({ "path": "plate.ducad" }));
        let sid = text(&r)["session"].as_str().unwrap().to_string();
        let r = call(&mut s, 19, "package_status", json!({ "session": sid }));
        assert_eq!(text(&r)["revision"], "B");
        assert_eq!(text(&r)["history"].as_array().unwrap().len(), 2);
        let r = call(&mut s, 20, "get_brief", json!({ "session": sid }));
        assert_eq!(text(&r)["brief"]["title"], "Mounting plate");
        let r = call(&mut s, 21, "list_redlines", json!({ "session": sid, "all": true }));
        assert_eq!(text(&r)["redlines"][0]["resolved"], true);

        // Katalog check dan paket aturan lewat get_schema.
        let r = call(&mut s, 22, "get_schema", json!({ "checks": true }));
        assert!(text(&r)["checks"].as_array().unwrap().iter().any(|c| c["check"] == "hole_web"));
        let r = call(&mut s, 23, "get_schema", json!({ "check": "fit" }));
        assert_eq!(text(&r)["schema"]["properties"]["check"]["enum"][0], "fit");
        let r = call(&mut s, 24, "get_schema", json!({ "check": "nope" }));
        assert_eq!(r["isError"], true);

        // Resource dan prompt baru.
        let read = |s: &mut Server, uri: &str| {
            let msg = json!({ "jsonrpc": "2.0", "id": 30, "method": "resources/read", "params": { "uri": uri } });
            handle_message(s, &msg.to_string()).unwrap()
        };
        let packs = read(&mut s, "ducad://rule-packs");
        assert!(packs["result"]["contents"][0]["text"].as_str().unwrap().contains("dfm-sheet-metal"));
        let firm = read(&mut s, "ducad://firm");
        assert!(firm["result"]["contents"][0]["text"].as_str().unwrap().contains("general_tolerance"));
        let prompt = handle_message(
            &mut s,
            r#"{"jsonrpc":"2.0","id":31,"method":"prompts/get","params":{"name":"revise_from_redlines","arguments":{}}}"#,
        )
        .unwrap();
        let body = prompt["result"]["messages"][0]["content"]["text"].as_str().unwrap();
        assert!(body.contains("list_redlines") && body.contains("do not approve"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn oversized_text_is_truncated() {
        let big = json!({ "items": (0..20000).map(|i| json!({ "i": i, "pad": "xxxxxxxxxx" })).collect::<Vec<_>>() });
        let t = ducad_engine::tooling::compact_text(big);
        assert!(t.len() <= ducad_engine::tooling::MAX_TEXT_BYTES);
        let v: Value = serde_json::from_str(&t).unwrap();
        assert_eq!(v["truncated"], true);
    }

    /// Tool `verify` (gerbang rilis): STEP asing lulus, lubang hilang gagal
    /// dengan kode alasan stabil, regresi terhadap baseline, dan berkas
    /// laporan yang sama dengan `ducad-cli verify`.
    #[test]
    fn verify_tool_gates_foreign_step_files() {
        let (mut s, dir) = server();
        let fix = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../ducad-cli/tests/verify-corpus/fixtures"
        );
        for f in [
            "plate-1-ok.step",
            "plate-1-drop_hole.step",
            "plate-1.verify.json",
        ] {
            std::fs::copy(format!("{fix}/{f}"), dir.join(f)).unwrap();
        }
        let r = call(
            &mut s,
            1,
            "verify",
            json!({
                "path": "plate-1-ok.step", "spec_path": "plate-1.verify.json", "out_dir": "rep"
            }),
        );
        assert_eq!(r["isError"], false, "{r}");
        let v = text(&r);
        assert_eq!(v["verdict"], "pass", "{v}");
        assert!(v["failing"].as_array().unwrap().is_empty());
        assert!(!v["not_checked"].as_array().unwrap().is_empty());
        let report: Value = serde_json::from_str(
            &std::fs::read_to_string(dir.join("rep/verify-report.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(report["schema"], "ducad.verify-report/1");
        assert!(dir.join("rep/verify-report.md").exists());

        let r = call(
            &mut s,
            2,
            "verify",
            json!({
                "path": "plate-1-drop_hole.step", "spec_path": "plate-1.verify.json",
                "baseline_path": "plate-1-ok.step"
            }),
        );
        let v = text(&r);
        assert_eq!(v["verdict"], "fail");
        let codes: Vec<&str> = v["failing"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["reason_code"].as_str().unwrap())
            .collect();
        assert!(codes.contains(&"HOLE_MISSING_OR_MISPLACED"), "{codes:?}");
        assert!(v["regression_violations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["metric"] == "holes"));

        // Berkas tak terbaca = error, tidak pernah lulus.
        std::fs::write(
            dir.join("broken.step"),
            "ISO-10303-21;\nEND-ISO-10303-21;\n",
        )
        .unwrap();
        let r = call(
            &mut s,
            3,
            "verify",
            json!({
                "path": "broken.step", "spec_path": "plate-1.verify.json"
            }),
        );
        assert_eq!(r["isError"], true);
        assert_eq!(text(&r)["verdict"], "error", "{r}");

        // Spec rusak dan path di luar root ditolak sebagai error alat.
        let r = call(
            &mut s,
            4,
            "verify",
            json!({
                "path": "plate-1-ok.step", "spec": { "schema": "ducad.verify/1", "units": "in" }
            }),
        );
        assert_eq!(r["isError"], true);
        let r = call(
            &mut s,
            5,
            "verify",
            json!({ "path": "../../etc/hosts", "spec": {} }),
        );
        assert_eq!(r["isError"], true);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
