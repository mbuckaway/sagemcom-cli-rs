# Probe 04 — float-formatting corpus

| Field | Value |
|---|---|
| Task | RT04 |
| Status | `PASS` |
| Date | 2026-12-06 |
| Host | `Darwin 27.3.0 arm64` |
| Decision unblocked | `RFR-31` — the `-o json` / `-o jsonl` tier (`PARITY.md` §4.4) |
| Blocking | none |

Every output surface takes the `semantic` tier. The four values the task names match on
`serde_json` 1.0.154. Some boundary values do not, for example `1e-7` and `1e-5`. They spell
differently from Python `float.__repr__`. That failure of condition (a) in `PARITY.md` §2.2 removes
the `byte` claim from `stdout compact`, `jsonl` and the legacy `req` body. Condition (c) also fails
on stderr and on the legacy `req` body for non-ASCII text. `serde_json` writes raw UTF-8 and Python
writes `\uXXXX`. No surface earns `byte` as its general contract.

This probe compares serializers only. It ran no CLI binary, opened no socket, and did not touch the
modem.

## 1 Red step — corpus table and predicted spellings

This table was written before any command ran. Each cell holds the spelling the probe expects. A
cell marked `n/a` means the surface never carries that value (the oracle sends no float on stderr).
The last column holds the prediction for Rust `serde_json` with `preserve_order`. Section 3.6
records which predictions held.

Streams and their oracle serializer:

- **stdout compact** — `json.dumps(obj, separators=(",", ":"), ensure_ascii=False)` then one `"\n"`
  (`output.py:118`, `:137-138`).
- **jsonl** — one `json.dumps(r, separators=(",", ":"), ensure_ascii=False)` per row, rows joined by
  `"\n"`, then one `"\n"` (`output.py:99-101`, `:137-138`).
- **stderr** — `json.dumps({"error": {...}}, separators=(",", ":"))` then one `"\n"`. The default
  is `ensure_ascii=True` (`output.py:141-142`).
- **legacy `req`** — `json.dumps(payload, separators=(",", ":"))` as the form value. The default is
  `ensure_ascii=True` (`client.py:310`, `sr_client.py:208`).

| # | Value | stdout compact (predicted) | jsonl (predicted) | stderr (predicted) | legacy `req` (predicted) | Rust `serde_json` (predicted) |
|---|---|---|---|---|---|---|
| F1 | `1e20` | `1e+20` | `1e+20` | `n/a` | `1e+20` | `1e20` |
| F2 | `1.0` | `1.0` | `1.0` | `n/a` | `1.0` | `1.0` |
| F3 | `-0.0` | `-0.0` | `-0.0` | `n/a` | `-0.0` | `-0.0` |
| F4 | `0.123456789012345678901234567890` | `0.12345678901234568` | `0.12345678901234568` | `n/a` | `0.12345678901234568` | `0.12345678901234568` |
| S1 | `1e-7` (supplementary) | `1e-07` | `1e-07` | `n/a` | `1e-07` | `1e-7` |
| S2 | `"café"` (supplementary, non-ASCII) | `"café"` | `"café"` | `"caf\u00e9"` | `"caf\u00e9"` | `"café"` |

Predicted divergences: F1 and S1 differ from Python on condition (a). S2 differs on condition (c)
for stderr and `req`. The probe must confirm or refute each prediction with literal bytes.

The S1 and S2 rows are supplementary. F1–F4 are the four values the task names. S1 and S2 test the
other two conditions of `PARITY.md` §2.2, which the classification needs.

## 2 Method

### 2.1 Oracle serializers

| Surface | Oracle call | Escape mode | Trailing newline |
|---|---|---|---|
| stdout compact | `json.dumps(obj, separators=(",", ":"), ensure_ascii=False)` (`output.py:118`) | raw UTF-8 | one `0x0a` (`output.py:137-138`) |
| jsonl | one `json.dumps(r, separators=(",", ":"), ensure_ascii=False)` per row (`output.py:99-101`) | raw UTF-8 | one `0x0a` (`output.py:137-138`) |
| stderr | `json.dumps({"error": {...}}, separators=(",", ":"))` (`output.py:141-142`) | ASCII escape (default) | one `0x0a` (`:142`) |
| legacy `req` | `json.dumps(payload, separators=(",", ":"))` (`client.py:310`, `sr_client.py:208`) | ASCII escape (default) | none |

A `set` value is converted with `str(value)` before it enters the action (`client.py:723`). In
Python 3, `str(float)` equals `repr(float)`, so the same corpus rows apply. The probe checked this
equality for F1–F4, S1 and S3. Every pair was equal.

The oracle stderr envelope has no float field. Its call sites pass `code` (int), `xpath` (str),
`message` (str) and `type` (str), and no other extra (`cli.py:213-225`). So condition (a) is
vacuous for stderr.

### 2.2 Environment and versions

- Python 3.15.2 (`python3 -V`).
- rustc 1.100.1 and cargo 1.100.1.
- `serde_json` 1.0.154 with feature `preserve_order`. It depends on `zmij` 1.0.23 (the float
  formatter), `indexmap` 2.14.2 and `itoa` 1.0.19. The serializer calls
  `zmij::Buffer::format_finite` (`serde_json-1.0.154/src/ser.rs:1695-1696`).
- Control: `serde_json` 1.0.128 with `ryu` 1.0.23, the formatter before `zmij`. This control shows
  that the float spelling depends on the exact `serde_json` pin.
- Throwaway crates: `/tmp/re0-rt04-floats/with-order` (`preserve_order`), `sorted` (default map),
  `ryu` (`=1.0.128`) and `grid` (`=1.0.154`).

`cargo tree` for `with-order`:

```console
with-order v0.0.0 (/private/tmp/re0-rt04-floats/with-order)
└── serde_json v1.0.154
    ├── foldhash v0.2.0
    ├── indexmap v2.14.2
    │   ├── equivalent v1.0.3
    │   └── hashbrown v0.17.2
    ├── itoa v1.0.19
    ├── memchr v2.8.4
    ├── serde_core v1.0.229
    └── zmij v1.0.23
```

### 2.3 Commands

```sh
python3 /tmp/re0-rt04-floats/probe.py
/tmp/re0-rt04-floats/with-order/target/debug/with-order
/tmp/re0-rt04-floats/sorted/target/debug/sorted
python3 /tmp/re0-rt04-floats/grid.py
/tmp/re0-rt04-floats/grid/target/debug/grid
/tmp/re0-rt04-floats/ryu/target/debug/ryu-probe
```

The four throwaway crates built with `cargo build --offline`. Every build exited 0. All six commands
above exited 0.

## 3 Literal outputs

Each console line ends with one `0x0a` added by `print`. The payload is the bytes before that
newline. The `req` form value itself has no trailing newline.

### 3.1 Python 3.15.2 — named corpus, every stream

```console
python 3.15.2
F1 pyrepr=1e+20
F1 stdout-json={"v":1e+20}
F1 jsonl-row={"v":1e+20}
F1 req-json={"v":1e+20}
F2 pyrepr=1.0
F2 stdout-json={"v":1.0}
F2 jsonl-row={"v":1.0}
F2 req-json={"v":1.0}
F3 pyrepr=-0.0
F3 stdout-json={"v":-0.0}
F3 jsonl-row={"v":-0.0}
F3 req-json={"v":-0.0}
F4 pyrepr=0.12345678901234568
F4 stdout-json={"v":0.12345678901234568}
F4 jsonl-row={"v":0.12345678901234568}
F4 req-json={"v":0.12345678901234568}
S1 pyrepr=1e-07
S1 stdout-json={"v":1e-07}
S1 jsonl-row={"v":1e-07}
S1 req-json={"v":1e-07}
S2 pyrepr='café'
S2 stdout-json={"v":"café"}
S2 jsonl-row={"v":"café"}
S2 req-json={"v":"caf\u00e9"}
stderr oracle-ensure_ascii=True={"error":{"type":"router","message":"caf\u00e9","code":-3,"xpath":"Device/X"}}
stderr ensure_ascii=False={"error":{"type":"router","message":"café","code":-3,"xpath":"Device/X"}}
order json={"z":1,"a":2}
scalar F1=1e+20
scalar S2="café"
```

### 3.2 Rust `serde_json` 1.0.154 with `preserve_order` — named corpus, every stream

```console
F1 stdout-json={"v":1e+20}
F1 jsonl-row={"v":1e+20}
F1 req-json={"v":1e+20}
F2 stdout-json={"v":1.0}
F2 jsonl-row={"v":1.0}
F2 req-json={"v":1.0}
F3 stdout-json={"v":-0.0}
F3 jsonl-row={"v":-0.0}
F3 req-json={"v":-0.0}
F4 stdout-json={"v":0.12345678901234568}
F4 jsonl-row={"v":0.12345678901234568}
F4 req-json={"v":0.12345678901234568}
S1 stdout-json={"v":1e-7}
S1 jsonl-row={"v":1e-7}
S1 req-json={"v":1e-7}
S2 stdout-json={"v":"café"}
S2 jsonl-row={"v":"café"}
S2 req-json={"v":"café"}
stderr serde_json-default={"error":{"type":"router","message":"café","code":-3,"xpath":"Device/X"}}
order json={"z":1,"a":2}
scalar F1=1e+20
scalar S2="café"
```

The Rust program printed the same bytes for stdout, jsonl and `req`. `serde_json` has one number
serializer and no escape-mode switch. The three streams differ on the target only when the target
adds the stream's escape rule.

### 3.3 Boundary grid

Python 3.15.2:

```console
1e20	1e+20
1.0	1.0
-0.0	-0.0
0.123456789012345678901234567890	0.12345678901234568
1e-7	1e-07
1e-5	1e-05
1e-6	1e-06
1e-8	1e-08
1e-4	0.0001
1e15	1000000000000000.0
1e16	1e+16
1e17	1e+17
1e21	1e+21
1e22	1e+22
1.2345678901234567e20	1.2345678901234567e+20
5e-324	5e-324
1.7976931348623157e308	1.7976931348623157e+308
123456789012345678.0	1.2345678901234568e+17
0.1	0.1
0.2	0.2
1.5	1.5
2.5e-10	2.5e-10
```

Rust `serde_json` 1.0.154 (zmij):

```console
1e20	1e+20
1.0	1.0
-0.0	-0.0
0.123456789012345678901234567890	0.12345678901234568
1e-7	1e-7
1e-5	0.00001
1e-6	1e-6
1e-8	1e-8
1e-4	0.0001
1e15	1000000000000000.0
1e16	1e+16
1e17	1e+17
1e21	1e+21
1e22	1e+22
1.2345678901234567e20	1.2345678901234567e+20
5e-324	5e-324
1.7976931348623157e308	1.7976931348623157e+308
123456789012345678.0	1.2345678901234568e+17
0.1	0.1
0.2	0.2
1.5	1.5
2.5e-10	2.5e-10
```

Rust `serde_json` 1.0.128 (ryu):

```console
1e20	1e20
1.0	1.0
-0.0	-0.0
0.123456789012345678901234567890	0.12345678901234568
1e-7	1e-7
1e-5	0.00001
1e-6	1e-6
1e-8	1e-8
1e-4	0.0001
1e15	1000000000000000.0
1e16	1e16
1e17	1e17
1e21	1e21
1e22	1e22
1.2345678901234567e20	1.2345678901234567e20
5e-324	5e-324
1.7976931348623157e308	1.7976931348623157e308
123456789012345678.0	1.2345678901234568e17
0.1	0.1
0.2	0.2
1.5	1.5
2.5e-10	2.5e-10
```

### 3.4 Key-order control

The Python oracle prints `{"z":1,"a":2}` for the object built in that order. `serde_json` 1.0.154
prints the same with `preserve_order`. The same crate without the feature sorts the keys:

```console
order json={"z":1,"a":2}
order json={"a":2,"z":1}
```

The first line is `with-order`. The second line is `sorted`.

### 3.5 Hex dumps

```console
F1 stdout	{"v":1e+20}	7b 22 76 22 3a 31 65 2b 32 30 7d
F3 stdout	{"v":-0.0}	7b 22 76 22 3a 2d 30 2e 30 7d
S2 stdout	{"v":"café"}	7b 22 76 22 3a 22 63 61 66 c3 a9 22 7d
S2 req	{"v":"caf\u00e9"}	7b 22 76 22 3a 22 63 61 66 5c 75 30 30 65 39 22 7d
order	{"z":1,"a":2}	7b 22 7a 22 3a 31 2c 22 61 22 3a 32 7d
```

The `café` bytes are `63 61 66 c3 a9`. The stderr and `req` bytes are `63 61 66 5c 75 30 30 65 39`,
a literal backslash and the four ASCII digits, not the UTF-8 letter.

### 3.6 Prediction outcome

| Prediction | Observed | Result |
|---|---|---|
| F1 Rust `1e20` | `1e+20` on `serde_json` 1.0.154 | refuted |
| F1 Rust `1e20` | `1e20` on `serde_json` 1.0.128 with ryu | confirmed for that pin |
| F2 Rust `1.0` | `1.0` | confirmed |
| F3 Rust `-0.0` | `-0.0` | confirmed |
| F4 Rust `0.12345678901234568` | `0.12345678901234568` | confirmed |
| S1 Python `1e-07`, Rust `1e-7` | `1e-07`, `1e-7` | confirmed |
| S2 stdout and jsonl match | both `{"v":"café"}` | confirmed |
| S2 stderr and `req` differ | `caf\u00e9` vs `café` | confirmed |
| Order holds with `preserve_order` | `{"z":1,"a":2}` | confirmed |

F1 was refuted because `serde_json` 1.0.154 replaced ryu with zmij. The prediction held for the
older pin. This is the reason the probe records the exact version.

## 4 Comparison

### 4.1 Named corpus, every stream

| # | Python stdout compact | Python jsonl | Python stderr | Python `req` | Rust 1.0.154 (all three streams) | Equal? |
|---|---|---|---|---|---|---|
| F1 | `{"v":1e+20}` | `{"v":1e+20}` | `n/a` | `{"v":1e+20}` | `{"v":1e+20}` | yes |
| F2 | `{"v":1.0}` | `{"v":1.0}` | `n/a` | `{"v":1.0}` | `{"v":1.0}` | yes |
| F3 | `{"v":-0.0}` | `{"v":-0.0}` | `n/a` | `{"v":-0.0}` | `{"v":-0.0}` | yes |
| F4 | `{"v":0.12345678901234568}` | `{"v":0.12345678901234568}` | `n/a` | `{"v":0.12345678901234568}` | `{"v":0.12345678901234568}` | yes |
| S1 | `{"v":1e-07}` | `{"v":1e-07}` | `n/a` | `{"v":1e-07}` | `{"v":1e-7}` | no |
| S2 | `{"v":"café"}` | `{"v":"café"}` | `{"error":{"type":"router","message":"caf\u00e9","code":-3,"xpath":"Device/X"}}` | `{"v":"caf\u00e9"}` | `{"v":"café"}`; stderr `{"error":{...,"message":"café",...}}` | stdout and jsonl yes; stderr and `req` no |

### 4.2 Float differences by condition

| Row | Value | Python | Rust 1.0.154 | Condition | Difference |
|---|---|---|---|---|---|
| F1 | `1e20` | `1e+20` | `1e+20` | (a) | none |
| F2 | `1.0` | `1.0` | `1.0` | (a) | none |
| F3 | `-0.0` | `-0.0` | `-0.0` | (a) | none |
| F4 | long mantissa | `0.12345678901234568` | `0.12345678901234568` | (a) | none |
| S1 | `1e-7` | `1e-07` | `1e-7` | (a) | Python pads the exponent to two digits |
| S3 | `1e-5` | `1e-05` | `0.00001` | (a) | fixed-form threshold differs |
| S4 | `1e-6` | `1e-06` | `1e-6` | (a) | exponent padding |
| S5 | `1e-8` | `1e-08` | `1e-8` | (a) | exponent padding |
| G1 | `1e16` | `1e+16` | `1e+16` | (a) | none |
| G2 | `1e-4` | `0.0001` | `0.0001` | (a) | none |
| G3 | `5e-324` | `5e-324` | `5e-324` | (a) | none |
| G4 | `f64::MAX` | `1.7976931348623157e+308` | `1.7976931348623157e+308` | (a) | none |
| S2 | `"café"` | `caf\u00e9` (stderr, `req`) | `café` | (c) | `serde_json` does not ASCII-escape |
| O1 | `{"z":1,"a":2}` | `{"z":1,"a":2}` | `{"z":1,"a":2}` with `preserve_order` | (b) | none; the default map sorts to `{"a":2,"z":1}` |

The named corpus F1–F4 all match on `serde_json` 1.0.154. S1 and S3–S5 fail. A surface that can
emit any float has no general `byte` contract.

## 5 Classification

| Surface | Condition (a) float | Condition (b) order | Condition (c) escape | Tier | Row that decides |
|---|---|---|---|---|---|
| stdout compact | **fails** on S1, S3, S4, S5 | holds on O1 with `preserve_order` | holds on S2 (raw UTF-8) | `semantic` | S1 |
| jsonl | **fails** on S1, S3, S4, S5 | holds on O1 | holds on S2 | `semantic` | S1 |
| stderr | vacuous: no float field (`cli.py:213-225`) | holds on O1 | **fails** on S2 (`caf\u00e9` vs `café`) | `semantic` | S2 |
| legacy `req` | **fails** on S1, S3, S4, S5 | holds on O1 | **fails** on S2 | `semantic` | S1, S2 |

No `byte` classification survives. Each surface fails at least one condition with a matching corpus
row. The classification follows `PARITY.md` §2.2: one unproven condition is enough to make the row
`semantic`.

Notes on the conditions:

- Condition (b) holds only when the target enables `serde_json/preserve_order` and inserts keys in
  the oracle order. The O1 row proves the feature. The `sorted` control prints `{"a":2,"z":1}`.
- Condition (a) for stderr is vacuous, because the oracle error envelope carries no float. That does
  not rescue the surface: condition (c) fails.
- The legacy `req` body can carry a float as a JSON number (`rpc --json`, `add`) or as a string
  from `str(value)` (`set`, `client.py:723`). Both spell with Python `repr`, so S1 and S3 apply.
- The walking-skeleton `req` payload has no float and only ASCII text. Conditions (a) and (c) do not
  arise for that payload, so this probe does not downgrade its row. The row must prove its own bytes
  with its fixture when the fixture lands.
- `serde_json` 1.0.128 with ryu is worse. It also spells F1 as `1e20`, `1e16` as `1e16`, and
  `1.7976931348623157e+308` as `1.7976931348623157e308`. The exact pin changes the outcome.

## 6 Decision and blocking

- **Decision unblocked (`RFR-31`):** the `-o json` and `-o jsonl` rows of `PARITY.md` §4.4 take the
  `semantic` tier. A `byte` claim needs every float the surface can emit to match Python
  `float.__repr__`. The corpus proves that it does not: S1, S3, S4 and S5 differ.
- **stderr:** `semantic`. `output.py:141-142` uses the default `ensure_ascii=True`. `serde_json`
  writes raw UTF-8. RT16 must add an ASCII escaper to reach `byte`. Until a test proves it, the row
  stays `semantic`.
- **legacy `req`:** `semantic` for a payload that carries a float or non-ASCII text. This probe does
  not downgrade a float-free ASCII payload, including the walking-skeleton login and getValue. That
  payload's row must prove its own bytes with its committed fixture.
- **Pin:** use `serde_json = { version = "=1.0.154", features = ["preserve_order"] }`. It is the
  tested pin. Do not float the version: 1.0.128 with ryu differs on F1 too.
- **What would unblock `byte`:** for stdout, jsonl and float-bearing `req` payloads, a formatter
  that reproduces Python `repr` for S1 and S3. For stderr and `req`, an `ensure_ascii=True` escaper.
  The acceptance vectors are S1, S3, S4, S5 and S2. Do not claim `byte` before a green test proves
  them.
- **Blocking:** none.

## 7 Cleanup

The probe deletes the throwaway tree:

```console
$ rm -rf /tmp/re0-rt04-floats
$ test -e /tmp/re0-rt04-floats && echo PRESENT || echo ABSENT
ABSENT
```

The tree is gone. `/tmp` holds no `rt04` path.

The probe created exactly one repository file, `docs/spikes/04-floats.md`. It edited no other
repository path and left `docs/spikes/00-index.md` unchanged. The probe ran no `git` command, per
the agent hard rule, so it records the file-level result instead of `git status --porcelain`.
