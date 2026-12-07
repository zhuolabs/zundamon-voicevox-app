# Development instructions

Read docs/architecture.md, docs/voice-studio.md, docs/voice-clock.md, docs/voice-pack-format.md and docs/roadmap.md before changing code. These are the durable project memory. Update documentation and tests with behavior changes. Preserve Windows build, VOICEVOX assets and background Effect architecture. Never silently overwrite user output. Do not claim validation unless performed. Voice Clock Studio is the sole schedule and voice editor; Android Voice Clock imports and executes complete packs, never edits schedules.
