# DuCAD Verify: release gate for mechanical parts

`ducad-cli verify` checks a part against a written statement of design intent
and gives one verdict: **pass**, **fail** or **error**. It is built for parts
that nobody modelled by hand (output of an AI agent, a configurator or a
script) and for parts that come from a supplier in another CAD system. It
reads STEP from any CAD system, so it does not care what made the part.

```
ducad-cli verify bracket.step --spec bracket.verify.json --out report/
```

The spec is written from the requirements, not from the model. That
separation is the point: the generator and the checker don't share
assumptions.

## What it does and does not tell you

A **pass** means that every check in the spec ran on the exact file whose
SHA-256 is listed in the report, and every one was within tolerance. It is
**not** a statement that the part is correct or fit for purpose. Anything that
is not a check in the spec was not verified. Every report says so in its
`scope` field and lists what was never examined in `not_checked`:

- features, dimensions and tolerances that no check names;
- drawing annotations and PMI/GD&T inside the file;
- material grade, heat treatment, surface finish and coating.

Three rules hold:

1. **An error never passes.** If the part cannot be read, the verdict is
   `error`; a check that cannot be measured counts as failed.
2. **Same inputs, same bytes.** The report contains no timestamp or machine
   path, so rerunning gives a byte-identical `verify-report.json`.
3. **Reason codes are stable.** A code, once published, keeps its meaning;
   build automation on `reason_code`, not on message text.

## Inputs

| Part | Read as |
|---|---|
| `.step`, `.stp` (AP203, AP214, AP242) | Exact B-rep solids, one body per solid. Open shells (surface bodies) are reported and ignored. |
| `.ops.json` | DuCAD OpFile, replayed. |
| `.ducad` | DuCAD file; must replay from its oplog (a stale file is an error). |

STEP specifics:

- Body names come from the STEP product labels (`Bracket` → `bracket`),
  otherwise `body_1`, `body_2`, … by decreasing volume. With one body, use
  `"body": "*"` in the spec.
- Two checks are always added for STEP input:
  `verify/import_complete` (error severity: every solid in the file was
  read; otherwise `IMPORT_INCOMPLETE`) and `verify/import_exact` (warning
  severity: geometry is exact B-rep, not facets; otherwise `IMPORT_FACETED`).
- `verify/valid` runs first for every input: every body must be a valid
  closed solid (`INVALID_BREP`).

[STATUS_IMPOR_STEP.md](STATUS_IMPOR_STEP.md) has measured STEP import
coverage.

## The spec (`*.verify.json`)

```json
{
  "schema": "ducad.verify/1",
  "units": "mm",
  "process": "cnc",
  "requirements": [
    { "id": "R1", "text": "plate 60 x 40 x 8 mm" },
    { "id": "R2", "text": "4 through holes 6.6 mm at 6 mm from the edges" }
  ],
  "rule_packs": ["dfm-cnc"],
  "checks": [
    { "id": "size", "requirement": "R1", "check": "bbox_size", "body": "*",
      "expect": [60, 40, 8], "tol": 0.05 },
    { "id": "holes", "requirement": "R2", "check": "hole_pattern", "body": "*",
      "diameter": 6.6, "count": 4, "spacing": 28, "through": true },
    { "id": "hole-1", "requirement": "R2", "check": "hole_at", "body": "*",
      "diameter": 6.6, "at": [6, 6, 4], "axis": "z", "through": true }
  ],
  "regression": { "volume_pct": 0.5, "bbox_mm": 0.05 }
}
```

| Field | Meaning |
|---|---|
| `schema` | Must be `"ducad.verify/1"`. |
| `units` | Only `"mm"`. |
| `process` | Free label, copied into the report. |
| `requirements` | `{id, text}`; a check traces to one with `"requirement"`. The report shows each requirement as pass/fail. |
| `rule_packs` | Ready-made cited checks: `dfm-cnc`, `dfm-fdm`, `dfm-injection`, `dfm-sheet-metal`, `iso-2768`, `fea-safety`, or `{"pack": …, "vars": {…}}`. |
| `checks` | Explicit checks, same format as DuCAD design checks. Per check: `id`, `requirement`, `citation`, `severity` (`error` by default; `warning` reports but does not block). |
| `regression` | Limits used with `--baseline` (below). |

Unknown fields are rejected, and so is a spec with nothing to verify.
`ducad-cli schema --verify-spec` prints the full JSON Schema; point your
editor at it for completion.

### Design-intent checks

These are measured on B-rep faces, so they work on any STEP body without a
feature history.

| Check | Fields (default) | Passes when |
|---|---|---|
| `hole_at` | `diameter`, `at: [x,y,z]`, `axis?`, `tol` (0.02), `pos_tol` (0.05), `through?` | A hole of that diameter has its axis within `pos_tol` of `at`, parallel to `axis` if given, through or blind as required. |
| `hole_pattern` | `diameter`, `count`; `pcd` + `center?`, or `spacing`; `tol`, `pos_tol`, `through?` | Exactly `count` such holes: on a bolt circle of `pcd`, evenly spaced; or each with its nearest neighbour `spacing` away. |
| `feature_distance` | `a`, `b` (`{"hole": {diameter, near, tol?}}` or `{"plane": {normal, near}}`), `expect`, `tol` (0.05) | The two parallel features are `expect` ± `tol` apart. |
| `planar_face_at` | `normal`, `through: [x,y,z]`, `min_area?`, `tol` (0.05) | A flat face with that outward normal lies in the plane through `through` and covers that point. |
| `symmetry` | `axis`, `offset?`, `tol_pct` (0.5) | The body differs from its mirror image by at most `tol_pct` % of its volume. |

All other DuCAD checks work too: `bbox_size`, `bbox_max`, `volume`, `mass`,
`body_count`, `min_wall`, `hole_count`, `clearance`, `no_interference`,
`center_of_mass`, `moment_of_inertia`, the manufacturability checks
(`hole_depth_ratio`, `hole_web`, `min_internal_radius`, `min_draft_angle`,
`max_overhang`, `min_bend_radius`, …), `fit`, `general_tolerance`, and the
simulation checks when the part carries a study. Fields:
`ducad-cli schema --verify-spec`.

### Regression against a baseline

```
ducad-cli verify rev-b.step --spec part.verify.json --baseline rev-a.step
```

Compares each body of the revision with the baseline:

| Limit | Default | Fails when |
|---|---|---|
| `volume_pct` | 0.5 | Volume changes by more than this percentage. |
| `bbox_mm` | 0.05 | Any bounding-box corner moves more than this. |
| `center_of_mass_mm` | off | Center of mass moves more than this. |
| `holes` | true | The hole inventory (count per diameter, 0.01 mm) changes. |
| `allow_added_bodies` / `allow_removed_bodies` | false | A body appears or disappears. |

Set a limit to `null` to skip it. For OpFile and `.ducad` inputs the report
also lists parameter and operation changes. Regression catches drift that no
check was written for, but it cannot see a hole that moved while the
inventory, volume and bounding box stayed the same. Write `hole_at` checks
for positions that matter.

## Output

With `--out DIR`: `verify-report.json`, `verify-report.md` (a table for PR
comments), and with `--sign KEY` also `verify-report.json.sig`. Without
`--out`, a summary goes to stdout; `--json` prints the report instead.

The report is `ducad.verify-report/1`; `ducad-cli schema --verify-report`
prints its JSON Schema.

| Key | Content |
|---|---|
| `verdict` | `pass` / `fail` / `error`. |
| `inputs` | `{role, file, sha256, bytes}` for part, spec, baseline. |
| `engine` | Name and version that produced the report. |
| `part` | Format, bodies (bbox, volume, faces, hole inventory), STEP import info. |
| `checks` | Every check: `status`, `severity`, `measured`, `expected`, `message`, `location?`, `reason_code`, `reason {en, id}`. |
| `requirements` | Each spec requirement with its checks and status. |
| `regression` | Policy and per-body items with `violation`. |
| `summary` | Counts: pass, fail, error, warn, regression. |
| `not_checked`, `scope` | What the report does not cover. |
| `error` | Why the part could not be loaded (verdict `error`). |

`message` is diagnostic text from the engine and is currently in Indonesian.
`reason` gives the meaning of the stable code in English and Indonesian.

### Exit codes

| Code | Meaning |
|---|---|
| 0 | pass |
| 1 | the part could not be loaded (the report, verdict `error`, is still written) |
| 2 | usage error: bad arguments, unreadable or invalid spec |
| 3 | fail (a blocking check or a regression limit), or an attestation that does not check out |
| 5 | `--timeout SECONDS` exceeded |

### Reason codes

| Code | Meaning |
|---|---|
| `OK` | Passed. |
| `NOT_EVALUATED` | Could not be measured; counts as not passed. |
| `INVALID_BREP` | The solid geometry is not valid. |
| `IMPORT_INCOMPLETE` | Part of the STEP file could not be read. |
| `IMPORT_FACETED` | Geometry is faceted; measurements are approximate. |
| `HOLE_MISSING_OR_MISPLACED` | A required hole is missing or misplaced, or through/blind is wrong. |
| `HOLE_PATTERN_MISMATCH` | The hole pattern does not match. |
| `FEATURE_DISTANCE_OUT_OF_TOLERANCE` | A feature distance is out of tolerance. |
| `FACE_MISSING` | A required flat face is missing. |
| `ASYMMETRIC` | The part is not symmetric. |
| `BODY_COUNT_MISMATCH` | Wrong number of bodies. |
| `VOLUME_OUT_OF_RANGE` | Volume is outside the allowed range. |
| `BBOX_SIZE_MISMATCH` | Overall size does not match. |
| `BBOX_TOO_LARGE` | Part is larger than allowed. |
| `MASS_OUT_OF_RANGE` | Mass is outside the allowed range. |
| `WALL_TOO_THIN` | A wall is thinner than the minimum. |
| `HOLE_COUNT_MISMATCH` | Wrong number of holes of that diameter. |
| `CLEARANCE_TOO_SMALL` | Clearance is below the minimum. |
| `INTERFERENCE` | Bodies overlap. |
| `CENTER_OF_MASS_OFFSET` | Center of mass is out of position. |
| `INERTIA_OUT_OF_RANGE` | Moment of inertia is out of range. |
| `STRESS_TOO_HIGH`, `DISPLACEMENT_TOO_HIGH`, `SAFETY_FACTOR_TOO_LOW`, `FREQUENCY_TOO_LOW`, `BUCKLING_FACTOR_TOO_LOW`, `TEMPERATURE_TOO_HIGH` | Simulation limits. |
| `BEND_RADIUS_TOO_SMALL`, `FLANGE_TOO_SHORT`, `HOLE_TOO_DEEP`, `HOLE_WEB_TOO_THIN`, `DRAFT_INSUFFICIENT`, `OVERHANG_TOO_LARGE`, `INTERNAL_RADIUS_TOO_SMALL`, `THREAD_ENGAGEMENT_SHORT` | Manufacturability limits. |
| `STACKUP_TOO_LARGE`, `FIT_OUT_OF_RANGE`, `TOLERANCE_CLASS_UNACHIEVABLE` | Tolerance limits. |
| `REGRESSION` | The revision drifted from its baseline beyond the policy. |
| `CHECK_FAILED` | Any other failed check. |

## Release package

`--package` (with `--out`) builds `DIR/package/` only when the verdict is
pass: the part as STEP, a drawing PDF, a BOM CSV and the reports. A part that
fails gets no package.

## Signed reports

A signed report lets someone else (a customer, a supplier, an auditor) check
later that a report came from your gate and was not edited.

```sh
ducad-cli keygen ci                       # writes ci.key (secret, mode 0600) and ci.pub
ducad-cli verify part.step --spec part.verify.json --out r/ --sign ci.key
ducad-cli verify --check-attestation r/verify-report.json --pubkey ci.pub part.step
```

The attestation (`ducad.verify-attestation/1`) is an Ed25519 signature over
the report in canonical JSON (sorted keys, no whitespace), plus the report's
SHA-256, the public key and its id. `--check-attestation` prints:

- `valid`: the report is unchanged and the signature is correct, and, when
  `--pubkey` is given, it was made with that key;
- `trusted_key`: the signer is the `--pubkey` key;
- `verdict`: the verdict inside the report;
- `part_matches` (when the part file is given): its SHA-256 equals the one
  in the report.

It exits 0 when `valid` holds and, if a part file was given, `part_matches`
too; otherwise 3. It does not look at the report's verdict: a validly signed
`fail` report checks out as authentic. Without `--pubkey` any correctly
signed report is `valid`, so pass `--pubkey` to require a known signer. A
signature records who ran the gate on which bytes; it adds nothing to what
the checks cover.

## CI

GitHub: copy [ci/ducad-verify.yml](ci/ducad-verify.yml) to
`.github/workflows/`. Put each spec next to its part with the same stem
(`parts/bracket.step` + `parts/bracket.verify.json`). On a pull request the
action verifies every part, compares it with the base branch, posts the
Markdown report as a comment, uploads the reports as an artifact and fails
the job if any part does not pass. Inputs: `specs`, `version`,
`baseline-ref`, `comment`, `package`, `sign-key`, `timeout`, `out`.

Any other CI: run `ducad-cli verify` and use the exit code.

## From the editor

Command palette → **Verify part (release gate)** opens the Verify panel. It
runs the same engine as `ducad-cli verify` and saves byte-identical report
files.

1. **Part**: the open model, or a `.step`/`.stp`/`.ducad`/`.ops.json` file.
   The open model is verified as the `.ducad` that *Save* would write. If it
   is unsaved or differs from the file on disk, the panel says so: the
   SHA-256 in the report is then of the model in memory.
2. **Spec**: a `*.verify.json`. The panel shows how many requirements, checks
   and rule packs it holds, or why it is invalid. *Draft from model checks*
   writes a spec from the model's design checks and its brief requirements;
   review it against the real requirements before relying on it.
3. **Baseline** (optional, under "Regression"): an earlier revision.
4. **Verify** runs in the background. *Cancel* discards the result; a large
   STEP import keeps running until it finishes.

The result reads top-down:

- a verdict banner (icon, word and colour): PASS, FAIL or ERROR, with one
  sentence saying how many checks failed and the part's SHA-256;
- **Requirements**: each requirement met / not met / untraced, with its
  failing checks underneath;
- **Checks**: failures first, then not-measured, warnings, and passes
  (folded). Each row shows the stable reason text, measured vs expected,
  the reason code (copyable) and the citation. Rows from the open model
  move the camera to the location when clicked;
- **Regression**: metric, baseline, this revision, limit;
- **Scope**: what the report does not cover, STEP import notes, and the
  digest of every input.

When the open model changes after a run, the banner dims and asks you to
verify again. *Save report* writes the JSON and a `.md` beside it; *Copy
summary* copies the Markdown for a pull request or chat.

## AI agents (MCP)

The `ducad-mcp` server has a `verify` tool backed by the same engine. It
verifies a file in the workspace (`path`) or the open part, against `spec`,
`spec_path`, or the part's own checks, with optional `baseline_path` and
`out_dir`. It returns the verdict, the failing checks with reason codes and
locations, regression violations, and the `not_checked` list. The
`model_part` prompt tells the agent to run it and not to call a part done
unless it passes.

## Known limits

- STEP import: some large files time out, and some AP242 edition-3 files
  have faces that cannot be meshed (verdict `fail`, never a false pass).
  Numbers are in [STATUS_IMPOR_STEP.md](STATUS_IMPOR_STEP.md). Use
  `--timeout` in CI.
- PMI/GD&T in the STEP file is not read. State tolerances in the spec.
- Engine `message` text is Indonesian; `reason` is bilingual.
- Hole checks find cylindrical holes. Slots, threads modelled as helices and
  non-cylindrical openings are not recognized as holes.
