#!/usr/bin/env bash
# Baut die Linux-Version zum Weitergeben: dist/TeacherTracker-Linux.tar.gz
set -euo pipefail

project_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
# Sonst stünden der eigene Benutzername und der Projektordner in den Fehlermeldungen des Programms.
# Getrennt durch \x1f statt Leerzeichen, damit auch Ordner mit Leerzeichen gehen.
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=~"$'\x1f'"--remap-path-prefix=$project_root=."

cd "$project_root"
cargo build --release --locked --bin teacher-tracker --target x86_64-unknown-linux-gnu
mkdir -p dist
tar --owner=0 --group=0 --numeric-owner -czf dist/TeacherTracker-Linux.tar.gz \
  -C target/x86_64-unknown-linux-gnu/release teacher-tracker
printf 'Linux-Version erstellt: %s\n' "$project_root/dist/TeacherTracker-Linux.tar.gz"
