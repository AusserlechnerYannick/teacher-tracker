#!/usr/bin/env bash
# Baut die Windows-Version unter Linux: dist/TeacherTracker.exe
# Braucht Rust mit dem Ziel x86_64-pc-windows-gnullvm und llvm-mingw, beides unter ~/Android.
set -euo pipefail

project_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
tools="${TEACHERTRACKER_TOOLS:-$HOME/Android}"
export RUSTUP_HOME="$tools/rustup"
export PATH="$tools/rustup/cargo/bin:$tools/llvm-mingw/bin:$PATH"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER=x86_64-w64-mingw32-clang
export CC_x86_64_pc_windows_gnullvm=x86_64-w64-mingw32-clang
export AR_x86_64_pc_windows_gnullvm=x86_64-w64-mingw32-ar
# Alles in eine Datei packen, damit keine DLL mitgeliefert werden muss.
# Sonst stünden der eigene Benutzername und der Projektordner in den Fehlermeldungen des Programms.
# Getrennt durch \x1f statt Leerzeichen, damit auch Ordner mit Leerzeichen gehen.
export CARGO_ENCODED_RUSTFLAGS="-C"$'\x1f'"target-feature=+crt-static"$'\x1f'"--remap-path-prefix=$HOME=~"$'\x1f'"--remap-path-prefix=$project_root=."

cd "$project_root"
cargo build --release --locked --bin teacher-tracker --target x86_64-pc-windows-gnullvm
install -Dm755 target/x86_64-pc-windows-gnullvm/release/teacher-tracker.exe dist/TeacherTracker.exe
printf 'EXE erstellt: %s\n' "$project_root/dist/TeacherTracker.exe"
