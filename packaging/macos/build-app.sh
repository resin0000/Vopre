#!/usr/bin/env bash
# Build Vopre.app (and a .dmg) on a Mac. Run from anywhere: ./packaging/macos/build-app.sh
#
# Needs: Xcode Command Line Tools (xcode-select --install) and Rust (https://rustup.rs).
# Full Xcode is not needed: the UI library compiles its Metal shaders at run time.
#
# Output (in dist/):
#   Vopre.app            the app, ad-hoc signed (runs on this Mac; other Macs see a Gatekeeper prompt)
#   Vopre-<ver>-<arch>.dmg   drag-to-Applications disk image
#   Vopre-<ver>-<arch>.zip   the same app zipped
#   vopre-cli            the command-line tool, for testing without the UI
#
# Options:
#   --no-dmg     skip the .dmg and .zip
#   --universal  build for both Apple Silicon and Intel (slower; Intel Macs run on the CPU only)
set -euo pipefail

MIN_MACOS="12.3"
MAKE_DMG=1
UNIVERSAL=0
for arg in "$@"; do
    case "$arg" in
        --no-dmg) MAKE_DMG=0 ;;
        --universal) UNIVERSAL=1 ;;
        *) echo "unknown option: $arg" >&2; exit 2 ;;
    esac
done

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

step() { printf '\n\033[1m» %s\033[0m\n' "$*"; }
fail() { printf '\n\033[31m✗ %s\033[0m\n' "$*" >&2; exit 1; }

# ---------------------------------------------------------------- checks
step "Checking tools"
[[ "$(uname -s)" == "Darwin" ]] || fail "This script runs on macOS only."
xcode-select -p >/dev/null 2>&1 || fail "Xcode Command Line Tools are missing. Run: xcode-select --install"
command -v cargo >/dev/null 2>&1 || fail "Rust is missing. Install it from https://rustup.rs, then open a new Terminal."
for tool in sips iconutil codesign hdiutil ditto lipo; do
    command -v "$tool" >/dev/null 2>&1 || fail "'$tool' not found (it ships with macOS / the Command Line Tools)."
done
echo "macOS $(sw_vers -productVersion) · $(uname -m) · $(cargo --version)"

VERSION="$(sed -n '/^\[workspace.package\]/,/^\[/{s/^version *= *"\(.*\)"/\1/p;}' Cargo.toml | head -n1)"
[[ -n "$VERSION" ]] || fail "Could not read the version from Cargo.toml."

export MACOSX_DEPLOYMENT_TARGET="$MIN_MACOS"

# ---------------------------------------------------------------- build
build_target() {
    local target="$1"
    rustup target add "$target" >/dev/null
    step "Building for $target (the first build takes a while)"
    cargo build --release --locked --target "$target" -p vopre-app -p vopre-cli
}

if [[ "$UNIVERSAL" == 1 ]]; then
    build_target aarch64-apple-darwin
    build_target x86_64-apple-darwin
    ARCH="universal"
    BIN_DIR="target/universal-apple-darwin/release"
    mkdir -p "$BIN_DIR"
    for bin in vopre vopre-cli; do
        lipo -create -output "$BIN_DIR/$bin" \
            "target/aarch64-apple-darwin/release/$bin" \
            "target/x86_64-apple-darwin/release/$bin"
    done
else
    case "$(uname -m)" in
        arm64) TARGET="aarch64-apple-darwin"; ARCH="arm64" ;;
        x86_64) TARGET="x86_64-apple-darwin"; ARCH="x86_64" ;;
        *) fail "Unsupported CPU: $(uname -m)" ;;
    esac
    build_target "$TARGET"
    BIN_DIR="target/$TARGET/release"
fi

# ---------------------------------------------------------------- bundle
DIST="$ROOT/dist"
APP="$DIST/Vopre.app"
step "Assembling $APP"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN_DIR/vopre" "$APP/Contents/MacOS/vopre"
cp "$BIN_DIR/vopre-cli" "$DIST/vopre-cli"
sed -e "s/__VERSION__/$VERSION/g" -e "s/__MIN_MACOS__/$MIN_MACOS/g" \
    packaging/macos/Info.plist > "$APP/Contents/Info.plist"
printf 'APPL????' > "$APP/Contents/PkgInfo"

# App icon: every size macOS asks for, made from the 512 px PNG.
ICONSET="$(mktemp -d)/Vopre.iconset"
mkdir -p "$ICONSET"
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" assets/icon.png --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
    double=$((size * 2))
    if [[ "$double" -le 512 ]]; then
        sips -z "$double" "$double" assets/icon.png --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
    fi
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/Vopre.icns"
rm -rf "$(dirname "$ICONSET")"

# Ad-hoc signature: required for Apple Silicon to run a bundle that was modified after linking.
# (Not a Developer ID signature: other Macs will still ask before the first launch.)
step "Signing (ad-hoc)"
codesign --force --deep --sign - "$APP"
codesign --force --sign - "$DIST/vopre-cli"
codesign --verify --deep --strict "$APP" && echo "signature OK"

# ---------------------------------------------------------------- dmg / zip
if [[ "$MAKE_DMG" == 1 ]]; then
    NAME="Vopre-$VERSION-$ARCH"
    step "Packing $NAME.dmg and $NAME.zip"
    rm -f "$DIST/$NAME.dmg" "$DIST/$NAME.zip"
    ditto -c -k --keepParent "$APP" "$DIST/$NAME.zip"
    STAGE="$(mktemp -d)"
    cp -R "$APP" "$STAGE/"
    ln -s /Applications "$STAGE/Applications"
    hdiutil create -volname "Vopre" -srcfolder "$STAGE" -ov -format UDZO "$DIST/$NAME.dmg" >/dev/null
    rm -rf "$STAGE"
fi

step "Done"
ls -lh "$DIST"
cat <<EOF

Try it:
  open "$APP"
To see its log lines while it runs:
  "$APP/Contents/MacOS/vopre"
Quick engine check without the UI:
  "$DIST/vopre-cli" setup && "$DIST/vopre-cli" info
EOF
