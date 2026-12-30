#!/usr/bin/env bash
# Baut die Android-App: dist/TeacherTracker.apk
# Braucht Android-SDK, NDK und Rust mit den Android-Zielen, alles unter ~/Android, dazu ein JDK.
set -euo pipefail

project_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
tools="${TEACHERTRACKER_TOOLS:-$HOME/Android}"
sdk="${ANDROID_HOME:-$tools/Sdk}"
neuestes() { printf '%s\n' "$@" | sort -V | tail -1; }
ndk="${ANDROID_NDK_HOME:-$(neuestes "$sdk"/ndk/*)}"
bt="$(neuestes "$sdk"/build-tools/*)"
android_jar="$(neuestes "$sdk"/platforms/*)/android.jar"
if [[ -d "$tools/rustup" ]]; then
  export RUSTUP_HOME="$tools/rustup"
  export PATH="$tools/rustup/cargo/bin:$PATH"
fi

# Immer denselben Schlüssel nehmen: Mit einem anderen lässt sich die App am Handy
# nicht aktualisieren, nur neu installieren.
keystore="${TEACHERTRACKER_KEYSTORE:-$HOME/.android/debug.keystore}"
export KEYSTORE_PASSWORD="${TEACHERTRACKER_KEYSTORE_PASSWORD:-android}"

# Sonst stünden der eigene Benutzername und der Projektordner in den Fehlermeldungen des Programms.
# Getrennt durch \x1f statt Leerzeichen, damit auch Ordner mit Leerzeichen gehen.
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=~"$'\x1f'"--remap-path-prefix=$project_root=."

cd "$project_root"
quelle=packaging/android
bau=target/apk
rm -rf "$bau"
mkdir -p "$bau"/{java,klassen,dex,inhalt} dist

llvm="$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin"
for ziel in aarch64-linux-android:arm64-v8a x86_64-linux-android:x86_64; do
  rust="${ziel%%:*}" abi="${ziel##*:}"
  env_name="${rust//-/_}"
  export "CC_$env_name=$llvm/${rust}26-clang" "AR_$env_name=$llvm/llvm-ar"
  export "CARGO_TARGET_${env_name^^}_LINKER=$llvm/${rust}26-clang"
  cargo build --release --locked --lib --target "$rust"
  install -D "target/$rust/release/libteacher_tracker.so" "$bau/inhalt/lib/$abi/libteacher_tracker.so"
  "$llvm/llvm-strip" "$bau/inhalt/lib/$abi/libteacher_tracker.so"
done

version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
IFS=. read -r gross mittel klein <<< "$version"
"$bt/aapt2" compile --dir "$quelle/res" -o "$bau/res.zip"
"$bt/aapt2" link "$bau/res.zip" -I "$android_jar" --manifest "$quelle/AndroidManifest.xml" \
  --version-code "$(((1 << 24) | (gross << 16) | (mittel << 8) | klein))" --version-name "$version" \
  --java "$bau/java" -o "$bau/roh.apk"

javac -nowarn -Xlint:-options --release 11 -encoding UTF-8 -classpath "$android_jar" -d "$bau/klassen" \
  "$quelle"/java/app/teachertracker/*.java "$bau"/java/app/teachertracker/R.java
"$bt/d8" --release --min-api 26 --lib "$android_jar" --output "$bau/dex" \
  "$bau"/klassen/app/teachertracker/*.class

mv "$bau/dex/classes.dex" "$bau/inhalt/"
apk="$project_root/$bau/roh.apk"
(cd "$bau/inhalt" && zip -q -X "$apk" classes.dex && zip -q -X -0 -r "$apk" lib)
"$bt/zipalign" -f -P 16 4 "$bau/roh.apk" "$bau/gerade.apk"
"$bt/apksigner" sign --ks "$keystore" --ks-key-alias androiddebugkey --ks-pass env:KEYSTORE_PASSWORD \
  --v4-signing-enabled false --out dist/TeacherTracker.apk "$bau/gerade.apk"
printf 'APK erstellt: %s\n' "$project_root/dist/TeacherTracker.apk"
