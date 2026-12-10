<!-- Positive fixture for scripts/parity-tests-verify.sh --selftest. -->

### 9.1 Fixture

| area | module | contract | rust_tests | tier | status | rationale |
|---|---|---|---|---|---|---|
| api | selftest | an exact test, a unique suffix and a Kani fn all resolve | `-P unit: config::tests::present_test`; `-P unit: tests::present_test`; `kani_present` | semantic | match | positive fixture |
| **Total** | **1 row** | — | — | — | **1 match / 0 unverified** | — |
