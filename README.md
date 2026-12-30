# TeacherTracker

TeacherTracker is a Rust app for everyday school life with WebUntis, on Linux, Windows, Android and iPhone. The app itself is in German. It works with any school that uses WebUntis and is not affiliated with Untis GmbH.

- **Übersicht:** next school day, next exam, open tasks and timetable changes at a glance.
- **Stundenplan:** your own week, with exams, cancellations, substitutions and room changes marked. On phones it is laid out like Untis Mobile: tap a lesson for details, swipe to change the week.
- **Tests & Aufgaben:** exams and homework from WebUntis plus your own tasks, with study steps, notes and a reminder at a set time.
- **Noten:** shows which grade (and how many points) the next exam needs for each final grade.
- **Lehrer finden:** where a teacher is right now or next week.

## Install

Download the file for your system from the [latest release](../../releases/latest).

- **Android** (8 or later): open `TeacherTracker.apk` on the phone.
- **Windows:** start `TeacherTracker.exe`. Windows may warn because the file is not signed.
- **Linux** (x86-64, glibc 2.35 or later): unpack `TeacherTracker-Linux.tar.gz` and start `teacher-tracker`.
- **iPhone:** see [below](#iphone).

## Sign in

Open WebUntis in the browser and look at the address, for example `https://my-school.webuntis.com/WebUntis/?school=my-school`. *Server* is the part after `https://` up to the next slash, *Schule* is the value after `school=`. If the address has no `school=`, try the first part of the server name. User name and password are the ones you use in WebUntis.

## Notifications (Linux and Android)

Both report timetable changes, new exams and homework, upcoming exams, the start of the school day and your own reminders. What gets reported is set in the app under *Einstellungen*.

On Linux, `teacher-tracker --pruefen` syncs once without a window. `packaging/arch/install-user.sh` installs a systemd user timer that runs it every 30 minutes. For a reminder at a set time, the app starts a one-time timer that runs `teacher-tracker --erinnern`. To turn everything off:

```bash
systemctl --user disable --now teacher-tracker-pruefen.timer
```

On Android, a background service checks about every 15 minutes, even when the app is closed. Reminders are exact to the minute. Windows and iPhone have no notifications yet.

After WebUntis rejects a password, the background check stops logging in until you sign in again in the app, so it cannot lock the account.

## Data

The app talks only to the WebUntis server you enter. Everything else stays on the device, in `~/.local/share/teacher-tracker` on Linux and `%APPDATA%\TeacherTracker` on Windows: `daten.json` holds your own tasks, notes and grades (back up this one), `untis.json` is the last sync, and `schultermine.ics` is a calendar file you can add to a calendar app.

## Tests

`cargo test` checks the logic and clicks through the whole interface without opening a window. Set `TT_BILDER=<folder>` to save a screenshot of every page.

## Build on Windows

Install the stable Rust toolchain, then run this in PowerShell from the project directory:

```powershell
cargo build --release
```

The executable is `target\release\teacher-tracker.exe`.

## Build on Arch Linux

Install Rust and the native build dependencies:

```bash
sudo pacman -S --needed base-devel rust pkgconf dbus libxkbcommon wayland libx11 mesa
```

Then build the application:

```bash
cargo build --release
```

The executable is `target/release/teacher-tracker`.

To install a user-local app launcher in KDE/GNOME's application menu, run:

```bash
./packaging/arch/install-user.sh
```

## Windows portable build

From PowerShell, run `packaging\windows\build.ps1`. It creates a ZIP containing the release executable and this README under `dist\`.

## Windows build from Linux

`packaging/windows/build.sh` creates a single `dist/TeacherTracker.exe` that needs no installation. It uses the same `~/Android/rustup` toolchain with the target `x86_64-pc-windows-gnullvm`, plus [llvm-mingw](https://github.com/mstorsjo/llvm-mingw) in `~/Android/llvm-mingw`.

## iPhone

`packaging/ios/build.sh` creates `dist/TeacherTracker.ipa`. It needs a Mac with Xcode. Without a Mac, start the GitHub workflow *Bauen* (Actions > Bauen > Run workflow) and download the IPA from the finished run.

The IPA is not signed, so an iPhone does not accept it directly. A sideloading tool such as [iloader](https://github.com/nab138/iloader) or [Sideloader](https://github.com/Dadoum/Sideloader) signs it with your Apple ID and installs it. With a free Apple ID the app stops opening after 7 days and has to be signed again. The app needs iOS 15 or later.

## Portable Linux build

`packaging/linux/build.sh` creates `dist/TeacherTracker-Linux.tar.gz` with the executable. It runs on x86-64 systems with a glibc at least as new as the one on the build machine, so the workflow *Bauen* builds it on Ubuntu 22.04.

## Teacher names and lesson times

Both come from WebUntis at every sync. Many schools do not let students read the teacher list. *Lehrer finden* then has no name suggestions, but the abbreviation from your timetable still works. If the school does not release its lesson times, the phone view builds the rows from your lessons.

## Credential storage

The app stores the WebUntis login in the operating system's credential store. Windows builds use Windows Credential Manager. iPhone builds use the iOS keychain. Linux builds use the Linux keyring backend with Secret Service support; Arch Linux needs a Secret Service-compatible keyring such as GNOME Keyring or KWallet running in the desktop session.

The credentials are not written to the project directory. If the system credential store is unavailable, the app displays a save error instead of silently writing the password as a plain-text file.

## Android APK

`packaging/android/build.sh` creates `dist/TeacherTracker.apk`. It expects these under `~/Android` (set `TEACHERTRACKER_TOOLS` for another folder):

- `Sdk`: Android SDK with platform 34, build tools and an NDK
- `rustup`: a Rust toolchain with the targets `aarch64-linux-android` and `x86_64-linux-android`

A JDK and `zip` are needed as well. The small Java part in `packaging/android/java` contains what Rust cannot do on Android: the background service, the alarm and notifications.

The APK is signed with `~/.android/debug.keystore`. To use your own key, set `TEACHERTRACKER_KEYSTORE` and `TEACHERTRACKER_KEYSTORE_PASSWORD` (the key alias must be `androiddebugkey`). Android only installs an update that is signed with the same key as the installed app.

Android stores saved credentials in its encrypted, Keystore-backed credential store.

## Lizenz

Jeder darf den Code nutzen, ändern und weitergeben. Dabei muss „AusserlechnerYannick“ als ursprünglicher Autor genannt werden, und alles, was daraus entsteht, muss kostenlos bleiben. Es gilt der Text in [LICENSE](LICENSE). Ohne Gewähr.
