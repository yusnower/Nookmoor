#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
export PATH="$HOME/.cargo/bin:$PATH"

cargo build --locked --bin nookmoor-mcp
python3 scripts/mcp_smoke.py target/debug/nookmoor-mcp
