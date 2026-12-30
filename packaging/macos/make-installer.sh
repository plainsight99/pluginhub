#!/bin/sh
# Builds "PluginHub Rebuild.app" and a drag-to-Applications disk image in target/installer/.
#
# The bundle is named "PluginHub Rebuild" (matching its data folder) so installing it never
# replaces the original PluginHub.app. It is signed but not notarized, which is enough for the
# Mac that built it. Set SIGN_ID to sign with another identity, or to "-" for an ad-hoc signature.
set -eu
cd "$(dirname "$0")/../.."

APP_NAME="PluginHub Rebuild"
SIGN_ID="${SIGN_ID:-Developer ID Application}"
VERSION=$(cargo pkgid | sed 's/.*[#@]//')
OUT=target/installer
STAGE="$OUT/dmg"
APP="$STAGE/$APP_NAME.app"
DMG="$OUT/PluginHub-Rebuild-$VERSION.dmg"

cargo build --release

rm -rf "$OUT"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/pluginhub "$APP/Contents/MacOS/"
cp packaging/macos/icon.icns "$APP/Contents/Resources/"
sed "s/__VERSION__/$VERSION/" packaging/macos/Info.plist >"$APP/Contents/Info.plist"
codesign --force --sign "$SIGN_ID" "$APP"

ln -s /Applications "$STAGE/Applications"
diskutil image create from --format UDZO --volumeName "$APP_NAME" "$STAGE" "$DMG" >/dev/null

printf '\nBuilt %s\n' "$DMG"
