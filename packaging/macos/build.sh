#!/usr/bin/env bash
# Build Vopre.app and its disk image: ./packaging/macos/build.sh
#
# Needs a Mac with Apple Silicon, the Xcode Command Line Tools (xcode-select --install), cargo with a
# nightly toolchain, uv, and cargo-bundle (cargo install cargo-bundle --version 0.12.0 --locked).
# Uses CARGO_HOME when set, otherwise ~/.cargo.
#
# Output (in dist/):
#   Vopre.app                the app, ad-hoc signed (other Macs ask before the first start)
#   Vopre-<ver>-arm64.dmg    the disk image for the release, to drag the app to Applications
#
# What is in the app: [package.metadata.bundle] in crates/vopre-app/Cargo.toml.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

step() { printf '\n\033[1m» %s\033[0m\n' "$*"; }
fail() { printf '\n\033[31m✗ %s\033[0m\n' "$*" >&2; exit 1; }

step "Checking tools"
[[ "$(uname -s)" == "Darwin" ]] || fail "This script runs on macOS only."
[[ "$(uname -m)" == "arm64" ]] || fail "Vopre needs a Mac with Apple Silicon."
xcode-select -p >/dev/null 2>&1 || fail "Xcode Command Line Tools are missing. Run: xcode-select --install"
command -v cargo >/dev/null 2>&1 || fail "cargo is missing."
command -v uv >/dev/null 2>&1 || fail "uv is missing."
CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}"
[[ -d "$CARGO_HOME" ]] || fail "Cargo home folder not found: $CARGO_HOME (set CARGO_HOME)."
# Another version may put the app elsewhere or write another Info.plist.
[[ "$(cargo bundle --version 2>/dev/null || true)" == *0.12.0* ]] \
    || fail "cargo-bundle 0.12.0 is missing. Run: cargo install cargo-bundle --version 0.12.0 --locked"

# Else every user would get a new Python environment, or none at all.
uv lock --check --project "$ROOT/sidecar" \
    || fail "sidecar/uv.lock is out of step with pyproject.toml."

TARGET="aarch64-apple-darwin"
VERSION="$(sed -n '/^\[workspace.package\]/,/^\[/{s/^version *= *"\(.*\)"/\1/p;}' Cargo.toml | head -n1)"
MIN_MACOS="$(sed -n 's/^minimum_system_version *= *"\(.*\)"/\1/p' crates/vopre-app/Cargo.toml)"
[[ -n "$VERSION" && -n "$MIN_MACOS" ]] || fail "Could not read the versions from the Cargo.toml files."
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"

step "Building Vopre $VERSION for macOS $MIN_MACOS or later (takes several minutes)"
# RUSTFLAGS and CFLAGS keep the source paths of this computer out of the program: the first in Rust
# code (only nightly can), the second in C code, where it cuts this folder off `__FILE__`.
# RUSTUP_AUTO_INSTALL: without nightly, fail instead of installing it.
RUSTUP_AUTO_INSTALL=0 \
MACOSX_DEPLOYMENT_TARGET="$MIN_MACOS" \
RUSTFLAGS="-Zlocation-detail=none" \
CFLAGS_aarch64_apple_darwin="-ffile-prefix-map=${CARGO_HOME%/}/=" \
    cargo +nightly build --profile dist --locked --target "$TARGET" -p vopre-app
BIN="$CARGO_TARGET_DIR/$TARGET/dist/vopre"

step "Making Vopre.app"
# With --binary-path, or it builds the program again, without --locked.
(cd crates/vopre-app && cargo bundle --format osx --profile dist --target "$TARGET" --binary-path "$BIN")
DIST="$ROOT/dist"
APP="$DIST/Vopre.app"
mkdir -p "$DIST"
rm -rf "$APP"
ditto "$CARGO_TARGET_DIR/$TARGET/dist/bundle/osx/Vopre.app" "$APP"
[[ -f "$APP/Contents/Resources/Vopre.icns" ]] || fail "The app has no icon."
plutil -extract CFBundleLocalizations xml1 -o /dev/null "$APP/Contents/Info.plist" \
    || fail "packaging/macos/extra.plist is not in the app's Info.plist."

# cargo-bundle only signs with a certificate, and Apple Silicon runs nothing without a signature. So
# the disk image is made here too: the app in cargo-bundle's would have none.
codesign --force --deep --sign - "$APP"
codesign --verify --deep --strict "$APP"

step "Making the disk image"
DMG="$DIST/Vopre-$VERSION-arm64.dmg"
STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
ditto "$APP" "$STAGE/Vopre.app"
ln -s /Applications "$STAGE/Applications"
hdiutil create -volname "Vopre" -srcfolder "$STAGE" -ov -format UDZO "$DMG" >/dev/null

step "Done"
du -sh "$APP" "$DMG"
echo "Try it: open \"$APP\""
echo "With its log lines: \"$APP/Contents/MacOS/vopre\""
