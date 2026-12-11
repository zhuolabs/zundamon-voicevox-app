#![cfg_attr(not(test), windows_subsystem = "windows")]

mod chime;
mod engine;
mod playback;
use voice_clock_pack as project;
mod preferences;
mod close_guard;
mod viewmodel;
mod ui;

use std::{sync::Arc, path::PathBuf};
use windows_pickers::{OpenFilePicker, SaveFilePicker, FolderPicker};
use windows_reactor::*;
use engine::SynthEngine;
use viewmodel::{Effect, ViewModel, Parameter};
use ui::Page;

#[derive(Clone)]
enum Message {
    CloseGuardInstalled(bool),
    Noop,
    EngineReady(Arc<SynthEngine>),
    StartupRestored(Result<Option<(project::Project, PathBuf, Vec<u8>)>, String>),
    EngineTick,
    PrewarmDone(Result<(), String>),
    EngineFailed(String),
    TextChanged(String),
    CharacterSelected(Option<String>),
    StyleSelected(Option<u32>),
    SpeedChanged(Option<f64>),
    SetParameter(Parameter, Option<f64>, bool),
    SetVoiceStyle(Option<u32>, bool),
    SetVoiceChime(bool),
    Navigate(Page),
    NavigationModeChanged(NavigationViewDisplayMode),
    EditInvalidAlarm,
    Speak,
    SpeakDone(Vec<u8>),
    SpeakFailed(String),
    PlaybackFailed(Vec<u8>, String),
    Save,
    Saved(String),
    SaveFailed(String),
    VoiceSelected(Option<uuid::Uuid>),
    VoiceName(String),
    FileName(String),
    ProjectName(String),
    NewVoice,
    ApplyVoice,
    DuplicateVoice,
    DeleteVoice,
    MoveVoice(isize),
    NewProject,
    SaveProject,
    SaveProjectAs,
    OpenProject,
    OpenPicked(Result<Option<PathBuf>, String>),
    SavePicked(Result<Option<PathBuf>, String>, bool, Option<ProjectAction>),
    FolderPicked(Result<Option<PathBuf>, String>),
    ConfirmAction(ProjectAction, i32),
    ChooseExportDirectory,
    ExportProject,
    ExportTick(Arc<project::ExportControl>),
    CancelExport,
    ExportFinished(Result<PathBuf, String>),
    ProjectSaved(std::path::PathBuf, Vec<u8>),
    ProjectOpened(project::Project, std::path::PathBuf, Vec<u8>),
    AlarmSelected(Option<uuid::Uuid>),
    NewAlarm,
    DeleteAlarm,
    AlarmName(String),
    AlarmTimePart(bool, Option<usize>),
    DuplicateAlarm,
    AlarmVoice(Option<uuid::Uuid>),
    AlarmEnabled(bool),
    AlarmRepeat(project::PlaybackMode),
    AlarmVolume(Option<f64>),
    AlarmDay(u8, project::DayChoice),
    PreviewDay(u8),
    PreviewDone,
    PreviewFailed(String),
}

#[derive(Clone)]
enum ProjectAction { New, Open(PathBuf) }

struct VoiceApp {
    vm: ViewModel,
    page: Page,
    navigation_mode: NavigationViewDisplayMode,
    export_directory: Option<PathBuf>,
    exported_pack: Option<PathBuf>,
    after_save: Option<ProjectAction>,
    close_state: Arc<close_guard::CloseState>,
    engine_progress: Arc<std::sync::Mutex<String>>,
    engine_preparing: bool,
    synthesis_active: bool,
    tick_pending: bool,
    synthesis_progress: Arc<std::sync::Mutex<String>>,
    restore_pending: bool,
    prewarm_started: bool,
}

impl VoiceApp {
    fn ensure_tick(&mut self, context: &ComponentContext<Self>) {
        if !self.tick_pending && (self.engine_preparing || self.synthesis_active) {
            self.tick_pending = true;
            engine_tick(context);
        }
    }
    fn start_synthesis(&mut self) {
        self.synthesis_active = true;
        set_progress(&self.synthesis_progress, "音声合成の準備中…".into());
    }
    fn try_prewarm(&mut self, context: &ComponentContext<Self>) {
        if self.restore_pending || self.prewarm_started { return; }
        let Some(engine) = self.vm.engine() else { return; };
        self.prewarm_started = true;
        let mut styles: Vec<_> = self.vm.project.voices.iter().map(|v| v.settings(self.vm.project.synthesis_defaults).style_id).collect();
        if styles.is_empty() { styles.push(self.vm.project.synthesis_defaults.style_id); }
        let progress = self.engine_progress.clone();
        _ = context.spawn_background(move |_| Message::PrewarmDone(engine.prewarm(&styles, |s| set_progress(&progress, s)).map_err(|e| format!("{e:#}"))));
    }
    fn perform_action(&mut self, action: ProjectAction, context: &ComponentContext<Self>) {
        match action {
            ProjectAction::New => {
                self.vm.new_project();
                self.project_changed();
            },
            ProjectAction::Open(path) => {
                if let Some(e) = self.vm.open_project(path) { run_effect(context, e, self.engine_progress.clone()); }
            }
        }
    }
    fn project_changed(&mut self) {
        self.page = Page::Overview;
        self.export_directory = None;
        self.exported_pack = None;
    }

    fn edit_invalid_alarm(&mut self) {
        if let Some(id) = self.vm.invalid_alarm().map(|(alarm, _)| alarm.id) {
            self.vm.select_alarm(id);
            self.page = Page::Schedule;
        }
    }

    fn request_action(&mut self, action: ProjectAction, context: &ComponentContext<Self>) {
        if self.vm.busy { return; }
        if !self.vm.has_unsaved_changes() { self.perform_action(action, context); return; }
        self.vm.busy = true;
        if !context.run_window(move |window| Message::ConfirmAction(action, close_guard::confirm_save(window.as_raw()))) {
            self.vm.busy = false;
            self.vm.status = "確認ダイアログを表示できません".into();
        }
    }
    fn request_save(&mut self, save_as: bool, next: Option<ProjectAction>, context: &ComponentContext<Self>) {
        if self.vm.busy { return; }
        if !self.vm.validate_for("保存") {
            self.edit_invalid_alarm();
            return;
        }
        if !save_as {
            if let Some(path) = self.vm.saved_path.clone() {
                self.begin_save(path, false, next, context);
                return;
            }
        }
        self.vm.busy = true;
        if !SaveFilePicker::new().title("プロジェクトを保存").filter_extensions("Voice Clock project", ["json"])
            .suggested_name("project.voiceproject.json").default_extension("json")
            .request(context, move |result| Message::SavePicked(result.map_err(|e| e.to_string()), save_as, next)) {
            self.vm.busy = false;
            self.vm.status = "保存ダイアログを表示できません".into();
        }
    }
    fn begin_save(&mut self, path: PathBuf, save_as: bool, next: Option<ProjectAction>, context: &ComponentContext<Self>) {
        if let Some(e) = self.vm.save_project(path, save_as) {
            self.after_save = next;
            run_effect(context, e, self.engine_progress.clone());
        }
    }

}

/// ViewModel の Effect を背景スレッドで実行し、結果を Message で戻す。
fn run_effect(context: &ComponentContext<VoiceApp>, effect: Effect, progress: Arc<std::sync::Mutex<String>>) {
    match effect {
        Effect::LoadEngine => {
            _ = context.spawn_background(move |_| match SynthEngine::scan(|s| set_progress(&progress, s)) {
                Ok(engine) => Message::EngineReady(Arc::new(engine)),
                Err(err) => Message::EngineFailed(format!("{err:#}")),
            });
        }
        Effect::SynthesizePlay { engine, text, settings, play_chime } => {
            _ = context.spawn_background(move |_| {
                match engine.synthesize_with_progress(&text, settings, play_chime, |s| set_progress(&progress, s)) {
                    Ok(wav) => {
                        set_progress(&progress, "再生中…".into());
                        if let Err(err) = playback::play_wav(wav.clone()) {
                            return Message::PlaybackFailed(wav, format!("{err:#}"));
                        }
                        Message::SpeakDone(wav)
                    }
                    Err(err) => Message::SpeakFailed(format!("{err:#}")),
                }
            });
        }
        Effect::SaveProject { project, path, expected } => {
            _ = context.spawn_background(move |_| {
                let result = match expected {
                    Some(bytes) => project.save_existing(&path, &bytes),
                    None => project.save(&path),
                };
                match result {
                    Ok(bytes) => Message::ProjectSaved(path, bytes),
                    Err(e) => Message::SaveFailed(format!("{e:#}")),
                }
            });
        }
        Effect::OpenProject { path } => {
            _ = context.spawn_background(move |_| match std::fs::read(&path).map_err(anyhow::Error::from).and_then(|bytes| Ok((project::Project::decode(&bytes)?, bytes))) {
                Ok((p, bytes)) => Message::ProjectOpened(p, path, bytes),
                Err(e) => Message::SaveFailed(format!("{e:#}")),
            });
        }
        Effect::Export { engine, project, directory, control } => {
            _ = context.spawn_background(move |_| {
                let credits: Vec<String> = engine.characters.iter().filter(|c| c.styles.iter().any(|s| project.voices.iter().any(|v| v.settings(project.synthesis_defaults).style_id == s.id))).map(|c| format!("VOICEVOX:{}", c.name)).collect();
                Message::ExportFinished(project::export_controlled(&project, &directory, |v| engine.synthesize_with_progress(&v.text, v.settings(project.synthesis_defaults), v.play_chime, |s| set_progress(&progress, s)), &credits, &control).map_err(|e| format!("{e:#}")) )
            });
        }
        Effect::SaveWav { wav } => {
            _ = context.spawn_background(move |_| match engine::save_wav(&wav) {
                Ok(path) => Message::Saved(path.display().to_string()),
                Err(err) => Message::SaveFailed(format!("{err:#}")),
            });
        }
    }
}

fn set_progress(progress: &std::sync::Mutex<String>, value: String) {
    if let Ok(mut p) = progress.lock() { *p = value; }
}
fn engine_tick(context: &ComponentContext<VoiceApp>) {
    _ = context.spawn_background(|_| { std::thread::sleep(std::time::Duration::from_millis(200)); Message::EngineTick });
}
fn export_tick(context: &ComponentContext<VoiceApp>, control: Arc<project::ExportControl>) {
    _ = context.spawn_background(move |_| {
        std::thread::sleep(std::time::Duration::from_millis(200));
        Message::ExportTick(control)
    });
}

impl Component for VoiceApp {
    type Input = ();
    type Message = Message;

    fn create(_input: &(), context: &ComponentContext<Self>) -> Self {
        let (mut vm, effect) = ViewModel::new();
        vm.busy = true;
        let engine_progress = Arc::new(std::sync::Mutex::new("モデル情報を取得中…".into()));
        run_effect(context, effect, engine_progress.clone());
        _ = context.spawn_background(|_| Message::StartupRestored(preferences::restore().map_err(|e| format!("{e:#}"))));
        engine_tick(context);
        let close_state = Arc::new(close_guard::CloseState::default());
        close_state.update(false, true);
        let state = close_state.clone();
        context.run_window(move |window| Message::CloseGuardInstalled(close_guard::install(window.as_raw(), state)));
        Self { vm, page: Page::Overview, navigation_mode: NavigationViewDisplayMode::Expanded, export_directory: None, exported_pack: None, after_save: None, close_state, engine_progress, engine_preparing: true, restore_pending: true, prewarm_started: false, synthesis_active: false, tick_pending: true, synthesis_progress: Arc::new(std::sync::Mutex::new(String::new())) }
    }

    fn update(&mut self, message: Message, context: &ComponentContext<Self>) {
        match message {
            Message::Noop => {},
            Message::CloseGuardInstalled(ok) => {
                if !ok { self.vm.status = "終了時保護を初期化できません。閉じる前に保存してください".into(); }
            },
            Message::EngineReady(engine) => {
                self.vm.on_engine_ready(engine);
                self.try_prewarm(context);
            },
            Message::EngineFailed(err) => {
                self.engine_preparing = false;
                set_progress(&self.engine_progress, format!("モデル情報取得失敗: {err}"));
                self.vm.on_engine_failed(err);
            },
            Message::StartupRestored(result) => {
                self.restore_pending = false;
                self.vm.busy = false;
                match result {
                    Ok(Some((p,path,bytes))) => self.vm.project_opened(p,path,bytes),
                    Ok(None) => self.vm.status = "プロジェクト編集可能".into(),
                    Err(e) => self.vm.status = format!("前回のプロジェクトを復元できません: {e}"),
                }
                self.try_prewarm(context);
            },
            Message::EngineTick => { self.tick_pending = false; },
            Message::PrewarmDone(result) => {
                self.engine_preparing = false;
                set_progress(&self.engine_progress, match result {
                    Ok(()) => "音声エンジン準備完了".into(),
                    Err(e) => format!("先行ロード失敗（試聴時に再試行）: {e}"),
                });
            },
            Message::TextChanged(text) => self.vm.on_text_changed(text),
            Message::CharacterSelected(Some(name)) => self.vm.on_character_selected(&name),
            Message::StyleSelected(Some(id)) => self.vm.on_style_selected(id),
            Message::CharacterSelected(None) | Message::StyleSelected(None) => {},
            Message::SpeedChanged(value) => self.vm.on_speed_changed(value),
            Message::SetParameter(p, v, common) => self.vm.set_parameter(p, v, common),
            Message::SetVoiceStyle(v, common) => self.vm.set_voice_style(v, common),
            Message::SetVoiceChime(enabled) => self.vm.set_voice_chime(enabled),
            Message::Navigate(page) => self.page = page,
            Message::NavigationModeChanged(mode) => self.navigation_mode = mode,
            Message::EditInvalidAlarm => self.edit_invalid_alarm(),
            Message::Speak => {
                if let Some(effect) = self.vm.on_speak() {
                    self.start_synthesis();
                    run_effect(context, effect, self.synthesis_progress.clone());
                }
            }
            Message::SpeakDone(wav) => { self.synthesis_active = false; self.vm.on_speak_done(wav); },
            Message::SpeakFailed(err) => { self.synthesis_active = false; self.vm.on_speak_failed(err); },
            Message::PlaybackFailed(wav, err) => { self.synthesis_active = false; self.vm.on_playback_failed(wav, err); },
            Message::Save => {
                if let Some(effect) = self.vm.on_save() {
                    run_effect(context, effect, self.engine_progress.clone());
                }
            }
            Message::Saved(path) => {
                self.vm.busy = false;
                self.vm.status = format!("試聴音声をWAV保存しました  {path}");
            },
            Message::SaveFailed(err) => { self.after_save = None; self.vm.on_save_failed(err); },
            Message::VoiceSelected(Some(id)) => self.vm.select_voice(id),
            Message::VoiceSelected(None) => {},
            Message::VoiceName(v) => { if !self.vm.busy && self.vm.selected_voice.is_some() { self.vm.voice_name = v; self.vm.sync_voice_text(); } },
            Message::FileName(v) => { if !self.vm.busy && self.vm.selected_voice.is_some() { self.vm.file_name = v; self.vm.sync_voice_text(); } },
            Message::ProjectName(v) => { if !self.vm.busy && self.vm.project.name != v { self.vm.project.name = v; self.vm.dirty = true; } },
            Message::NewVoice => self.vm.new_voice(),
            Message::ApplyVoice => self.vm.apply_voice(false),
            Message::DuplicateVoice => self.vm.apply_voice(true),
            Message::DeleteVoice => self.vm.delete_voice(),
            Message::MoveVoice(d) => self.vm.move_voice(d),
            Message::NewProject => self.request_action(ProjectAction::New, context),
            Message::SaveProject => self.request_save(false, None, context),
            Message::SaveProjectAs => self.request_save(true, None, context),
            Message::OpenProject => {
                if !self.vm.busy {
                    self.vm.busy = true;
                    if !OpenFilePicker::new().title("プロジェクトを開く").filter_extensions("Voice Clock project", ["json"])
                        .request(context, |r| Message::OpenPicked(r.map_err(|e| e.to_string()))) {
                        self.vm.busy = false;
                        self.vm.status = "ファイル選択を開始できません".into();
                    }
                }
            },
            Message::OpenPicked(result) => {
                self.vm.busy = false;
                match result {
                    Ok(Some(path)) => self.request_action(ProjectAction::Open(path), context),
                    Ok(None) => {},
                    Err(e) => self.vm.status = format!("ファイル選択失敗: {e}"),
                }
            },
            Message::ConfirmAction(action, choice) => {
                self.vm.busy = false;
                match choice {
                    6 => self.request_save(false, Some(action), context),
                    7 => self.perform_action(action, context),
                    _ => {},
                }
            },
            Message::SavePicked(result, save_as, next) => {
                self.vm.busy = false;
                match result {
                    Ok(Some(path)) => self.begin_save(path, save_as, next, context),
                    Ok(None) => {},
                    Err(e) => self.vm.status = format!("保存先選択失敗: {e}"),
                }
            },
            Message::ChooseExportDirectory => {
                if !self.vm.busy {
                    self.vm.busy = true;
                    if !FolderPicker::new().title("Android用パックの出力先").request(context, |r| Message::FolderPicked(r.map_err(|e| e.to_string()))) {
                        self.vm.busy = false;
                        self.vm.status = "フォルダ選択を開始できません".into();
                    }
                }
            },
            Message::FolderPicked(result) => {
                self.vm.busy = false;
                match result {
                    Ok(Some(dir)) => self.export_directory = Some(dir),
                    Ok(None) => {},
                    Err(e) => self.vm.status = format!("フォルダ選択失敗: {e}"),
                }
            },
            Message::ExportProject => {
                if let Some(directory) = self.export_directory.clone() {
                    if let Some(effect) = self.vm.export_project(directory) {
                        self.exported_pack = None;
                        self.start_synthesis();
                        run_effect(context, effect, self.synthesis_progress.clone());
                        if let Some(control) = self.vm.export_control.clone() { export_tick(context, control); }
                    }
                }
            },
            Message::ExportTick(control) => {
                if self.vm.export_control.as_ref().is_some_and(|c| Arc::ptr_eq(c, &control)) {
                    self.vm.export_completed = control.completed();
                    export_tick(context, control);
                }
            },
            Message::CancelExport => {
                if let Some(control) = &self.vm.export_control {
                    control.cancel();
                    self.vm.status = "キャンセル待機中…".into();
                }
            },
            Message::ExportFinished(result) => {
                self.synthesis_active = false;
                self.vm.export_control = None;
                self.vm.busy = false;
                match result {
                    Ok(path) => {
                        self.vm.status = "Android用パックを書き出しました".into();
                        self.exported_pack = Some(path.join("schedule.voiceclock.zip"));
                    },
                    Err(e) => self.vm.status = format!("パックの書き出しを完了できませんでした  {e}"),
                }
            },
            Message::ProjectSaved(path, bytes) => {
                self.vm.project_path = path.display().to_string();
                self.vm.saved_path = Some(path.clone());
                self.vm.saved_bytes = Some(bytes);
                self.vm.dirty = false;
                self.vm.on_saved(path.display().to_string());
                if let Err(e) = preferences::remember(&path) { self.vm.status.push_str(&format!("（復元情報保存失敗: {e}）")); }
                if let Some(next) = self.after_save.take() { self.perform_action(next, context); }
            },
            Message::ProjectOpened(p, path, bytes) => {
                self.vm.project_opened(p, path.clone(), bytes);
                self.project_changed();
                if let Err(e) = preferences::remember(&path) { self.vm.status.push_str(&format!("（復元情報保存失敗: {e}）")); }
            },
            Message::AlarmSelected(Some(id)) => self.vm.select_alarm(id),
            Message::AlarmSelected(None) => {},
            Message::NewAlarm => self.vm.new_alarm(),
            Message::DeleteAlarm => self.vm.delete_alarm(),
            Message::AlarmName(name) => self.vm.edit_alarm(|alarm| alarm.name = name),
            Message::AlarmTimePart(hour, value) => self.vm.set_alarm_time_part(hour, value),
            Message::DuplicateAlarm => self.vm.duplicate_alarm(),
            Message::AlarmVoice(Some(id)) => self.vm.edit_alarm(|alarm| alarm.voice_id = id),
            Message::AlarmVoice(None) => {},
            Message::AlarmEnabled(enabled) => self.vm.edit_alarm(|alarm| alarm.enabled = enabled),
            Message::AlarmRepeat(mode) => self.vm.edit_alarm(|alarm| alarm.playback_mode = mode),
            Message::AlarmVolume(value) => {
                if let Some(value) = value.filter(|v| v.is_finite()) {
                    self.vm.edit_alarm(|alarm| alarm.volume = value.clamp(0.0, 100.0).round() as u8);
                }
            },
            Message::AlarmDay(day, choice) => self.vm.edit_alarm(|alarm| alarm.set_day(day, choice)),
            Message::PreviewDay(day) => {
                if let Some(Effect::SynthesizePlay { engine, text, settings, play_chime }) = self.vm.preview_alarm(day) {
                    self.start_synthesis();
                    let progress = self.synthesis_progress.clone();
                    _ = context.spawn_background(move |_| match engine.synthesize_with_progress(&text, settings, play_chime, |s| set_progress(&progress, s)).and_then(|wav| { set_progress(&progress, "再生中…".into()); playback::play_wav(wav) }) {
                        Ok(()) => Message::PreviewDone,
                        Err(e) => Message::PreviewFailed(format!("{e:#}")),
                    });
                }
            },
            Message::PreviewDone => { self.synthesis_active = false; self.vm.busy = false; self.vm.status = "試聴完了".into(); },
            Message::PreviewFailed(e) => { self.synthesis_active = false; self.vm.on_speak_failed(e); },
        }
        self.ensure_tick(context);
        self.close_state.update(self.vm.has_unsaved_changes(), self.vm.busy);
    }

    fn view(&self, _input: &(), context: &mut ViewContext<Self>) -> View {
        context.window_title("Voice Clock Studio");
        context.window_visuals(WindowVisuals::new().client_size(1100.0, 820.0));
        ui::studio(self, context)
    }
}

fn main() {
    windows_reactor::App::run_component::<VoiceApp>(()).unwrap();
}
