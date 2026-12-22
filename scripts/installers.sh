#!/usr/bin/env bash
# Builds the installers of all systems on a Mac and puts them into /installers.
# The names have the version. A new build replaces the old file of its system, and only once it has worked.
#   npm run installers             all of them
#   npm run installers -- windows  only one: macos, windows or android
set -euo pipefail
cd "$(dirname "$0")/.."

# makensis from Homebrew crashes without a UTF-8 locale.
export LANG=en_US.UTF-8 LC_ALL=en_US.UTF-8
if rustup_dir=$(brew --prefix rustup 2>/dev/null) && [ -d "$rustup_dir/bin" ]; then
  export PATH="$rustup_dir/bin:$PATH"
fi
export ANDROID_HOME="${ANDROID_HOME:-/opt/homebrew/share/android-commandlinetools}"
newest() { ls -d "$1"/* | sort -V | tail -1; }

version=$(node -p 'require("./src-tauri/tauri.conf.json").version')

mkdir -p installers
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# Puts a finished file in the place of all older ones of the same system.
publish() {
  local name="Almanacc-$version-$2"
  mv "$1" "installers/$name"
  find installers -maxdepth 1 -type f -name "Almanacc-*$2" ! -name "$name" -delete
}

android() {
  export NDK_HOME="${NDK_HOME:-$(newest "$ANDROID_HOME/ndk")}"
  npx tauri android build --apk --target aarch64 --ci </dev/null
  # The debug key of this computer. A phone accepts updates only with the same key.
  "$(newest "$ANDROID_HOME/build-tools")/apksigner" sign \
    --ks "$HOME/.android/debug.keystore" --ks-pass pass:android \
    --v4-signing-enabled false --out "$work/Almanacc-Android.apk" \
    src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release-unsigned.apk
  publish "$work/Almanacc-Android.apk" Android.apk
}

windows() {
  local out=target/x86_64-pc-windows-gnu/release/bundle/nsis
  rm -f "$out"/*-setup.exe
  npx tauri build --target x86_64-pc-windows-gnu --bundles nsis --ci </dev/null
  cp "$out"/*-setup.exe "$work/setup.exe"
  publish "$work/setup.exe" Windows-setup.exe
}

macos() {
  local out=target/release/bundle/dmg
  rm -f "$out"/*.dmg
  # With CI set, nothing asks the Finder to arrange the icons. It can keep the build waiting forever.
  CI=true npx tauri build --bundles dmg --ci </dev/null
  cp "$out"/*.dmg "$work/Almanacc.dmg"
  publish "$work/Almanacc.dmg" macOS.dmg
}

# One after another, because all of them write to dist. macOS comes last, because every build
# rewrites src-tauri/gen/schemas and the repository holds the ones from macOS.
for system in "${@:-all}"; do
  case "$system" in
    all) android; windows; macos ;;
    android | windows | macos) "$system" ;;
    *) echo "Unknown system: $system" >&2; exit 1 ;;
  esac
done
ls -lh installers
