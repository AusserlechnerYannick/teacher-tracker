#!/usr/bin/env bash
set -euo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
project_root="$(cd -- "$script_dir/../.." && pwd)"

cargo build --release --locked --manifest-path "$project_root/Cargo.toml"

install -Dm755 "$project_root/target/release/teacher-tracker" "$HOME/.local/bin/teacher-tracker"
install -Dm644 "$project_root/assets/teacher-tracker.svg" "$HOME/.local/share/icons/hicolor/scalable/apps/teacher-tracker.svg"

launcher="$HOME/.local/share/applications/teacher-tracker.desktop"
mkdir -p "$(dirname -- "$launcher")"
sed "s|^Exec=.*|Exec=$HOME/.local/bin/teacher-tracker|" "$script_dir/teacher-tracker.desktop" > "$launcher"
chmod 644 "$launcher"
printf 'TeacherTracker ist im Anwendungsmenü installiert: %s\n' "$launcher"

# Benachrichtigungen: prüft WebUntis alle 30 Minuten im Hintergrund.
units="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
install -Dm644 -t "$units" "$script_dir/teacher-tracker-pruefen.service" "$script_dir/teacher-tracker-pruefen.timer"
systemctl --user daemon-reload
systemctl --user enable --now teacher-tracker-pruefen.timer
printf 'Benachrichtigungen sind aktiv. Ausschalten: systemctl --user disable --now teacher-tracker-pruefen.timer\n'
