use std::{fs::File, io::Read, path::Path};
use voice_clock_pack::{stage_pack, DayChoice, Manifest, PlaybackMode};

uniffi::setup_scaffolding!();

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum PackError {
    #[error("{reason}")]
    Invalid { reason: String },
}

#[derive(uniffi::Record)]
pub struct ClockPack {
    pub project_id: String,
    pub name: String,
    pub voices: Vec<VoiceAsset>,
    pub alarms: Vec<ClockAlarm>,
    pub credits: Vec<String>,
}

#[derive(uniffi::Record)]
pub struct VoiceAsset {
    pub id: String,
    pub name: String,
    pub text: String,
    pub file: String,
    pub style_id: u32,
    pub speed: f64,
    pub synthesis: Option<SynthesisDetails>,
}

#[derive(uniffi::Record)]
pub struct SynthesisDetails {
    pub pitch: f64,
    pub intonation: f64,
    pub volume: f64,
    pub pre_silence: f64,
    pub post_silence: f64,
}

#[derive(uniffi::Record)]
pub struct ClockAlarm {
    pub id: String,
    pub name: String,
    pub time: String,
    pub enabled: bool,
    pub repeat_until_stopped: bool,
    pub volume: u8,
    pub days: Vec<AlarmDay>,
}

#[derive(uniffi::Record)]
pub struct AlarmDay {
    pub iso_day: u8,
    pub configured_voice_id: Option<String>,
    pub effective_voice_id: Option<String>,
}

#[uniffi::export]
pub fn max_pack_bytes() -> u64 {
    voice_clock_pack::MAX_ARCHIVE
}

#[uniffi::export]
pub fn import_pack(source: String, stage: String) -> Result<ClockPack, PackError> {
    stage_pack(Path::new(&source), Path::new(&stage))
        .map(clock_pack)
        .map_err(|err| PackError::Invalid { reason: format!("{err:#}") })
}

#[uniffi::export]
pub fn open_pack(manifest_path: String) -> Result<ClockPack, PackError> {
    let read = || -> Result<_, Box<dyn std::error::Error>> {
        let mut bytes = Vec::new();
        File::open(manifest_path)?.take(voice_clock_pack::MAX_MANIFEST + 1).read_to_end(&mut bytes)?;
        Ok(clock_pack(Manifest::decode(&bytes)?))
    };
    read().map_err(|err| PackError::Invalid { reason: err.to_string() })
}

fn clock_pack(manifest: Manifest) -> ClockPack {
    ClockPack {
        project_id: manifest.project_id.to_string(),
        name: manifest.name,
        voices: manifest.voices.into_iter().map(|voice| VoiceAsset {
            id: voice.id.to_string(),
            name: voice.name,
            text: voice.text,
            file: voice.file,
            style_id: voice.style_id,
            speed: voice.speed,
            synthesis: voice.synthesis.map(|settings| SynthesisDetails {
                pitch: settings.pitch,
                intonation: settings.intonation,
                volume: settings.volume,
                pre_silence: settings.pre_silence,
                post_silence: settings.post_silence,
            }),
        }).collect(),
        alarms: manifest.alarms.into_iter().map(|alarm| {
            let days = (1..=7).map(|day| {
                let configured = match alarm.day_choice(day) {
                    DayChoice::Off => None,
                    DayChoice::Default => Some(alarm.voice_id),
                    DayChoice::Voice(id) => Some(id),
                };
                AlarmDay {
                    iso_day: day,
                    configured_voice_id: configured.map(|id| id.to_string()),
                    effective_voice_id: alarm.effective_voice(day).map(|id| id.to_string()),
                }
            }).collect();
            ClockAlarm {
                id: alarm.id.to_string(),
                name: alarm.name,
                time: alarm.time,
                enabled: alarm.enabled,
                repeat_until_stopped: alarm.playback_mode == PlaybackMode::RepeatUntilStopped,
                volume: alarm.volume,
                days,
            }
        }).collect(),
        credits: manifest.credits,
    }
}
