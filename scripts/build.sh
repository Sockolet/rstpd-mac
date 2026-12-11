#!/bin/sh
set -eu

cd "$(dirname "$0")/.."
./scripts/bootstrap.sh

cargo test --locked --tests
cargo build --locked --release
printf '%s\n' 'Built target/release/rstpd (native macOS AppKit binary; run ./scripts/package-macos.sh for a Universal .app bundle).'
