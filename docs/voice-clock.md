# Voice Clock (Android)

Import a complete Voice Clock Pack via Storage Access Framework. No voice generation, alarm creation, time editing, weekday editing or voice reassignment in Android. Show imported schedule read-only and next alarm; provide runtime pause/resume and stop playback without altering imported configuration. Default to one active project snapshot; importing another pack replaces it after explicit confirmation. Reimport of same project atomically replaces the entire snapshot including removed alarms and voices, cancelling obsolete OS alarms. Reject invalid packs without disturbing current schedule. Store assets privately and schedule future occurrences in device local time. Handle exact-alarm permission, notification permission, lock screen, reboot, timezone changes, DST and audio focus. No retroactive alarms on import; same-minute events run in deterministic order. Runtime pause is device-local and not exported.

At each scheduled occurrence, resolve the ISO weekday in the device's local time zone: if the alarm is disabled or weekday inactive, do not play; otherwise use the weekday override when present, else the default voice. Resolve against the scheduled occurrence date, not a potentially delayed callback's execution date. Display the effective voice for the next occurrence. Reject any pack with invalid overrides before replacing the active snapshot.


## Android 0.9

The Android CLI project lives in [android/](../android/README.md). Permissions for exact alarms and playback notifications are required to arm a schedule. After a restart, the app restores future alarms on the device's first unlock. For daylight-saving gaps it skips the missing local time, and for overlaps it schedules only the earlier occurrence. Concurrent alarms at the same minute play in UUID order before repeating eligible audio. Starting a later scheduled batch replaces any previous playback. These behaviours are subject to the 0.9 device acceptance checklist.
