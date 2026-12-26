#!/usr/bin/env bash
# Build Nookmoor.app and a macOS DMG.
#
# Defaults to an ad-hoc signed local build. Set MACOS_SIGNING_IDENTITY to a
# Developer ID Application identity (from the login keychain or an imported
# temporary keychain) for a hardened-runtime signed build, and provide
# APPLE_ID + APPLE_PASSWORD to notarize, staple and Gatekeeper-verify the DMG.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
export PATH="$HOME/.cargo/bin:$PATH"

OUT_DIR="${MACOS_OUT_DIR:-$ROOT/.nsh/out}"
ARCH="${MACOS_ARCH:-$(uname -m)}"
VERSION="$(python3 -c 'import json; print(json.load(open("nsh.json"))["version"])')"
IDENTITY="${MACOS_SIGNING_IDENTITY:-}"
TEAM_ID="${MACOS_TEAM_ID:-HZ49BJQD92}"

case "$ARCH" in
  arm64) DMG_ARCH="aarch64" ;;
  x86_64|universal) DMG_ARCH="$ARCH" ;;
  *)
    echo "Unsupported MACOS_ARCH=$ARCH (expected arm64, x86_64 or universal)." >&2
    exit 1
    ;;
esac

APP="$OUT_DIR/Nookmoor.app"
HELPER="$APP/Contents/MacOS/nookmoor-mcp"
DMG="$OUT_DIR/Nookmoor_${VERSION}_${DMG_ARCH}.dmg"

is_true() {
  case "${1:-}" in
    1|true|TRUE|yes|YES) return 0 ;;
    *) return 1 ;;
  esac
}

notarize=false
if is_true "${MACOS_REQUIRE_NOTARIZATION:-0}"; then
  require_notarization=true
else
  require_notarization=false
fi

if [[ -n "${APPLE_ID:-}" || -n "${APPLE_PASSWORD:-}" ]]; then
  if [[ -z "${APPLE_ID:-}" || -z "${APPLE_PASSWORD:-}" ]]; then
    echo "APPLE_ID and APPLE_PASSWORD must be provided together for notarization." >&2
    exit 1
  fi
  notarize=true
fi

if [[ "$require_notarization" == true && "$notarize" != true ]]; then
  echo "Notarization is required but APPLE_ID and APPLE_PASSWORD are missing." >&2
  exit 1
fi
if is_true "${MACOS_REQUIRE_SIGNING:-0}" && [[ -z "$IDENTITY" ]]; then
  echo "Developer ID signing is required but MACOS_SIGNING_IDENTITY is missing." >&2
  exit 1
fi
if [[ "$notarize" == true && -z "$IDENTITY" ]]; then
  echo "Notarization requires MACOS_SIGNING_IDENTITY (Developer ID Application)." >&2
  exit 1
fi

mkdir -p "$OUT_DIR"
rm -rf "$APP"
rm -f "$DMG"

package_args=(package --target macos --arch "$ARCH" --out "$OUT_DIR")
if [[ -n "$IDENTITY" ]]; then
  package_args+=(--sign "$IDENTITY")
fi
cargo build --locked --release --bin nookmoor-mcp
./scripts/nsh.sh "${package_args[@]}"

if [[ ! -d "$APP" ]]; then
  echo "NSH package did not produce $APP." >&2
  exit 1
fi

cp "$ROOT/target/release/nookmoor-mcp" "$HELPER"
chmod +x "$HELPER"

requirement=""
if [[ -n "$IDENTITY" ]]; then
  requirement="anchor apple generic and certificate leaf[subject.OU] = \"$TEAM_ID\" and certificate leaf[field.1.2.840.113635.100.6.1.13] exists"
  # Sign inside out. Re-sign the app after adding the helper so the bundle seal
  # covers every Mach-O and NSH's entitlements (if any) are preserved.
  codesign --force --options runtime --timestamp --sign "$IDENTITY" "$HELPER"
  codesign --force --options runtime --timestamp --preserve-metadata=entitlements --sign "$IDENTITY" "$APP"
else
  codesign --force --sign - "$HELPER"
  codesign --force --sign - "$APP"
fi

codesign --verify --deep --strict --verbose=2 "$APP"
if [[ -n "$IDENTITY" ]]; then
  codesign --verify --strict --test-requirement "=$requirement" "$APP"
  codesign --verify --strict --test-requirement "=$requirement" "$HELPER"
  for target in "$APP" "$HELPER"; do
    info="$(codesign -dv --verbose=4 "$target" 2>&1)"
    if ! grep -F 'Authority=Developer ID Application:' <<< "$info" >/dev/null; then
      echo "Signature on $target is not a Developer ID Application signature." >&2
      exit 1
    fi
    if ! grep -Fx "TeamIdentifier=$TEAM_ID" <<< "$info" >/dev/null; then
      echo "Signature team identifier on $target does not match $TEAM_ID." >&2
      exit 1
    fi
    if grep -Fx 'Signature=adhoc' <<< "$info" >/dev/null; then
      echo "Release target $target must not use an ad-hoc signature." >&2
      exit 1
    fi
  done
fi

case "$ARCH" in
  arm64) expected_arch="arm64" ;;
  x86_64) expected_arch="x86_64" ;;
  universal) expected_arch="arm64 x86_64" ;;
esac
EXECUTABLE="$APP/Contents/MacOS/$(plutil -extract CFBundleExecutable raw "$APP/Contents/Info.plist")"
actual_arch="$(lipo -archs "$EXECUTABLE" | tr ' ' '\n' | sort | tr '\n' ' ' | sed 's/ $//')"
if [[ "$actual_arch" != "$expected_arch" ]]; then
  echo "Expected $APP to contain $expected_arch, got $actual_arch." >&2
  exit 1
fi
if [[ "$ARCH" != "universal" ]]; then
  helper_arch="$(lipo -archs "$HELPER" | tr ' ' '\n' | sort | tr '\n' ' ' | sed 's/ $//')"
  if [[ "$helper_arch" != "$expected_arch" ]]; then
    echo "Expected $HELPER to contain $expected_arch, got $helper_arch." >&2
    exit 1
  fi
fi

python3 scripts/mcp_smoke.py "$HELPER"

STAGE="$(mktemp -d "${TMPDIR:-/tmp}/nookmoor-dmg-stage.XXXXXX")"
RW_DIR="$(mktemp -d "${TMPDIR:-/tmp}/nookmoor-dmg-rw.XXXXXX")"
MOUNT_POINT="$(mktemp -d "${TMPDIR:-/tmp}/nookmoor-dmg-mount.XXXXXX")"
RW_IMAGE="$RW_DIR/Nookmoor.rw.dmg"
cleanup() {
  hdiutil detach "$MOUNT_POINT" >/dev/null 2>&1 || true
  rm -rf "$STAGE" "$RW_DIR" "$MOUNT_POINT"
}
trap cleanup EXIT

ditto "$APP" "$STAGE/Nookmoor.app"
ln -s /Applications "$STAGE/Applications"
if [[ -f assets/macos/icon.icns ]]; then
  cp assets/macos/icon.icns "$STAGE/.VolumeIcon.icns"
fi

hdiutil create -volname "Nookmoor $VERSION" -srcfolder "$STAGE" -ov -format UDRW "$RW_IMAGE" >/dev/null
hdiutil attach "$RW_IMAGE" -nobrowse -readwrite -mountpoint "$MOUNT_POINT" >/dev/null
if [[ -f assets/macos/icon.icns ]]; then
  cp assets/macos/icon.icns "$MOUNT_POINT/.VolumeIcon.icns"
  SetFile -a C "$MOUNT_POINT" 2>/dev/null || true
fi
sync
hdiutil detach "$MOUNT_POINT" >/dev/null
rmdir "$MOUNT_POINT"
hdiutil convert "$RW_IMAGE" -ov -format UDZO -o "$DMG" >/dev/null
hdiutil verify "$DMG" >/dev/null

if [[ -n "$IDENTITY" ]]; then
  codesign --force --timestamp --sign "$IDENTITY" "$DMG"
else
  codesign --force --sign - "$DMG"
fi
codesign --verify --strict --verbose=2 "$DMG"
if [[ -n "$IDENTITY" ]]; then
  codesign --verify --strict --test-requirement "=$requirement" "$DMG"
fi

if [[ "$notarize" == true ]]; then
  echo "Submitting $DMG for Apple notarization..."
  auth=(--apple-id "$APPLE_ID" --team-id "$TEAM_ID" --password "$APPLE_PASSWORD")
  submit_json="$(xcrun notarytool submit "$DMG" "${auth[@]}" --output-format json)"
  submission_id="$(jq -er '.id' <<< "$submit_json")"
  echo "Apple notarization submission: $submission_id"
  result=""
  if ! result="$(xcrun notarytool wait "$submission_id" "${auth[@]}" --timeout 110m --output-format json)" ||
    ! jq -e '.status == "Accepted"' <<< "$result" >/dev/null; then
    printf '%s\n' "${result:-$submit_json}" >&2
    xcrun notarytool log "$submission_id" "${auth[@]}" >&2 || true
    echo "Apple notarization did not return Accepted." >&2
    exit 1
  fi
  printf '%s\n' "$result" | jq -r '"Apple notarization status: \(.status)"' || true
  xcrun stapler staple "$DMG"
  xcrun stapler validate "$DMG"
  spctl --assess --type open --context context:primary-signature --verbose=4 "$DMG"
elif [[ -n "$IDENTITY" ]]; then
  echo "APPLE_ID/APPLE_PASSWORD not set; skipping notarization."
else
  echo "MACOS_SIGNING_IDENTITY not set; built an ad-hoc signed DMG."
fi

echo "App: $APP"
echo "DMG: $DMG"
