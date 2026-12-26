#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export PATH="$HOME/.cargo/bin:$PATH"

if [[ ! -x "$ROOT/.tools/nsh/bin/nsh" ]]; then
  echo "NSH is not installed for this project. Run ./scripts/bootstrap-nsh.sh first." >&2
  exit 1
fi

case "${1:-}" in
  test|run)
    (cd "$ROOT" && cargo build --locked --bin nookmoor-mcp)
    ;;
  package)
    (cd "$ROOT" && cargo build --locked --release --bin nookmoor-mcp)
    ;;
esac

if [[ "${1:-}" == "test" && -z "${NOOKMOOR_DATA_DIR:-}" ]]; then
  TEST_DATA="$(mktemp -d "${TMPDIR:-/tmp}/nookmoor-nsh-test.XXXXXX")"
  trap 'rm -rf "$TEST_DATA"' EXIT
  export NOOKMOOR_DATA_DIR="$TEST_DATA/data"
  mkdir -p "$NOOKMOOR_DATA_DIR"
  export NOOKMOOR_LOCALE="${NOOKMOOR_LOCALE:-en}"
  export NOOKMOOR_TEST_ISOLATE=1
  "$ROOT/.tools/nsh/bin/nsh" "$@"
  exit $?
fi

exec "$ROOT/.tools/nsh/bin/nsh" "$@"
