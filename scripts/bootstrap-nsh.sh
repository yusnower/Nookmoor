#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export PATH="$HOME/.cargo/bin:$PATH"

cargo install --root "$ROOT/.tools/cargo" --locked nsh-cli --version 0.11.0
mkdir -p "$ROOT/.tools/nsh/bin"
ln -sf ../../cargo/bin/nsh "$ROOT/.tools/nsh/bin/nsh"
"$ROOT/.tools/nsh/bin/nsh" --version
