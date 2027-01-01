#!/usr/bin/env bash
# Builds the self-contained dist/value-scope.exe.
set -euo pipefail
cd "$(dirname "$0")/.."
# The same place as in windows-cargo.sh.
release=${CARGO_TARGET_DIR:-$PWD/target/windows}/x86_64-pc-windows-msvc/release
scripts/windows-cargo.sh build --release -p vs-gui
mkdir -p dist
cp "$release/value-scope.exe" dist/
