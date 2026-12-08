# Voice Clock Studio / Voice Clock

User-approved revision (2026-12-07), superseding the voice-only architecture: Voice Clock Studio (Windows, Rust/windows-reactor) owns both voice assets and alarm schedules. Voice Clock (Android) imports a complete Voice Clock Pack and executes it locally, without synthesis or schedule editing. Keep project, voice and alarm UUIDs stable and independent of labels. Separate voice and schedule domain models from UI, preserve engine/playback and background effects. The existing repository and executable names remain initially for compatibility. Android is an independent Gradle project in the same repository.

## Startup and synthesis runtime
Project restoration and VVM metadata enumeration run independently. The UI may edit and save after restoration without a loaded GPU runtime. The engine indexes talk style IDs to VVM paths; the synthesizer and model sessions are initialized lazily behind a mutex, with a per-process loaded-path set. The restored project's distinct referenced models (or default style for an empty project) are prewarmed in the background. Preview and export share the same runtime. Startup and foreground synthesis publish separate progress snapshots; polling stops when neither operation is active. A failed runtime/model load can be retried at synthesis; metadata enumeration failure requires restarting after correcting assets. No persistent model cache or eviction is introduced.


## Shared pack and Android runtime

The Studio exporter and Android importer use the same Rust crate for the manifest, schedule validation and weekday voice resolution. A separate UniFFI crate exposes the read-only pack and resolved voice assignments to Kotlin. Android keeps one active pack in private storage and commits a replacement only after validating and extracting the entire archive. The OS alarm and foreground playback use a generation identifier so stale callbacks cannot play from an earlier snapshot. Android owns permissions, timezone and daylight-saving decisions, scheduling and audio playback. The Android 0.9 verification and joint release are described in [the Android README](../android/README.md).
