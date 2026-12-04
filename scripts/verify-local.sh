#!/usr/bin/env bash
set -euo pipefail

# Local verification before pushing, on Linux.
#
# Runs every step of CI's Linux `checks` job (.github/workflows/ci.yml), in
# the same order, plus the third-party notices check (CI's `web` job runs it)
# and a Linux bundle with its layout check:
#   formatting, notices, clippy, workspace tests, GUI library tests, the
#   separate real-time safety test, docs with warnings denied, the benchmark
#   compile, the offline renderer smoke and its WAV check, the Linux bundle.
#
# NOT run here (CI runs them):
#   - the validators: clap-validator and pluginval (`bundle` job; needs
#     downloads; ./scripts/validate-plugins.sh linux runs them when installed);
#   - the `web` job: the web app's workspace, wasm build and browser tests;
#   - the `guide` job: the user Wiki's build and `npm run check -- --complete`;
#   - the Windows (MSVC) and macOS lanes, and the musl target CI's Linux
#     workspace tests use (this script uses $CARGO_BUILD_TARGET, by default
#     x86_64-unknown-linux-gnu).
# So "passed" below means the Linux checks job and a Linux bundle passed.

PROJECT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
RENDER_DIR="/tmp/corrosion-local-verify-render"
NATIVE="x86_64-unknown-linux-gnu"
# .cargo/config.toml defaults to the maintainer's Windows target.
export CARGO_BUILD_TARGET="${CARGO_BUILD_TARGET:-${NATIVE}}"

cd "${PROJECT_DIR}"

echo "==> rustfmt"
cargo fmt --check

echo "==> third-party notices are current"
python3 scripts/third_party_notices.py --check

echo "==> clippy (workspace, no default features)"
cargo clippy --workspace --all-targets --no-default-features -- -D warnings

echo "==> tests (workspace, no default features)"
cargo test --workspace --no-default-features

echo "==> tests (library with the GUI, default features)"
cargo test --lib --target "${NATIVE}"

# Debug only: the checking allocator doesn't exist in release.
echo "==> real-time safety (no_alloc)"
cargo test --no-default-features --test no_alloc --target "${NATIVE}"

echo "==> docs (warnings denied)"
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --no-default-features --target "${NATIVE}"

echo "==> benchmarks compile"
cargo bench --no-default-features --bench performance --no-run --target "${NATIVE}"

echo "==> offline renderer smoke"
rm -rf "${RENDER_DIR}"
cargo run --target "${NATIVE}" --bin render -- --suite family --out-dir "${RENDER_DIR}"

echo "==> rendered wav validation"
python3 scripts/check_wav.py "${RENDER_DIR}/pipe_comparison.wav"

echo "==> linux bundle"
scripts/bundle.sh linux release
scripts/check_bundle.sh linux

echo "Local verification passed: the Linux checks job and a Linux bundle."
echo "Not run: validators, web job, guide job, Windows and macOS lanes (see the header)."
