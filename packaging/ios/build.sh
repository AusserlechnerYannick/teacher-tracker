#!/usr/bin/env bash
# Baut die iPhone-App: dist/TeacherTracker.ipa (nicht signiert). Geht nur auf einem Mac mit Xcode.
# Mit dem Argument aarch64-apple-ios-sim entsteht nur die .app für den Simulator.
set -euo pipefail

project_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
target="${1:-aarch64-apple-ios}"
export IPHONEOS_DEPLOYMENT_TARGET=15.0
# Sonst stünden der eigene Benutzername und der Projektordner in den Fehlermeldungen des Programms.
# Getrennt durch \x1f statt Leerzeichen, damit auch Ordner mit Leerzeichen gehen.
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=~"$'\x1f'"--remap-path-prefix=$project_root=."

cd "$project_root"
rustup target add "$target"
cargo build --release --locked --bin teacher-tracker --target "$target"

version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
stage="target/$target/ipa"
app="$stage/Payload/TeacherTracker.app"
rm -rf "$stage"
mkdir -p "$app" dist
cp "target/$target/release/teacher-tracker" packaging/ios/AppIcon60x60@*.png "$app"
sed "s/VERSION/$version/" packaging/ios/Info.plist > "$app/Info.plist"

if [[ "$target" == *-sim ]]; then
  printf 'Simulator-App erstellt: %s\n' "$app"
  exit
fi
rm -f dist/TeacherTracker.ipa
(cd "$stage" && zip -qr "$project_root/dist/TeacherTracker.ipa" Payload)
printf 'IPA erstellt: %s\n' "$project_root/dist/TeacherTracker.ipa"
