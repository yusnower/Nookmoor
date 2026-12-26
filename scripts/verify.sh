#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
export PATH="$HOME/.cargo/bin:$PATH"

cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
./scripts/nsh.sh check
./scripts/nsh.sh build
./scripts/nsh.sh test
./scripts/mcp-smoke.sh

if [[ "${NOOKMOOR_VISUAL:-0}" == "1" ]]; then
  ./scripts/nsh.sh test tests/App.test.tsx tests/App.bots.test.tsx tests/App.settings.test.tsx tests/App.e2e.test.tsx tests/App.overlays.test.tsx tests/App.visual.test.tsx --target macos --headless
fi
