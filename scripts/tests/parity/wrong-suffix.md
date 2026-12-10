<!-- Negative fixture: a wrong module prefix must not match the last segment. -->

### 9.1 Fixture

| area | module | contract | rust_tests | tier | status | rationale |
|---|---|---|---|---|---|---|
| api | selftest | a wrong module prefix does not resolve | `-P unit: totally_wrong::module::present_test` | semantic | match | negative fixture |
| **Total** | **1 row** | — | — | — | **1 match / 0 unverified** | — |
