//! Project persistence and export, independent of Windows UI.
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, HashSet}, fs, io::Write, path::{Path, PathBuf}};
use uuid::Uuid;

mod pack;
pub use pack::{stage_pack, Manifest, PackVoice, MAX_ARCHIVE, MAX_MANIFEST};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SynthesisSettings {
    pub style_id: u32,
    pub speed: f64,
    pub pitch: f64,
    pub intonation: f64,
    pub volume: f64,
    pub pre_silence: f64,
    pub post_silence: f64,
}
impl Default for SynthesisSettings {
    fn default() -> Self { Self { style_id: 3, speed: 1.0, pitch: 0.0, intonation: 1.0, volume: 1.0, pre_silence: 0.1, post_silence: 0.1 } }
}
impl SynthesisSettings {
    pub fn validate(&self) -> Result<()> {
        ensure!((0.5..=2.0).contains(&self.speed), "Invalid speed");
        ensure!((-0.15..=0.15).contains(&self.pitch), "Invalid pitch");
        ensure!((0.0..=2.0).contains(&self.intonation), "Invalid intonation");
        ensure!((0.0..=2.0).contains(&self.volume), "Invalid volume");
        ensure!((0.0..=5.0).contains(&self.pre_silence), "Invalid pre_silence");
        ensure!((0.0..=5.0).contains(&self.post_silence), "Invalid post_silence");
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SynthesisOverrides {
    pub style_id: Option<u32>,
    pub speed: Option<f64>,
    pub pitch: Option<f64>,
    pub intonation: Option<f64>,
    pub volume: Option<f64>,
    pub pre_silence: Option<f64>,
    pub post_silence: Option<f64>,
}
impl SynthesisOverrides {
    pub fn resolve(&self, defaults: SynthesisSettings) -> SynthesisSettings {
        SynthesisSettings { style_id: self.style_id.unwrap_or(defaults.style_id), speed: self.speed.unwrap_or(defaults.speed), pitch: self.pitch.unwrap_or(defaults.pitch), intonation: self.intonation.unwrap_or(defaults.intonation), volume: self.volume.unwrap_or(defaults.volume), pre_silence: self.pre_silence.unwrap_or(defaults.pre_silence), post_silence: self.post_silence.unwrap_or(defaults.post_silence) }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Voice {
    pub id: Uuid,
    pub name: String,
    pub text: String,
    pub style_id: u32,
    pub speed: f64,
    pub file_name: String,
    #[serde(default)]
    pub play_chime: bool,
    #[serde(default)]
    pub overrides: Option<SynthesisOverrides>,
}
impl Voice {
    pub fn settings(&self, defaults: SynthesisSettings) -> SynthesisSettings {
        self.overrides.unwrap_or(SynthesisOverrides { style_id: Some(self.style_id), speed: Some(self.speed), ..Default::default() }).resolve(defaults)
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackMode { Once, RepeatUntilStopped }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alarm {
    pub id: Uuid,
    pub name: String,
    pub time: String,
    pub weekdays: Vec<u8>,
    pub voice_id: Uuid,
    pub enabled: bool,
    pub playback_mode: PlaybackMode,
    pub volume: u8,
    #[serde(default, deserialize_with = "read_overrides")]
    pub weekday_voice_ids: BTreeMap<String, Uuid>,
}
fn read_overrides<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<BTreeMap<String, Uuid>, D::Error> {
    struct Visitor;
    impl<'de> serde::de::Visitor<'de> for Visitor {
        type Value = BTreeMap<String, Uuid>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str("unique weekday keys") }
        fn visit_map<M: serde::de::MapAccess<'de>>(self, mut m: M) -> std::result::Result<Self::Value, M::Error> {
            let mut out = BTreeMap::new();
            while let Some((k, v)) = m.next_entry::<String, Uuid>()? {
                if out.insert(k, v).is_some() { return Err(serde::de::Error::custom("duplicate weekday override")); }
            }
            Ok(out)
        }
    }
    d.deserialize_map(Visitor)
}
impl Alarm {
    pub fn new(voice_id: Uuid) -> Self {
        Self { id: Uuid::new_v4(), name: String::new(), time: "06:30".into(), weekdays: (1..=7).collect(), voice_id, enabled: true, playback_mode: PlaybackMode::Once, volume: 100, weekday_voice_ids: BTreeMap::new() }
    }
    pub fn effective_voice(&self, day: u8) -> Option<Uuid> {
        if !self.enabled || !self.weekdays.contains(&day) { return None; }
        Some(self.weekday_voice_ids.get(&day.to_string()).copied().unwrap_or(self.voice_id))
    }
    pub fn references(&self, id: Uuid) -> bool {
        self.voice_id == id || self.weekday_voice_ids.values().any(|v| *v == id)
    }
    pub fn set_day(&mut self, day: u8, choice: DayChoice) {
        if !(1..=7).contains(&day) { return; }
        self.weekday_voice_ids.remove(&day.to_string());
        self.weekdays.retain(|d| *d != day);
        if choice != DayChoice::Off { self.weekdays.push(day); self.weekdays.sort_unstable(); }
        if let DayChoice::Voice(id) = choice { self.weekday_voice_ids.insert(day.to_string(), id); }
    }
    pub fn day_choice(&self, day: u8) -> DayChoice {
        if !self.weekdays.contains(&day) { DayChoice::Off }
        else if let Some(id) = self.weekday_voice_ids.get(&day.to_string()) { DayChoice::Voice(*id) }
        else { DayChoice::Default }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DayChoice { Off, Default, Voice(Uuid) }

fn valid_time(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 5 && b[2] == b':' && [0,1,3,4].iter().all(|i| b[*i].is_ascii_digit())
        && (b[0]-b'0')*10+b[1]-b'0' < 24 && (b[3]-b'0')*10+b[4]-b'0' < 60
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Project {
    pub version: u32,
    pub id: Uuid,
    pub name: String,
    pub voices: Vec<Voice>,
    #[serde(default)]
    pub alarms: Vec<Alarm>,
    #[serde(default)]
    pub synthesis_defaults: SynthesisSettings,
}
impl Project {
    pub fn new() -> Self {
        Self { version: 2, id: Uuid::new_v4(), name: "新規プロジェクト".into(), voices: vec![], alarms: vec![], synthesis_defaults: SynthesisSettings::default() }
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(self.version == 2, "未対応のプロジェクト形式");
        ensure!(!self.id.is_nil() && !self.name.trim().is_empty(), "プロジェクト名またはIDが不正です");
        self.synthesis_defaults.validate()?;
        let (mut ids, mut names) = (HashSet::new(), HashSet::new());
        for v in &self.voices {
            ensure!(!v.id.is_nil() && ids.insert(v.id), "音声IDが重複または不正です");
            ensure!(!v.name.trim().is_empty() && !v.text.trim().is_empty(), "表示名と文言を入力してください");
            v.settings(self.synthesis_defaults).validate()?;
            ensure!(safe_name(&v.file_name), "不正なWAVファイル名: {}", v.file_name);
            ensure!(names.insert(v.file_name.to_ascii_lowercase()), "ファイル名が重複しています: {}", v.file_name);
        }
        self.validate_alarms()
    }
    pub fn validate_alarms(&self) -> Result<()> {
        let ids: HashSet<_> = self.voices.iter().map(|v| v.id).collect();
        validate_alarms(&self.alarms, &ids)
    }
    pub fn load(path: &Path) -> Result<Self> {
        Self::decode(&fs::read(path)?)
    }
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut project: Self = serde_json::from_slice(bytes)?;
        if project.version == 1 && project.alarms.is_empty() { project.version = 2; }
        project.validate()?;
        Ok(project)
    }
    pub fn save(&self, path: &Path) -> Result<Vec<u8>> {
        self.save_impl(path, None)
    }
    pub fn save_existing(&self, path: &Path, expected: &[u8]) -> Result<Vec<u8>> {
        self.save_impl(path, Some(expected))
    }
    fn save_impl(&self, path: &Path, expected: Option<&[u8]>) -> Result<Vec<u8>> {
        self.validate()?;
        let bytes = serde_json::to_vec_pretty(self)?;
        let mut temp = tempfile::NamedTempFile::new_in(parent(path))?;
        temp.write_all(&bytes)?;
        temp.as_file().sync_all()?;
        if let Some(expected) = expected {
            ensure!(fs::read(path)? == expected, "ファイルが外部で変更されました。別名で保存してください");
            temp.persist(path).map_err(|e| e.error)?;
        } else {
            temp.persist_noclobber(path).map_err(|e| e.error)?;
        }
        Ok(bytes)
    }
}
fn validate_alarms(alarms: &[Alarm], ids: &HashSet<Uuid>) -> Result<()> {
    let mut alarm_ids = HashSet::new();
    for alarm in alarms {
        ensure!(!alarm.id.is_nil() && alarm_ids.insert(alarm.id), "アラームIDが重複または不正です");
        ensure!(!alarm.name.trim().is_empty() && valid_time(&alarm.time), "アラーム名と時刻（HH:mm）を確認してください");
        ensure!(alarm.volume <= 100 && ids.contains(&alarm.voice_id), "音量または基本音声が不正です");
        let days: HashSet<_> = alarm.weekdays.iter().copied().collect();
        ensure!(!days.is_empty() && days.len() == alarm.weekdays.len() && days.iter().all(|d| (1..=7).contains(d)), "曜日の指定が不正です");
        for (day, voice) in &alarm.weekday_voice_ids {
            ensure!(days.iter().any(|d| d.to_string() == *day) && ids.contains(voice), "曜日別音声の参照が不正です");
        }
    }
    Ok(())
}

fn parent(path: &Path) -> &Path {
    path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."))
}
fn safe_name(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".wav") else { return false };
    let upper = stem.to_ascii_uppercase();
    !stem.is_empty() && stem.len() <= 120
        && stem.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
        && !matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        && !(upper.len() == 4 && (upper.starts_with("COM") || upper.starts_with("LPT")) && upper.as_bytes()[3].is_ascii_digit())
}

#[derive(Default)]
pub struct ExportControl {
    cancelled: std::sync::atomic::AtomicBool,
    completed: std::sync::atomic::AtomicUsize,
    publish_lock: std::sync::Mutex<()>,
}
impl ExportControl {
    pub fn cancel(&self) {
        let _guard = self.publish_lock.lock().unwrap_or_else(|e| e.into_inner());
        self.cancelled.store(true, std::sync::atomic::Ordering::Release);
    }
    pub fn cancelled(&self) -> bool { self.cancelled.load(std::sync::atomic::Ordering::Acquire) }
    pub fn completed(&self) -> usize { self.completed.load(std::sync::atomic::Ordering::Acquire) }
    fn check(&self) -> Result<()> { ensure!(!self.cancelled(), "一括生成をキャンセルしました"); Ok(()) }
}
#[cfg(test)]
pub fn export(project: &Project, directory: &Path, synthesize: impl FnMut(&Voice) -> Result<Vec<u8>>, credits: &[String]) -> Result<PathBuf> {
    export_controlled(project, directory, synthesize, credits, &ExportControl::default())
}
pub fn export_controlled(project: &Project, directory: &Path, mut synthesize: impl FnMut(&Voice) -> Result<Vec<u8>>, credits: &[String], control: &ExportControl) -> Result<PathBuf> {
    control.check()?;
    project.validate()?;
    ensure!(!project.voices.is_empty(), "音声がありません");
    fs::create_dir_all(directory)?;
    let stage = tempfile::tempdir_in(directory)?;
    let root = stage.path().join("export");
    fs::create_dir(&root)?;
    fs::create_dir(root.join("voices"))?;
    let mut zip = zip::ZipWriter::new(fs::File::create(root.join("schedule.voiceclock.zip"))?);
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let manifest_bytes = serde_json::to_vec_pretty(&Manifest::from_project(project, credits))?;
    zip.start_file("manifest.json", options)?;
    zip.write_all(&manifest_bytes)?;
    fs::write(root.join("manifest.json"), &manifest_bytes)?;
    for (i, v) in project.voices.iter().enumerate() {
        control.check()?;
        let wav = synthesize(v).with_context(|| format!("合成失敗: {}", v.name))?;
        control.check()?;
        ensure!(wav.len() >= 44 && &wav[..4] == b"RIFF" && &wav[8..12] == b"WAVE", "WAV形式が不正です");
        let file = format!("voices/{}", v.file_name);
        fs::write(root.join(&file), &wav)?;
        zip.start_file(file, options)?;
        zip.write_all(&wav)?;
        control.completed.store(i + 1, std::sync::atomic::Ordering::Release);
    }
    zip.finish()?.sync_all()?;
    // Reserve a unique output directory; no previous export is overwritten.
    let dest = directory.join(format!("voice-pack-{}", Uuid::new_v4()));
    if dest.exists() { bail!("出力先が既に存在します"); }
    let _guard = control.publish_lock.lock().unwrap_or_else(|e| e.into_inner());
    control.check()?;
    fs::rename(&root, &dest)?;
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Project {
        let mut p = Project::new();
        p.voices.push(Voice { id: Uuid::new_v4(), name: "起床".into(), text: "起きるのだ".into(), style_id: 3, speed: 1.0, file_name: "wake.wav".into(), play_chime: false, overrides: None });
        p
    }
    #[test]
    fn synthesis_inheritance_and_legacy() -> Result<()> {
        let mut p = sample();
        p.synthesis_defaults.pitch = 0.1;
        p.synthesis_defaults.speed = 1.5;
        assert_eq!(p.voices[0].settings(p.synthesis_defaults).speed, 1.0);
        p.voices[0].overrides = Some(SynthesisOverrides { pitch: Some(-0.1), ..Default::default() });
        let s = p.voices[0].settings(p.synthesis_defaults);
        assert_eq!(s.speed, 1.5);
        assert_eq!(s.pitch, -0.1);
        p.validate()?;
        p.voices[0].overrides.as_mut().unwrap().volume = Some(9.0);
        assert!(p.validate().is_err());
        Ok(())
    }
    #[test]
    fn weekday_resolution_and_validation() -> Result<()> {
        let mut p = sample();
        let base = p.voices[0].id;
        let mut v = p.voices[0].clone();
        v.id = Uuid::new_v4(); v.file_name = "monday.wav".into();
        let monday = v.id; p.voices.push(v);
        let mut alarm = Alarm::new(base); alarm.name = "起床".into();
        alarm.set_day(1, DayChoice::Voice(monday));
        alarm.set_day(7, DayChoice::Off);
        assert_eq!(alarm.effective_voice(1), Some(monday));
        assert_eq!(alarm.effective_voice(2), Some(base));
        assert_eq!(alarm.effective_voice(7), None);
        p.alarms.push(alarm.clone()); p.validate()?;
        p.alarms[0].enabled = false;
        assert_eq!(p.alarms[0].effective_voice(1), None);
        p.voices.pop(); assert!(p.validate().is_err());
        Ok(())
    }
    #[test]
    fn invalid_time_and_duplicate_override() {
        for t in ["24:00", "12:60", "6:30", "ab:cd", "06:3"] { assert!(!valid_time(t)); }
        assert!(valid_time("23:59"));
        let id = Uuid::new_v4();
        let json = format!(r#"{{"1":"{id}","1":"{id}"}}"#);
        let mut de = serde_json::Deserializer::from_str(&json);
        assert!(read_overrides(&mut de).is_err());
    }
    #[test]
    fn round_trip_and_no_overwrite() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("test.voiceproject.json");
        let p = sample();
        let written = p.save(&path)?;
        assert_eq!(written, fs::read(&path)?);
        let loaded = Project::load(&path)?;
        assert_eq!(loaded.id, p.id);
        assert_eq!(loaded.voices[0].id, p.voices[0].id);
        assert!(p.save(&path).is_err());
        Ok(())
    }
    #[test]
    fn overwrite_only_expected_content() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("project.json");
        let mut p = sample();
        p.save(&path)?;
        let original = fs::read(&path)?;
        p.name = "updated".into();
        let updated = p.save_existing(&path, &original)?;
        assert_eq!(updated, fs::read(&path)?);
        assert_eq!(Project::load(&path)?.name, "updated");
        assert!(p.save_existing(&path, &original).is_err());
        fs::write(&path, b"external")?;
        assert!(p.save_existing(&path, &updated).is_err());
        assert_eq!(fs::read(&path)?, b"external");
        Ok(())
    }
    #[test]
    fn rejects_unsafe_and_duplicate_names() {
        let mut p = sample();
        let mut second = p.voices[0].clone();
        second.id = Uuid::new_v4();
        second.file_name = "WAKE.wav".into();
        p.voices.push(second);
        assert!(p.validate().is_err());
        for n in ["../a.wav", "CON.wav", "a/b.wav", "a.txt", "a.wav:stream"] { assert!(!safe_name(n)); }
    }
    #[test]
    fn export_failure_does_not_publish() -> Result<()> {
        let dir = tempfile::tempdir()?;
        assert!(export(&sample(), dir.path(), |_| bail!("test"), &[]).is_err());
        assert_eq!(fs::read_dir(dir.path())?.count(), 0);
        Ok(())
    }
    #[test]
    fn cancellation_leaves_previous_output_intact() -> Result<()> {
        let dir = tempfile::tempdir()?;
        fs::write(dir.path().join("previous"), b"keep")?;
        let control = ExportControl::default();
        let p = sample();
        assert!(export_controlled(&p, dir.path(), |_| {
            control.cancel();
            Ok(vec![0; 44])
        }, &[], &control).is_err());
        assert_eq!(control.completed(), 0);
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        assert_eq!(fs::read(dir.path().join("previous"))?, b"keep");
        Ok(())
    }
    // Valid mono 16-bit PCM fixture; no engine assets needed in CI.
    fn pcm_fixture(sample: i16) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend(b"RIFF"); b.extend(38u32.to_le_bytes()); b.extend(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes()); b.extend(1u16.to_le_bytes()); b.extend(1u16.to_le_bytes());
        b.extend(24000u32.to_le_bytes()); b.extend(48000u32.to_le_bytes());
        b.extend(2u16.to_le_bytes()); b.extend(16u16.to_le_bytes()); b.extend(b"data");
        b.extend(2u32.to_le_bytes()); b.extend(sample.to_le_bytes()); b
    }
    #[test]
    fn project_to_pack_round_trip() -> Result<()> {
        use std::io::Read;
        let temp = tempfile::tempdir()?;
        let mut p = sample();
        p.synthesis_defaults.speed = 1.4;
        let base = p.voices[0].id;
        let mut monday = p.voices[0].clone();
        monday.id = Uuid::new_v4();
        monday.file_name = "monday.wav".into();
        monday.overrides = Some(SynthesisOverrides { pitch: Some(-0.1), ..Default::default() });
        let monday_id = monday.id;
        p.voices.push(monday);
        let mut alarm = Alarm::new(base);
        alarm.name = "起床".into();
        alarm.set_day(1, DayChoice::Voice(monday_id));
        alarm.set_day(7, DayChoice::Off);
        p.alarms.push(alarm);
        let file = temp.path().join("project.voiceproject.json");
        p.save(&file)?;
        let loaded = Project::load(&file)?;
        let control = ExportControl::default();
        let out = export_controlled(&loaded, &temp.path().join("packs"), |v| {
            Ok(pcm_fixture(if v.id == base { 100 } else { 200 }))
        }, &["VOICEVOX:ずんだもん".into()], &control)?;
        assert_eq!(control.completed(), 2);
        let staged = tempfile::tempdir_in(temp.path())?;
        let imported = stage_pack(&out.join("schedule.voiceclock.zip"), staged.path())?;
        assert_eq!(imported.project_id, p.id);
        assert_eq!(imported.alarms[0].effective_voice(1), Some(monday_id));
        assert_eq!(imported.alarms[0].effective_voice(7), None);
        assert_eq!(fs::read(staged.path().join("voices/monday.wav"))?, pcm_fixture(200));
        let mut zip = zip::ZipArchive::new(fs::File::open(out.join("schedule.voiceclock.zip"))?)?;
        assert_eq!(zip.len(), 3);
        let mut manifest = Vec::new();
        zip.by_name("manifest.json")?.read_to_end(&mut manifest)?;
        assert_eq!(manifest, fs::read(out.join("manifest.json"))?);
        let json: serde_json::Value = serde_json::from_slice(&manifest)?;
        assert_eq!(json["version"], 2);
        assert_eq!(json["project_id"], p.id.to_string());
        assert_eq!(json["voices"][1]["synthesis"]["speed"], 1.4);
        assert_eq!(json["voices"][1]["synthesis"]["pitch"], -0.1);
        assert_eq!(json["alarms"][0]["weekday_voice_ids"]["1"], monday_id.to_string());
        assert_eq!(json["credits"][0], "VOICEVOX:ずんだもん");
        let alarm: Alarm = serde_json::from_value(json["alarms"][0].clone())?;
        assert_eq!(alarm.effective_voice(1), Some(monday_id));
        assert_eq!(alarm.effective_voice(2), Some(base));
        assert_eq!(alarm.effective_voice(7), None);
        for (name, sample) in [("wake.wav", 100), ("monday.wav", 200)] {
            let path = format!("voices/{name}");
            let mut bytes = Vec::new();
            zip.by_name(&path)?.read_to_end(&mut bytes)?;
            assert_eq!(bytes, pcm_fixture(sample));
            assert_eq!(bytes, fs::read(out.join(path))?);
        }
        Ok(())
    }
    #[test]
    fn import_rejects_unsafe_or_incomplete_archives() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let manifest = serde_json::to_vec(&Manifest::from_project(&sample(), &[]))?;
        for (index, entry_name) in ["../escaped.wav", "voices/other.wav", "voices/wake.wav"].into_iter().enumerate() {
            let source = temp.path().join(format!("invalid-{index}.zip"));
            let mut zip = zip::ZipWriter::new(fs::File::create(&source)?);
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file("manifest.json", options)?;
            zip.write_all(&manifest)?;
            zip.start_file(entry_name, options)?;
            let wav = if index == 2 { vec![0; 44] } else { pcm_fixture(100) };
            zip.write_all(&wav)?;
            zip.finish()?;
            let stage = tempfile::tempdir_in(temp.path())?;
            assert!(stage_pack(&source, stage.path()).is_err());
            assert!(!stage.path().join("manifest.json").exists());
            assert!(!temp.path().join("escaped.wav").exists());
        }
        Ok(())
    }

    #[test]
    fn zip_and_wav_outputs() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let p = sample();
        let mut wav = vec![0; 44];
        wav[..4].copy_from_slice(b"RIFF");
        wav[8..12].copy_from_slice(b"WAVE");
        let dest = export(&p, dir.path(), |_| Ok(wav.clone()), &["VOICEVOX:ずんだもん".into()])?;
        let mut zip = zip::ZipArchive::new(fs::File::open(dest.join("schedule.voiceclock.zip"))?)?;
        assert_eq!(zip.len(), 2);
        assert_eq!(zip.by_name("voices/wake.wav")?.size(), 44);
        assert_eq!(fs::read(dest.join("voices/wake.wav"))?, wav);
        Ok(())
    }
}
