# TEST / QA GUIDE

## OVERVIEW
`tests/` holds the Rust integration tests and their shared fixtures. Each `tests/*.rs` file is its own test binary that links the `corrosion` library through its public API. This is the repository's executable QA surface, not just unit-test overflow.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Integration regressions | `tests/*.rs` | metrics, real-time safety, presets, polyphony, the Internals wiki check |
| Fixtures | `tests/fixtures/` | the golden mode-bank hashes and the legacy preset corpus; use repo-root-relative paths |
| Checking the plugin in a host | `docs/REAPER_TESTING.md` | manual REAPER recipe for a Linux machine; there is no automated DAW test yet |

## CONVENTIONS
- Prefer deterministic metric assertions over subjective audio claims.
- Use repo-root-relative fixture paths (`tests/fixtures/...`).
- Validate rendered WAVs with `scripts/check_wav.py`; use `check_clicks.py` for click-sensitive bounces.
- Don't regenerate `tests/fixtures/presets/legacy/`: it doubles as a check that old presets keep loading.

## ANTI-PATTERNS
- Don't add tests the change's tasks did not ask for.
- Don't report a host check as passed unless it actually loaded the plugin and produced sound or a screenshot.
- Don't hide flaky timing or audio checks behind broad tolerances without evidence.
