# Voice Clock Pack v2

UTF-8 JSON and ZIP. Editing file suffix .voiceproject.json: {version:2,id:UUID,name:string,voices:[{id:UUID,name:string,text:string,style_id:integer,speed:number,file_name:string}],alarms:[Alarm]}. Alarm = {id:UUID,name:string,time:string,weekdays:[integer],voice_id:UUID,enabled:boolean,playback_mode:string,volume:integer,weekday_voice_ids?:object}. time is strict HH:mm (00:00–23:59), weekdays are unique ISO weekdays 1=Monday through 7=Sunday, nonempty; playback_mode is once or repeat_until_stopped; volume is 0–100 percent. All alarm voice IDs must exist. IDs are unique within each entity type and non-nil. Pack suffix .voiceclock.zip, manifest.json contains {version:2,project_id:UUID,name:string,voices:[{id:UUID,name:string,text:string,file:string,style_id:integer,speed:number}],alarms:[Alarm],credits:[string]}. Each audio path is voices/<file_name>, RIFF/WAVE. Reject unknown versions, duplicate IDs, case-insensitive filename collisions, missing references/files, traversal, absolute paths, symlinks and unsafe ZIP entries. ASCII basename with letters/digits/underscore/hyphen and .wav; disallow Windows device names. Bound archive size and decompression; validate before atomic replacement. Pack is a complete authoritative snapshot, not a merge/delta. v1 draft project files may migrate to v2 with empty alarms; v1 voice-only packs are not runnable schedules. Model-specific credits and terms still apply.

## Weekday overrides (v2 additive field)

Optional `weekday_voice_ids` maps canonical string ISO weekday keys `"1"` through `"7"` to voice UUIDs. Missing field or empty object means no overrides. Every key must belong to the active `weekdays` array; every value must reference a voice in the same project. Reject invalid keys, duplicate keys and dangling references. For an enabled alarm on an active weekday, the override takes precedence over `voice_id`; otherwise `voice_id` is used. Inactive days do not play. All default and override voices must exist. Example: `"weekdays":[1,2,3,4,5], "voice_id":"<default UUID>", "weekday_voice_ids":{"1":"<Monday UUID>","5":"<Friday UUID>"}`. Both editor JSON and pack manifest use the same Alarm schema. The Android 0.9 importer uses this v2 format.

## Optional chime

The editing file can include a boolean `play_chime` on each voice. Studio enables it for new voices. If the field is absent in an older project, it is read as false. When enabled, Studio prepends the chime to the generated WAV before writing the pack. The manifest and Android import format use the existing audio paths.

## Synthesis settings

Editing files may include a project-level `synthesis_defaults` object and a voice-level `overrides` object. Both use the keys `style_id`, `speed`, `pitch`, `intonation`, `volume`, `pre_silence`, and `post_silence`. Silence is measured in seconds. Missing or null keys inside `overrides` inherit the corresponding project defaults. If the entire `overrides` object is absent or null, the voice's legacy `style_id` and `speed` are retained as overrides.

The exported manifest includes a `synthesis` object on each voice with all seven resolved settings. The top-level `style_id` and `speed` on each manifest voice match the values in that object. Playback uses the generated WAV and the alarm's separate playback volume.


The Android 0.9 importer limits archives and total expanded data to 256 MiB, the manifest to 2 MiB, and each WAV to 64 MiB. Up to 512 voices are supported. Install only after validation and extraction complete.
