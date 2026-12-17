#!/usr/bin/env bash
# Run after cargo build --release --locked on the oldest supported Linux host.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ "$(uname -s)" == Linux ]]
binary="${CARGO_TARGET_DIR:-target}/release/DiskSpire"
[[ -x "$binary" ]]
"$binary" --language-info
python3 scripts/package.py linux
