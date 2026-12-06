# Probe 05 — `gui_xpaths.json` provenance

| Field | Value |
|---|---|
| Task | RT05 |
| Status | `PASS` (decision made; a residual `BLOCKING:` is carried for the optional bundle step) |
| Date | 2026-12-06 |
| Host | `Darwin 27.3.0 arm64` |
| Asset pin | `vendor/saltrouter-cli` @ `2a1303c0e5c1b9fd779a87623be5ab954aae6255` |
| Decision unblocked | `RFR-51` — `commands` / `paths` provenance; feeds RT77 |
| Blocking | residual: `BLOCKING: gui_xpaths.json provenance is unresolved.` — does not gate RT77 |

This probe reads the pinned saltrouter-cli asset and its repository metadata, records what it
actually observed, and states one recommendation for RT77. It never copies the asset into this
repository and never contacts a modem.

## 1 Red step — evidence checklist (fixed before inspecting the asset)

Four items decide this probe. Each item is answered only by evidence found in the pinned tree. The
failure condition is the default: if the evidence is absent, the item is unresolved.

| # | Checklist item | Question the evidence must answer | Evidence required | Failure condition |
|---|---|---|---|---|
| 1 | Origin | Where did the bytes come from? | A statement in the saltrouter repo naming the upstream source file; the file's own headers or comments; commit history | No statement, or a statement naming a third party with no further explanation → unresolved |
| 2 | Licence signal | What licence is offered over *these bytes*? | The repository `LICENSE`, the packaging metadata, any per-file or per-directory notice | A repo-wide licence with no data-specific scope → unresolved |
| 3 | Derivation | Is the asset authored, or copied/transformed from someone else's work? | The author's own description of how the file was produced | A transformation of a third-party artefact → provenance depends on that party |
| 4 | Redistribution risk | May this repo redistribute the bytes under its own MIT? | A grant covering the derived data, or an attribution/permission record | No grant from the upstream rights holder → do **not** bundle |

Recorded expectation before reading: items 1 and 3 would name an upstream artefact, and item 2
would find only a repo-level MIT grant with no data-specific scope. If both hold, item 4 fails and
the recommendation is the named exclusion, consistent with `docs/LICENSING.md:15-21`.

## 2 Green step — what the pinned tree actually contains

### 2.1 Asset measurement

Run from `vendor/saltrouter-cli`:

```console
$ wc -c src/saltrouter_cli/data/gui_xpaths.json
  368674 src/saltrouter_cli/data/gui_xpaths.json
$ wc -l src/saltrouter_cli/data/gui_xpaths.json
       0 src/saltrouter_cli/data/gui_xpaths.json
$ shasum -a 256 src/saltrouter_cli/data/gui_xpaths.json
5f64858582b8ef6d61f6b76c6823e9281cdcde52ebbeb816aecb487415ee2010  src/saltrouter_cli/data/gui_xpaths.json
```

JSON entry count, computed with an inline `python3` script that calls `json.load` and `len`:

```console
type: dict
entries: 3419
names: 3419   distinct xpaths: 2857   duplicate targets: 562
all keys str: True   all vals str: True
top path segment: [('Device', 3419)]
values beginning 'Device/': 3415   values equal to 'Device': 4
```

The four non-`Device/…` values are `Device.rpc`, `trafficStats.rpc`, `rpc.firmwareUpgrade` and
`mesh.extenderLog.rpcExtender.device`; all four map to the bare string `Device`.

Observed size and entry count match the task sheet (`docs/epic-task-sheets/00-RE0-walking-skeleton.md:129`)
and the source inventory (`docs/source-inventory.md:118-119`). `wc -l` returns 0: the file is one
minified line with no trailing newline, so every asset citation below is `gui_xpaths.json:1`.

### 2.2 Repository metadata

```console
$ git -C vendor/saltrouter-cli log --oneline -- src/saltrouter_cli/data/gui_xpaths.json
6f6a2ee Initial release: agent-first CLI for Salt Fiber Box (Sagemcom XMO) routers
$ git -C vendor/saltrouter-cli log --oneline
2a1303c Add project URLs
6f6a2ee Initial release: agent-first CLI for Salt Fiber Box (Sagemcom XMO) routers
$ git -C vendor/saltrouter-cli show 6f6a2ee:src/saltrouter_cli/data/gui_xpaths.json | wc -c
  368674
$ git -C vendor/saltrouter-cli diff 6f6a2ee..HEAD -- src/saltrouter_cli/data/gui_xpaths.json
(no output)
$ git -C vendor/saltrouter-cli status --porcelain | wc -l
       0
```

The asset has one commit, the initial release, by `Flurin <flurin.laim@gmail.com>` on
`Wed Sep 30 10:25:44 2026 +0200`. The later commit does not touch it, so the bytes at the pin are
the bytes first published. There is no provenance commit, no re-vendor commit and no licence change
commit (`git log --oneline -- LICENSE` returns `6f6a2ee` only). The tree is clean at the pin.

## 3 Evidence per checklist item

### 3.1 Origin

The author names the upstream file inside the repository:

> `vendor/saltrouter-cli/AGENTS.md:25`
> ``- `data/gui_xpaths.json` is the flattened `$.xpaths` object from the router GUI's `js/scripts.js`.``

`js/scripts.js` is a file served by the Sagemcom router firmware. It is not part of
saltrouter-cli and no copy of it is in the pinned tree: `git ls-files | grep -c scripts.js`
prints `0`, and the only file under `src/saltrouter_cli/data/` is the flattened asset.

**Result: origin is a third-party firmware artefact.**

### 3.2 Licence signal

The repository offers MIT over the project, with no data-specific scope:

> `vendor/saltrouter-cli/LICENSE:1` — `MIT License`
> `vendor/saltrouter-cli/LICENSE:3` — `Copyright (c) 2026 Flurin`
> `vendor/saltrouter-cli/LICENSE:12-13` —
> `The above copyright notice and this permission notice shall be included in all` /
> `copies or substantial portions of the Software.`

> `vendor/saltrouter-cli/pyproject.toml:6` — `license = "MIT"`
> `vendor/saltrouter-cli/pyproject.toml:7` — `license-files = ["LICENSE"]`

Searching the pinned tree for a data notice found nothing: `grep -rn "scripts.js|extracted
from|derived|provenance|third.party|NOTICE"` over `*.md`, `*.py` and `*.toml` returns exactly two
lines — `AGENTS.md:25` and `cli.py:304`. There is no `NOTICE` file, no per-file header (the asset is
minified JSON with no comment syntax), and no attribution to Sagemcom anywhere.

The README carries a disclaimer, not a grant:

> `vendor/saltrouter-cli/README.md:123` — `Not affiliated with Salt Mobile SA or Sagemcom.`

**Result: the only licence signal is Flurin's MIT over the project. Nothing scopes the data, and
nothing records permission from the upstream rights holder.**

### 3.3 Derivation

The author states the transformation in the maintainer notes and in the README; the command
docstring states it again:

> `vendor/saltrouter-cli/README.md:6` —
> `It speaks the router's own web-GUI protocol, reverse-engineered from the GUI JavaScript,`

> `vendor/saltrouter-cli/src/saltrouter_cli/cli.py:304` —
> `"""Search the xpath catalog extracted from the router web GUI (~3.4k named xpaths).`

> `vendor/saltrouter-cli/README.md:44` —
> `| Discovery | `commands` (machine-readable spec), `paths TERMS…` (≈3.4k xpaths from the web GUI) |`

The asset's own shape agrees with "flattened `$.xpaths`": a flat object of 3,419 string names to
3,419 string XPaths, 2,857 of them distinct (562 duplicate targets), every value rooted at `Device`
(`gui_xpaths.json:1`). That is a name→XPath dictionary lifted from a GUI, not an authored catalogue.

**Result: derived by flattening a third-party file. There is no independent authorship claim for
the mapping.**

### 3.4 Redistribution risk

How the asset travels today:

> `vendor/saltrouter-cli/src/saltrouter_cli/cli.py:296-297` —
> `def _catalog() -> dict[str, str]:` /
> `return json.loads(resources.files("saltrouter_cli").joinpath("data/gui_xpaths.json").read_text())`

The file sits in the package directory and is read at runtime through `importlib.resources`, so it
is distributed as package data. The sdist exclusion list does not exclude it:

> `vendor/saltrouter-cli/pyproject.toml:39-40` —
> `[tool.hatch.build.targets.sdist]` / `exclude = [".env", ".env.*", "*.json.bak"]`

Three facts combine into the risk:

1. The bytes are a transformation of Sagemcom firmware content (`AGENTS.md:25`).
2. The only licence text is Flurin's MIT over the project (`LICENSE:1-3`), which cannot convey
   rights Flurin does not hold.
3. There is no Sagemcom permission, attribution, or data licence in the tree.

Redistributing the file from this repository would therefore assert an MIT grant over
firmware-derived data that its rights holder has not made. Tooling would not catch it: an
`include_bytes!` bundle carries no separate licence metadata, and `cargo deny` would inspect only
this repository's own declared dependencies and licence.

**Result: redistribution is not cleared.**

### 3.5 Adversarial pass — attempts to overturn the finding

Both attempts fail:

- *"The mapping is functional data, so it is not protectable."* This may be argued in some
  jurisdictions, but the probe has no legal opinion and no evidence of a rights-holder position. An
  argument is not a licence, so the conservative action is unchanged.
- *"MIT covers the whole repository, so it covers the data."* `LICENSE:5-6` grants over "this
  software and associated documentation files (the "Software")" as published by Flurin. A grant
  cannot exceed the grantor's rights, and `AGENTS.md:25` states the content is not Flurin's.

No evidence contradicts `docs/LICENSING.md:15-21`. The evidence strengthens it, so no new
`BLOCKING:` is opened.

## 4 Recommendation and consequence

**Recommendation: do not bundle `gui_xpaths.json`.** Ship `paths` as a named exclusion that returns
a typed "catalog unavailable" error. This matches the existing decision:

> `docs/LICENSING.md:18-21` — "**Do not bundle it** into this repo until a provenance/licensing
> assessment clears it. The `paths` command's data asset is therefore a named exclusion pending
> that assessment"
> `docs/DESIGN.md:898-900` — "Until assessed, the asset is **not bundled**; `paths` returns a clear
> "catalog unavailable" error. If the assessment clears it, embed with `include_bytes!` and load
> once."
> `docs/PARITY.md:909` — "`gui_xpaths.json` / `paths` | `byte` row, provenance blocked | … If not
> cleared, `paths` becomes a named exclusion with a "catalog unavailable" error …; the command
> still exists."

Consequence for RT77 (`docs/epic-task-sheets/07-RE7-cli-read-surface.md:179-180`):

- `commands` is unaffected. It walks the `clap` tree and needs no data asset (`docs/DESIGN.md:896-897`).
- `paths` still exists, still appears in `commands`, and returns a typed error exit. No
  `include_bytes!`, no embedded blob, and the search test asserts the typed error instead of a
  result set. The parity row for `paths` (`docs/PARITY.md:346`) stays `unverified` and never claims
  `byte`.
- The error's exit code is not invented here. `docs/DESIGN.md:860-871` lists codes 0–7 with no
  "catalog unavailable" row. RT77 must either map the typed error to the defined-but-unused code 1
  (`docs/DESIGN.md:865`) or amend `docs/DESIGN.md` §12.3 in the same PR (change control,
  `docs/epic-task-sheets/00-RE0-walking-skeleton.md:455`).
- Reversal cost is low: if an assessment clears the asset, RT77 swaps one loader seam to
  `include_bytes!` and loads once, exactly as `docs/DESIGN.md:900` describes.

## 5 Decision, blocking and owner

- **Decision unblocked:** `RFR-51` (`docs/PROJECTPLAN.md:624`), the `commands` / `paths`
  provenance row. RT77 proceeds now on the exclusion path; its bundle step is decided, not
  deferred (`docs/PROJECTPLAN.md:100`, `:708-710`).
- **Residual blocking, carried verbatim:** `BLOCKING: gui_xpaths.json provenance is unresolved.` —
  368,674 bytes, 3,419 entries (`docs/PARITY.md:936-938`, `docs/PROJECTPLAN.md:100`). This gates
  only the optional `include_bytes!` bundle, never RT77's `paths` implementation.
- **Owner and next step:** the plan owner (repository owner, Mark Buckaway) commissions a written
  provenance/licensing assessment of `js/scripts.js` and the flattened catalogue, or obtains
  permission and attribution terms from the upstream rights holder. The assessor records the
  outcome in `docs/LICENSING.md` §"`gui_xpaths.json` provenance" and then updates `docs/PARITY.md`
  §7.2. An engineering agent cannot clear a third-party licence, and this probe does not.
- **Assessment outcome vocabulary:** cleared → embed with `include_bytes!` and load once; not
  cleared → keep the exclusion permanently and record `paths` as a final named exclusion at cutover.
- **Index handoff (owner action, not this file):** `docs/spikes/00-index.md:17` still reads
  `pending` for `05-xpaths-provenance`; only the index owner updates that row.

## 6 Scope discipline

- No modem contact: every command above reads local files or local git metadata.
- No copy and no vendor: the asset was read in place and hashed. It is not in this repository and
  not added to it; `vendor/` stays git-ignored (`.gitignore:4`, `docs/PINS.md:6-9`).
- `git -C vendor/saltrouter-cli status --porcelain | wc -l` printed `0`: the pin is clean.
- Observed values match the pinned expectations in `docs/epic-task-sheets/00-RE0-walking-skeleton.md:129`
  (368,674 bytes, 3,419 entries), so the probe validates against the sheet rather than restating it.
