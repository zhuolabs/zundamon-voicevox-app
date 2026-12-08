//! UIの状態と振る舞い。副作用はEffectとしてシェルに委譲する。
use std::{sync::Arc, path::PathBuf};
use crate::project::{Alarm, DayChoice, Project, Voice, SynthesisSettings, SynthesisOverrides};
use uuid::Uuid;
use crate::engine::{CharacterInfo, StyleInfo, SynthEngine};

#[derive(Clone, Copy, Debug)]
pub enum Parameter { Speed, Pitch, Intonation, Volume, PreSilence, PostSilence }
impl Parameter {
    pub fn bounds(self) -> (f64,f64) { match self { Self::Speed => (0.5, 2.0), Self::Pitch => (-0.15, 0.15), Self::Intonation => (0.0, 2.0), Self::Volume => (0.0, 2.0), Self::PreSilence => (0.0, 5.0), Self::PostSilence => (0.0, 5.0) } }
    pub fn get(self, s: SynthesisSettings) -> f64 { match self { Self::Speed => s.speed, Self::Pitch => s.pitch, Self::Intonation => s.intonation, Self::Volume => s.volume, Self::PreSilence => s.pre_silence, Self::PostSilence => s.post_silence } }
    pub fn override_value(self, s: SynthesisOverrides) -> Option<f64> { match self { Self::Speed => s.speed, Self::Pitch => s.pitch, Self::Intonation => s.intonation, Self::Volume => s.volume, Self::PreSilence => s.pre_silence, Self::PostSilence => s.post_silence } }
    fn set_default(self, s: &mut SynthesisSettings, v: f64) { match self { Self::Speed => s.speed = v, Self::Pitch => s.pitch = v, Self::Intonation => s.intonation = v, Self::Volume => s.volume = v, Self::PreSilence => s.pre_silence = v, Self::PostSilence => s.post_silence = v } }
    fn set_override(self, s: &mut SynthesisOverrides, v: Option<f64>) { match self { Self::Speed => s.speed = v, Self::Pitch => s.pitch = v, Self::Intonation => s.intonation = v, Self::Volume => s.volume = v, Self::PreSilence => s.pre_silence = v, Self::PostSilence => s.post_silence = v } }
}

pub enum Effect {
    LoadEngine,
    SynthesizePlay {
        engine: Arc<SynthEngine>,
        text: String,
        settings: SynthesisSettings,
    },
    SaveWav { wav: Arc<Vec<u8>> },
    SaveProject { project: Project, path: PathBuf, expected: Option<Vec<u8>> },
    OpenProject { path: PathBuf },
    Export { engine: Arc<SynthEngine>, project: Project, directory: PathBuf, control: Arc<crate::project::ExportControl> },
}

pub struct ViewModel {
    engine: Option<Arc<SynthEngine>>,
    pub characters: Vec<CharacterInfo>,
    pub selected_character: String,
    pub selected_style: u32,
    pub text: String,
    pub speed: f64,
    pub overrides: SynthesisOverrides,
    pub defaults_view: bool,
    pub busy: bool,
    pub export_control: Option<Arc<crate::project::ExportControl>>,
    pub export_completed: usize,
    pub last_wav: Option<Arc<Vec<u8>>>,
    pub status: String,
    pub project: Project,
    pub selected_voice: Option<Uuid>,
    pub voice_name: String,
    pub file_name: String,
    pub project_path: String,
    pub saved_path: Option<PathBuf>,
    pub saved_bytes: Option<Vec<u8>>,
    pub dirty: bool,
    pub alarm_draft: Option<Alarm>,
    pub schedule_view: bool,
}

impl ViewModel {
    pub fn new() -> (Self, Effect) {
        (
            Self {
                engine: None,
                characters: Vec::new(),
                selected_character: String::new(),
                selected_style: 0,
                text: String::new(),
                speed: 1.0,
                overrides: SynthesisOverrides::default(),
                defaults_view: false,
                busy: false,
                export_control: None,
                export_completed: 0,
                last_wav: None,
                status: "エンジンを読み込み中…".to_string(),
                project: Project::new(),
                selected_voice: None,
                voice_name: String::new(),
                file_name: format!("voice_{}.wav", Uuid::new_v4().simple()),
                project_path: String::new(),
                saved_path: None,
                saved_bytes: None,
                dirty: false,
                alarm_draft: None,
                schedule_view: false,
            },
            Effect::LoadEngine,
        )
    }

    pub fn alarm_pending(&self) -> bool {
        self.alarm_draft.as_ref().is_some_and(|a| !self.project.alarms.iter().any(|v| v == a))
    }
    pub fn select_alarm(&mut self, id: Uuid) {
        if self.alarm_draft.as_ref().is_some_and(|a| a.id == id) { return; }
        if self.alarm_pending() { self.status = "編集中のアラームを反映または取消してください".into(); return; }
        self.alarm_draft = self.project.alarms.iter().find(|a| a.id == id).cloned();
    }
    pub fn new_alarm(&mut self) {
        if self.alarm_pending() { self.status = "編集中のアラームを反映または取消してください".into(); return; }
        if let Some(v) = self.project.voices.first() { self.alarm_draft = Some(Alarm::new(v.id)); }
        else { self.status = "先に音声を登録してください".into(); }
    }
    pub fn duplicate_alarm(&mut self) {
        if self.busy || self.alarm_pending() { return; }
        if let Some(mut a) = self.alarm_draft.clone() {
            a.id = Uuid::new_v4();
            a.name.push_str("（コピー）");
            self.alarm_draft = Some(a);
            self.apply_alarm();
        }
    }
    pub fn set_alarm_time_part(&mut self, hour: bool, value: Option<f64>) {
        if self.busy { return; }
        let Some(value) = value.filter(|v| v.is_finite()) else { return; };
        if let Some(a) = &mut self.alarm_draft {
            let (h, m) = a.time.split_once(':').unwrap_or(("06", "30"));
            let mut h = h.parse::<u8>().unwrap_or(6);
            let mut m = m.parse::<u8>().unwrap_or(30);
            if hour { h = value.round().clamp(0.0,23.0) as u8; }
            else { m = value.round().clamp(0.0,59.0) as u8; }
            a.time = format!("{h:02}:{m:02}");
        }
    }
    pub fn apply_alarm(&mut self) {
        let Some(alarm) = self.alarm_draft.clone() else { return; };
        let mut candidate = self.project.clone();
        if let Some(a) = candidate.alarms.iter_mut().find(|a| a.id == alarm.id) { *a = alarm; }
        else { candidate.alarms.push(alarm); }
        candidate.alarms.sort_by(|a,b| a.time.cmp(&b.time).then(a.id.cmp(&b.id)));
        if let Err(e) = candidate.validate_alarms() { self.status = e.to_string(); return; }
        self.project = candidate;
        self.dirty = true;
        self.status = "アラームを反映しました".into();
    }
    pub fn delete_alarm(&mut self) {
        if let Some(a) = self.alarm_draft.take() {
            self.project.alarms.retain(|x| x.id != a.id);
            self.dirty = true;
        }
    }
    pub fn change_day(&mut self, day: u8, choice: DayChoice) {
        if let Some(a) = &mut self.alarm_draft { a.set_day(day, choice); }
    }
    pub fn preview_alarm(&mut self, day: u8) -> Option<Effect> {
        if self.busy { return None; }
        let id = self.alarm_draft.as_ref()?.effective_voice(day)?;
        let voice = self.project.voices.iter().find(|v| v.id == id)?;
        let engine = self.engine.clone()?;
        self.busy = true;
        self.status = "曜日別音声を試聴中…".into();
        Some(Effect::SynthesizePlay { engine, text: voice.text.clone(), settings: voice.settings(self.project.synthesis_defaults) })
    }
    pub fn effective_settings(&self) -> SynthesisSettings { self.overrides.resolve(self.project.synthesis_defaults) }
    fn sync_style(&mut self) {
        let s = self.effective_settings();
        self.speed = s.speed;
        self.selected_style = s.style_id;
        self.selected_character = self.characters.iter().find(|c| c.styles.iter().any(|x| x.id == s.style_id)).map(|c| c.name.clone()).unwrap_or_default();
    }
    pub fn set_parameter(&mut self, p: Parameter, value: Option<f64>, common: bool) {
        if self.busy { return; }
        let (lo,hi) = p.bounds();
        let value = match value { Some(v) if v.is_finite() => Some(v.clamp(lo,hi)), Some(_) => return, None => None };
        if common {
            let Some(value) = value else { return; };
            if p.get(self.project.synthesis_defaults) == value { return; }
            p.set_default(&mut self.project.synthesis_defaults, value);
            self.dirty = true;
        } else {
            if p.override_value(self.overrides) == value { return; }
            p.set_override(&mut self.overrides, value);
            self.sync_voice_settings();
        }
        self.sync_style();
        self.last_wav = None;
    }
    pub fn set_voice_style(&mut self, value: Option<u32>, common: bool) {
        if self.busy { return; }
        if let Some(id) = value {
            if !self.characters.iter().any(|c| c.styles.iter().any(|s| s.id == id)) { return; }
        }
        if common {
            let Some(id) = value else { return; };
            if self.project.synthesis_defaults.style_id == id { return; }
            self.project.synthesis_defaults.style_id = id;
            self.dirty = true;
        } else {
            if self.overrides.style_id == value { return; }
            self.overrides.style_id = value;
            self.sync_voice_settings();
        }
        self.sync_style();
        self.last_wav = None;
    }
    fn sync_voice_settings(&mut self) {
        let s = self.effective_settings();
        if let Some(v) = self.project.voices.iter_mut().find(|v| Some(v.id) == self.selected_voice) {
            v.overrides = Some(self.overrides);
            v.style_id = s.style_id;
            v.speed = s.speed;
            self.dirty = true;
        }
    }
    pub fn select_voice(&mut self, id: Uuid) {
        if self.selected_voice == Some(id) || self.busy { return; }
        if let Some(v) = self.project.voices.iter().find(|v| v.id == id).cloned() {
            self.selected_voice = Some(id);
            self.voice_name = v.name;
            self.file_name = v.file_name;
            self.text = v.text;
            self.overrides = v.overrides.unwrap_or(SynthesisOverrides { style_id: Some(v.style_id), speed: Some(v.speed), ..Default::default() });
            self.sync_style();
            self.last_wav = None;
        }
    }
    fn reset_voice(&mut self) {
        self.selected_voice = None;
        self.voice_name.clear();
        self.file_name = format!("voice_{}.wav", Uuid::new_v4().simple());
        self.text.clear();
        self.overrides = SynthesisOverrides::default();
        self.sync_style();
        self.last_wav = None;
    }
    pub fn new_voice(&mut self) {
        if self.busy { return; }
        self.reset_voice();
        let id = Uuid::new_v4();
        self.selected_voice = Some(id);
        self.voice_name = "新しい音声".into();
        let settings = self.effective_settings();
        self.project.voices.push(Voice { id, name: self.voice_name.clone(), text: String::new(), style_id: settings.style_id, speed: settings.speed, file_name: self.file_name.clone(), overrides: Some(self.overrides) });
        self.dirty = true;
    }
    pub fn sync_voice_text(&mut self) {
        if let Some(v) = self.project.voices.iter_mut().find(|v| Some(v.id) == self.selected_voice) {
            if v.name != self.voice_name || v.text != self.text || v.file_name != self.file_name {
                v.name = self.voice_name.clone();
                v.text = self.text.clone();
                v.file_name = self.file_name.clone();
                self.dirty = true;
            }
        }
    }
    pub fn apply_voice(&mut self, duplicate: bool) {
        if self.busy || self.selected_voice.is_none() { return; }
        let id = if duplicate { Uuid::new_v4() } else { self.selected_voice.unwrap_or_else(Uuid::new_v4) };
        let v = Voice { id, name: self.voice_name.clone(), text: self.text.clone(), style_id: self.selected_style, speed: self.speed,
            file_name: if duplicate { format!("voice_{}.wav", id.simple()) } else { self.file_name.clone() }, overrides: Some(self.overrides) };
        let mut candidate = self.project.clone();
        if let Some(existing) = candidate.voices.iter_mut().find(|x| x.id == id) { *existing = v.clone(); } else { candidate.voices.push(v.clone()); }
        self.project = candidate;
        self.selected_voice = Some(id);
        self.file_name = v.file_name;
        self.last_wav = None;
        self.dirty = true;
        self.status = "音声一覧を更新しました。プロジェクトを保存してください".into();
    }
    pub fn delete_voice(&mut self) {
        if let Some(id) = self.selected_voice {
            if self.project.alarms.iter().any(|a| a.references(id)) || self.alarm_draft.as_ref().is_some_and(|a| a.references(id)) {
                self.status = "アラームで使用中の音声です。先に参照を解除してください".into(); return;
            }
            self.project.voices.retain(|v| v.id != id);
            self.dirty = true;
            self.reset_voice();
        }
    }
    pub fn move_voice(&mut self, delta: isize) {
        if let Some(i) = self.project.voices.iter().position(|v| Some(v.id) == self.selected_voice) {
            if let Some(j) = i.checked_add_signed(delta).filter(|j| *j < self.project.voices.len()) {
                self.project.voices.swap(i, j);
                self.dirty = true;
            }
        }
    }
    pub fn has_unsaved_changes(&self) -> bool { self.dirty || self.alarm_pending() }
    // Called only after the shell has obtained the user\'s discard/save decision.
    pub fn new_project(&mut self) {
        if self.busy { return; }
        self.dirty = false;
        self.project = Project::new();
        if let Some(c) = self.characters.iter().find(|c| c.name == "ずんだもん").or_else(|| self.characters.first()) { self.project.synthesis_defaults.style_id = default_style_id(&c.styles); }
        self.alarm_draft = None;
        self.project_path.clear();
        self.saved_path = None;
        self.saved_bytes = None;
        self.reset_voice();
        self.status = "新規プロジェクト".into();
    }
    pub fn save_project(&mut self, path: PathBuf, save_as: bool) -> Option<Effect> {
        self.sync_voice_text();
        if self.busy { return None; }
        if self.alarm_pending() { self.apply_alarm(); if self.alarm_pending() { return None; } }
        if let Err(e) = self.project.validate() { self.status = format!("保存できません: {e}"); return None; }
        let expected = if !save_as && self.saved_path.as_ref() == Some(&path) { self.saved_bytes.clone() } else { None };
        self.busy = true;
        Some(Effect::SaveProject { project: self.project.clone(), path, expected })
    }
    pub fn open_project(&mut self, path: PathBuf) -> Option<Effect> {
        if self.busy { return None; }
        self.busy = true;
        Some(Effect::OpenProject { path })
    }
    pub fn project_opened(&mut self, project: Project, path: PathBuf, bytes: Vec<u8>) {
        self.project_path = path.display().to_string();
        self.saved_path = Some(path);
        self.saved_bytes = Some(bytes);
        self.project = project;
        self.project.alarms.sort_by(|a,b| a.time.cmp(&b.time).then(a.id.cmp(&b.id)));
        self.alarm_draft = None;
        self.busy = false;
        self.dirty = false;
        self.reset_voice();
        if let Some(id) = self.project.voices.first().map(|v| v.id) { self.select_voice(id); }
        self.status = "プロジェクトを開きました".into();
    }
    pub fn export_project(&mut self, directory: PathBuf) -> Option<Effect> {
        self.sync_voice_text();
        if self.busy || self.project.voices.is_empty() { return None; }
        if self.alarm_pending() { self.status = "先にアラーム編集を反映してください".into(); return None; }
        let engine = self.engine.clone()?;
        if self.project.voices.iter().any(|v| !self.characters.iter().any(|c| c.styles.iter().any(|s| s.id == v.settings(self.project.synthesis_defaults).style_id))) {
            self.status = "利用できないスタイルが含まれています".into(); return None;
        }
        if let Err(e) = self.project.validate() { self.status = e.to_string(); return None; }
        let control = Arc::new(crate::project::ExportControl::default());
        self.export_control = Some(control.clone());
        self.export_completed = 0;
        self.busy = true;
        self.status = "一括合成中…".into();
        Some(Effect::Export { engine, project: self.project.clone(), directory, control })
    }

    pub fn engine(&self) -> Option<Arc<SynthEngine>> { self.engine.clone() }
    pub fn ready(&self) -> bool {
        self.engine.is_some()
    }

    pub fn current_styles(&self) -> &[StyleInfo] {
        self.characters.iter()
            .find(|c| c.name == self.selected_character)
            .map(|c| c.styles.as_slice())
            .unwrap_or(&[])
    }

    pub fn can_speak(&self) -> bool {
        self.ready() && !self.busy && self.selected_voice.is_some() && !self.text.trim().is_empty() && self.current_styles().iter().any(|s| s.id == self.selected_style)
    }

    pub fn can_save(&self) -> bool {
        self.ready() && !self.busy && self.last_wav.is_some()
    }

    pub fn on_engine_ready(&mut self, engine: Arc<SynthEngine>) {
        self.characters = engine.characters.clone();
        let initial = self.characters.iter()
            .find(|c| c.name == "ずんだもん")
            .or_else(|| self.characters.first());
        if self.saved_path.is_none() && !self.dirty && self.project.voices.is_empty() { if let Some(character) = initial {
            self.selected_character = character.name.clone();
            self.project.synthesis_defaults.style_id = default_style_id(&character.styles);
        } }
        self.sync_style();
        self.engine = Some(engine);
        // Preserve project restore/edit status; engine progress is displayed separately.
    }

    pub fn on_engine_failed(&mut self, err: String) {
        // Project editing remains available; the shell displays this error separately.
        let _ = err;
    }

    pub fn on_speak_done(&mut self, wav: Vec<u8>) {
        self.busy = false;
        self.last_wav = Some(Arc::new(wav));
        self.status = "再生しました（WAV保存できます）".to_string();
    }

    pub fn on_playback_failed(&mut self, wav: Vec<u8>, err: String) {
        self.busy = false;
        self.last_wav = Some(Arc::new(wav));
        self.status = format!("再生失敗（WAV保存は可能）: {err}");
    }

    pub fn on_speak_failed(&mut self, err: String) {
        self.busy = false;
        self.status = format!("合成失敗: {err}");
    }

    pub fn on_saved(&mut self, path: String) {
        self.busy = false;
        self.status = format!("保存しました: {path}");
    }

    pub fn on_save_failed(&mut self, err: String) {
        self.busy = false;
        self.status = format!("保存失敗: {err}");
    }

    pub fn on_text_changed(&mut self, text: String) {
        if self.busy || self.selected_voice.is_none() { return; }
        if self.text != text { self.last_wav = None; }
        self.text = text;
        self.sync_voice_text();
    }

    pub fn on_character_selected(&mut self, name: &str) {
        if self.selected_character == name { return; }
        if let Some(character) = self.characters.iter().find(|c| c.name == name) {
            self.set_voice_style(Some(default_style_id(&character.styles)), false);
        }
    }
    pub fn on_style_selected(&mut self, id: u32) {
        if self.selected_style != id && self.current_styles().iter().any(|s| s.id == id) { self.set_voice_style(Some(id), false); }
    }
    pub fn on_speed_changed(&mut self, value: Option<f64>) {
        if value.is_some() { self.set_parameter(Parameter::Speed, value, false); }
    }

    pub fn on_speak(&mut self) -> Option<Effect> {
        if !self.can_speak() {
            return None;
        }
        let engine = self.engine.clone()?;
        self.last_wav = None;
        self.busy = true;
        self.status = "合成中…".to_string();
        Some(Effect::SynthesizePlay {
            engine,
            text: self.text.clone(),
            settings: self.effective_settings(),
        })
    }

    pub fn on_save(&mut self) -> Option<Effect> {
        if self.busy {
            return None;
        }
        match self.last_wav.clone() {
            Some(wav) => {
                self.busy = true;
                self.status = "保存中…".to_string();
                Some(Effect::SaveWav { wav })
            }
            None => {
                self.status = "先に読み上げてください（保存できるWAVがまだありません）".to_string();
                None
            }
        }
    }
}

fn default_style_id(styles: &[StyleInfo]) -> u32 {
    styles.iter()
        .find(|s| s.name == "ノーマル")
        .or_else(|| styles.first())
        .map(|s| s.id)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing_and_selection_preserve_incomplete_voice() {
        let (mut vm, _) = ViewModel::new();
        vm.new_voice();
        let first = vm.selected_voice.unwrap();
        vm.on_text_changed("朝です".into());
        vm.new_voice();
        let second = vm.selected_voice.unwrap();
        vm.select_voice(first);
        assert_eq!(vm.text, "朝です");
        vm.select_voice(second);
        assert_eq!(vm.text, "");
        assert!(vm.has_unsaved_changes());
        assert!(vm.project.validate().is_err());
    }
    #[test]
    fn alarm_edit_not_blocked_by_unfinished_voice() {
        let (mut vm, _) = ViewModel::new();
        vm.new_voice();
        vm.new_alarm();
        vm.alarm_draft.as_mut().unwrap().name = "起床".into();
        vm.apply_alarm();
        assert_eq!(vm.project.alarms.len(), 1);
        assert!(vm.project.validate().is_err());
        vm.delete_voice();
        assert_eq!(vm.project.voices.len(), 1);
    }
    #[test]
    fn alarm_time_and_duplicate() {
        let (mut vm, _) = ViewModel::new();
        let id = Uuid::new_v4();
        vm.project.voices.push(Voice { id, name: "test".into(), text: "test".into(), style_id: 3, speed: 1.0, file_name: "test.wav".into(), overrides: None });
        vm.new_alarm();
        vm.alarm_draft.as_mut().unwrap().name = "test".into();
        vm.set_alarm_time_part(true, Some(22.0));
        vm.set_alarm_time_part(false, Some(5.0));
        vm.change_day(7, DayChoice::Off);
        vm.apply_alarm();
        assert_eq!(vm.project.alarms[0].time, "22:05");
        let original = vm.project.alarms[0].clone();
        vm.duplicate_alarm();
        assert_eq!(vm.project.alarms.len(), 2);
        let copy = vm.alarm_draft.as_ref().unwrap();
        assert_ne!(copy.id, original.id);
        assert_eq!(copy.weekdays, original.weekdays);
        assert_eq!(copy.voice_id, original.voice_id);
    }
    #[test]
    fn common_and_individual_settings() {
        let (mut vm, _) = ViewModel::new();
        vm.set_parameter(Parameter::Speed, Some(1.5), true);
        assert_eq!(vm.effective_settings().speed, 1.5);
        vm.set_parameter(Parameter::Speed, Some(0.8), false);
        vm.set_parameter(Parameter::Speed, Some(1.8), true);
        assert_eq!(vm.effective_settings().speed, 0.8);
        vm.set_parameter(Parameter::Speed, None, false);
        assert_eq!(vm.effective_settings().speed, 1.8);
        vm.last_wav = Some(Arc::new(vec![1]));
        vm.set_parameter(Parameter::Pitch, Some(-0.1), false);
        assert!(vm.last_wav.is_none());
    }
    #[test]
    fn background_effect_is_send() {
        fn assert_send<T: Send>() {}
        assert_send::<Effect>();
    }

    #[test]
    fn initial_state_and_speed_limits() {
        let (mut vm, effect) = ViewModel::new();
        assert!(matches!(effect, Effect::LoadEngine));
        assert!(!vm.can_speak());
        assert!(!vm.can_save());
        assert!(vm.on_speak().is_none());
        vm.on_speed_changed(Some(9.0));
        assert_eq!(vm.speed, 2.0);
        vm.on_speed_changed(Some(-1.0));
        assert_eq!(vm.speed, 0.5);
        vm.on_speed_changed(Some(f64::NAN));
        assert_eq!(vm.speed, 0.5);
    }

    #[test]
    fn default_style_and_invalid_selection() {
        let (mut vm, _) = ViewModel::new();
        vm.characters = vec![CharacterInfo {
            name: "ずんだもん".into(),
            styles: vec![StyleInfo { name: "あまあま".into(), id: 1 },
                         StyleInfo { name: "ノーマル".into(), id: 3 }],
        }];
        vm.on_character_selected("ずんだもん");
        assert_eq!(vm.selected_style, 3);
        vm.on_style_selected(999);
        assert_eq!(vm.selected_style, 3);
        vm.on_style_selected(1);
        assert_eq!(vm.selected_style, 1);
        // A repeated selection notification must not reset the user's style.
        vm.on_character_selected("ずんだもん");
        assert_eq!(vm.selected_style, 1);
    }

    #[test]
    fn playback_error_keeps_wav() {
        let (mut vm, _) = ViewModel::new();
        vm.busy = true;
        vm.on_playback_failed(vec![1, 2, 3], "no device".into());
        assert!(!vm.busy);
        assert_eq!(vm.last_wav.as_deref().unwrap().as_slice(), &[1, 2, 3]);
    }
}
