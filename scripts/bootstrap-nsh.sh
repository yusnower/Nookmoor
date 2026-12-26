#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="0.11.0"
DEST="$ROOT/.tools/nsh"

os="$(uname -s)"
machine="$(uname -m)"
# A shell under Rosetta reports x86_64 on Apple silicon: install the native build.
if [[ "$os" == "Darwin" && "$(sysctl -n sysctl.proc_translated 2>/dev/null || true)" == "1" ]]; then
  machine="arm64"
fi

case "$os/$machine" in
  Darwin/arm64)
    asset="nsh-macos-arm64.tar.gz"
    sha256="0a226c02f5fed9f2259394f8aabd0ffb5bbdbdf226711ea4be429639ca91761c"
    ;;
  Darwin/x86_64)
    asset="nsh-macos-x86_64.tar.gz"
    sha256="dea350654299c81bfbaf2bfbad4a9bbc870e565da49b327f8e489cd38c0370b2"
    ;;
  Linux/x86_64|Linux/amd64)
    asset="nsh-linux-x86_64.tar.gz"
    sha256="518c8536ce9c4bbcf47b5827af70404027a2bb7d287c05f1537d0dbbdd4dc287"
    ;;
  Linux/aarch64|Linux/arm64)
    asset="nsh-linux-arm64.tar.gz"
    sha256="c2b75bdb91ee7eb65af74b26f2a74f7e446e73c6675ef7db9666caea1b7040de"
    ;;
  *)
    echo "Unsupported platform for NSH ${VERSION}: $os/$machine" >&2
    exit 1
    ;;
esac

work="$(mktemp -d "${TMPDIR:-/tmp}/nookmoor-nsh.XXXXXX")"
trap 'rm -rf "$work"' EXIT

url="https://github.com/longbridge/nsh/releases/download/v${VERSION}/${asset}"
echo "Downloading NSH ${VERSION} (${asset})..."
curl --fail --silent --show-error --location --retry 3 --max-time 300 "$url" --output "$work/$asset"
printf '%s  %s\n' "$sha256" "$asset" > "$work/$asset.sha256"
if command -v shasum > /dev/null 2>&1; then
  (cd "$work" && shasum -a 256 -c "$asset.sha256" > /dev/null)
else
  (cd "$work" && sha256sum -c "$asset.sha256" > /dev/null)
fi

tar -xzf "$work/$asset" -C "$work"
if [[ ! -x "$work/nsh/bin/nsh" ]]; then
  echo "NSH archive $asset did not contain nsh/bin/nsh." >&2
  exit 1
fi

mkdir -p "$ROOT/.tools"
rm -rf "$DEST.old"
if [[ -e "$DEST" || -L "$DEST" ]]; then
  mv "$DEST" "$DEST.old"
fi
mv "$work/nsh" "$DEST"
rm -rf "$DEST.old"
"$DEST/bin/nsh" --version
