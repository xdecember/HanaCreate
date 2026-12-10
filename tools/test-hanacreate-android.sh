#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
serial="${ANDROID_SERIAL:-emulator-5554}"
display="${HANACREATE_TEST_DISPLAY:-1280x800/240}"
abis="${PROCRAFT_ABIS:-arm64-v8a}"
application_id="com.hanacreate"
application_id_suffix="${HANACREATE_TEST_APPLICATION_ID_SUFFIX:-.nativetest}"
test_package="${application_id}${application_id_suffix}"
apk="$root/android/app/build/outputs/apk/debug/app-debug.apk"
test_dir="$HOME/HanaCreateResources/Playgroundtesting"
test_apk="$test_dir/HanaCreate-native-standard-paint.apk"

command -v adb >/dev/null
command -v scrcpy >/dev/null
adb -s "$serial" get-state >/dev/null

cd "$root"
"$root/tools/build-android.sh" assembleDebug "-Pprocraft.abis=$abis" "-Pprocraft.debugApplicationIdSuffix=$application_id_suffix"

test -s "$apk"
mkdir -p "$test_dir"
install -m 0644 "$apk" "$test_apk"
adb -s "$serial" install -r "$test_apk"
printf 'Test APK: %s\n' "$test_apk"

# Keep the phone main display untouched; scrcpy creates a separate Android display on the RMX1971 X11 desktop.
exec scrcpy -s "$serial" "--new-display=$display" "--start-app=$test_package"
