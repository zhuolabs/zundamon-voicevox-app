#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"

package=com.zhuolabs.voiceclock
test_class=$package.PackStoreTest
./gradlew :app:connectedDebugAndroidTest \
  -Pandroid.testInstrumentationRunnerArguments.verifySystemAlarm=true \
  "-Pandroid.testInstrumentationRunnerArguments.notClass=$test_class#seedSystemAlarmForReboot"

# Reinstall after the connected test task. The emulator is disposable.
adb install -r app/build/outputs/apk/debug/app-debug.apk
adb install -r -t app/build/outputs/apk/androidTest/debug/app-debug-androidTest.apk
adb shell am start -W -n "$package/.MainActivity"
seed_result=$(adb shell am instrument -w -r \
  -e verifySystemAlarm true -e seedRebootAlarm true \
  -e class "$test_class#seedSystemAlarmForReboot" \
  "$package.test/androidx.test.runner.AndroidJUnitRunner" | tr -d '\r')
printf '%s\n' "$seed_result"
grep -Fq 'OK (1 test)' <<< "$seed_result"
trigger=$(sed -n 's/^INSTRUMENTATION_STATUS: voiceClockRebootAlarmMillis=\([0-9]*\)$/\1/p' <<< "$seed_result")
[[ "$trigger" =~ ^[0-9]+$ ]]
# Keep the app out of Android's stopped state after instrumentation exits.
adb shell am start -W -n "$package/.MainActivity"
package_state=$(adb shell dumpsys package "$package")
grep -Eq 'User 0: .*stopped=false .*notLaunched=false' <<< "$package_state"
adb shell input keyevent KEYCODE_HOME
before_boot=$(adb shell settings get global boot_count | tr -d '\r')
[[ "$before_boot" =~ ^[0-9]+$ ]]

# Reboot through Android so it can flush package and permission state on shutdown.
# The shell may disconnect before the power command can return.
if ! reboot_output=$(timeout 90 adb shell svc power reboot 2>&1); then
    printf '%s\n' "$reboot_output"
fi
timeout 120 adb wait-for-device
deadline=$((SECONDS + 150))
while (( SECONDS < deadline )); do
    boot_count=$(adb shell settings get global boot_count 2>/dev/null | tr -d '\r' || true)
    booted=$(adb shell getprop sys.boot_completed 2>/dev/null | tr -d '\r' || true)
    if [[ "$boot_count" =~ ^[0-9]+$ && "$booted" == 1 ]] && (( boot_count > before_boot )); then
        adb shell input keyevent KEYCODE_WAKEUP
        adb shell wm dismiss-keyguard
        break
    fi
    sleep 2
done
[[ "$boot_count" =~ ^[0-9]+$ && "$booted" == 1 ]] && (( boot_count > before_boot ))

# Query the OS without launching Voice Clock or an instrumentation process.
deadline=$((SECONDS + 45))
while (( SECONDS < deadline )); do
    alarm_state=$(adb shell dumpsys alarm)
    if awk -v expected="time:$trigger" '$1 == "user:0" && $3 == expected { found=1 } END { exit !found }' <<< "$alarm_state"; then
        printf 'Verified Android restored the alarm for epoch millis %s after reboot.\n' "$trigger"
        exit 0
    fi
    sleep 2
done
sed -n '/Next alarm clock information:/,+6p' <<< "$alarm_state"
adb shell cmd appops get "$package" SCHEDULE_EXACT_ALARM || true
adb shell dumpsys package "$package" | grep -E 'stopped=|POST_NOTIFICATIONS' || true
adb logcat -d -s VoiceClock AndroidRuntime | tail -40 || true
echo 'Android did not restore the alarm after reboot.' >&2
exit 1
