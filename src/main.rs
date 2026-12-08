#![cfg_attr(not(test), windows_subsystem = "windows")]

mod engine;
mod playback;
use voice_clock_pack as project;
mod preferences;
mod close_guard;
mod viewmodel;

use std::{sync::Arc, path::PathBuf};
use windows_pickers::{OpenFilePicker, SaveFilePicker, FolderPicker};
use windows_reactor::*;
use engine::SynthEngine;
use viewmodel::{Effect, ViewModel, Parameter};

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
    ShowDefaults(bool),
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
    ExportProject,
    ExportTick(Arc<project::ExportControl>),
    CancelExport,
    ExportFinished(Result<PathBuf, String>),
    ProjectSaved(std::path::PathBuf, Vec<u8>),
    ProjectOpened(project::Project, std::path::PathBuf, Vec<u8>),
    ShowSchedule(bool),
    AlarmSelected(Option<uuid::Uuid>),
    NewAlarm,
    ApplyAlarm,
    DeleteAlarm,
    CancelAlarm,
    AlarmName(String),
    AlarmTimePart(bool, Option<f64>),
    DuplicateAlarm,
    AlarmVoice(Option<uuid::Uuid>),
    AlarmEnabled(bool),
    AlarmRepeat(bool),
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
            ProjectAction::New => self.vm.new_project(),
            ProjectAction::Open(path) => {
                if let Some(e) = self.vm.open_project(path) { run_effect(context, e, self.engine_progress.clone()); }
            }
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
        Effect::SynthesizePlay { engine, text, settings } => {
            _ = context.spawn_background(move |_| {
                match engine.synthesize_with_progress(&text, settings, |s| set_progress(&progress, s)) {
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
                Message::ExportFinished(project::export_controlled(&project, &directory, |v| engine.synthesize_with_progress(&v.text, v.settings(project.synthesis_defaults), |s| set_progress(&progress, s)), &credits, &control).map_err(|e| format!("{e:#}")) )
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

fn export_progress(vm: &ViewModel, context: &mut ViewContext<VoiceApp>) -> View {
    if let Some(control) = &vm.export_control {
        StackPanel::new().spacing(6.0).children((
            TextBlock::new().text(format!("生成済み: {} / {}", vm.export_completed, vm.project.voices.len())),
            Button::new().is_enabled(!control.cancelled()).on_click(context.message(Message::CancelExport)).content("一括生成をキャンセル"),
        )).into()
    } else { TextBlock::new().text("").into() }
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
        Self { vm, after_save: None, close_state, engine_progress, engine_preparing: true, restore_pending: true, prewarm_started: false, synthesis_active: false, tick_pending: true, synthesis_progress: Arc::new(std::sync::Mutex::new(String::new())) }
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
            Message::ShowDefaults(v) => self.vm.defaults_view = v,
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
            Message::Saved(path) => self.vm.on_saved(path),
            Message::SaveFailed(err) => { self.after_save = None; self.vm.on_save_failed(err); },
            Message::VoiceSelected(Some(id)) => self.vm.select_voice(id),
            Message::VoiceSelected(None) => {},
            Message::VoiceName(v) => { if !self.vm.busy && self.vm.selected_voice.is_some() { self.vm.voice_name = v; self.vm.sync_voice_text(); } },
            Message::FileName(v) => { if !self.vm.busy && self.vm.selected_voice.is_some() { self.vm.file_name = v; self.vm.sync_voice_text(); } },
            Message::ProjectName(v) => { if self.vm.project.name != v { self.vm.project.name = v; self.vm.dirty = true; } },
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
            Message::ExportProject => {
                if !self.vm.busy {
                    self.vm.busy = true;
                    if !FolderPicker::new().title("一括生成の出力先").request(context, |r| Message::FolderPicked(r.map_err(|e| e.to_string()))) {
                        self.vm.busy = false;
                        self.vm.status = "フォルダ選択を開始できません".into();
                    }
                }
            },
            Message::FolderPicked(result) => {
                self.vm.busy = false;
                match result {
                    Ok(Some(dir)) => {
                        if let Some(e) = self.vm.export_project(dir) {
                            self.start_synthesis();
                            run_effect(context, e, self.synthesis_progress.clone());
                            if let Some(control) = self.vm.export_control.clone() { export_tick(context, control); }
                        }
                    },
                    Ok(None) => {},
                    Err(e) => self.vm.status = format!("フォルダ選択失敗: {e}"),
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
                match result {
                    Ok(path) => self.vm.on_saved(path.display().to_string()),
                    Err(e) => self.vm.on_save_failed(e),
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
                if let Err(e) = preferences::remember(&path) { self.vm.status.push_str(&format!("（復元情報保存失敗: {e}）")); }
            },
            Message::ShowSchedule(v) => self.vm.schedule_view = v,
            Message::AlarmSelected(Some(id)) => self.vm.select_alarm(id),
            Message::AlarmSelected(None) => {},
            Message::NewAlarm => self.vm.new_alarm(),
            Message::ApplyAlarm => self.vm.apply_alarm(),
            Message::DeleteAlarm => self.vm.delete_alarm(),
            Message::CancelAlarm => self.vm.alarm_draft = None,
            Message::AlarmName(v) => { if let Some(a) = &mut self.vm.alarm_draft { a.name = v; } },
            Message::AlarmTimePart(hour, v) => self.vm.set_alarm_time_part(hour, v),
            Message::DuplicateAlarm => self.vm.duplicate_alarm(),
            Message::AlarmVoice(Some(v)) => { if let Some(a) = &mut self.vm.alarm_draft { a.voice_id = v; } },
            Message::AlarmVoice(None) => {},
            Message::AlarmEnabled(v) => { if let Some(a) = &mut self.vm.alarm_draft { a.enabled = v; } },
            Message::AlarmRepeat(v) => { if let Some(a) = &mut self.vm.alarm_draft { a.playback_mode = if v { project::PlaybackMode::RepeatUntilStopped } else { project::PlaybackMode::Once }; } },
            Message::AlarmVolume(v) => { if let (Some(a), Some(v)) = (&mut self.vm.alarm_draft, v.filter(|v| v.is_finite())) { a.volume = v.clamp(0.0, 100.0).round() as u8; } },
            Message::AlarmDay(day, choice) => self.vm.change_day(day, choice),
            Message::PreviewDay(day) => {
                if let Some(Effect::SynthesizePlay { engine, text, settings }) = self.vm.preview_alarm(day) {
                    self.start_synthesis();
                    let progress = self.synthesis_progress.clone();
                    _ = context.spawn_background(move |_| match engine.synthesize_with_progress(&text, settings, |s| set_progress(&progress, s)).and_then(|wav| { set_progress(&progress, "再生中…".into()); playback::play_wav(wav) }) {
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
        context.window_visuals(WindowVisuals::new().client_size(960.0, 820.0));
        let vm = &self.vm;
        let interactive = !vm.busy;
        let editing = interactive && vm.selected_voice.is_some();
        let progress = if self.synthesis_active { &self.synthesis_progress } else { &self.engine_progress }.lock().map(|s| s.clone()).unwrap_or_default();
        if vm.schedule_view { return schedule_view(vm, context, &progress); }
        if vm.defaults_view { return defaults_view(vm, context, &progress); }
        let character_names: Vec<String> = vm.characters.iter()
            .map(|character| character.name.clone()).collect();
        let character_index = character_names.iter()
            .position(|name| name == &vm.selected_character);
        let style_names: Vec<String> = vm.current_styles().iter()
            .map(|style| style.name.clone()).collect();
        let style_ids: Vec<u32> = vm.current_styles().iter()
            .map(|style| style.id).collect();
        let style_index = style_ids.iter().position(|id| *id == vm.selected_style);
        // The callbacks map the index in the rendered list to its stable domain value.
        // Ignore the temporary None notification when a ComboBox list is replaced.
        let character_values = character_names.clone();
        let content = Border::new()
            .padding(Thickness::uniform(16.0))
            .content(
                StackPanel::new()
                    .spacing(8.0)
                    .children((
                        TextBlock::new().text(format!("Voice Clock Studio{}", if vm.has_unsaved_changes() { " *" } else { "" })).font_size(20.0),
                        TextBlock::new().text(vm.status.clone()).text_wrapping(TextWrapping::Wrap),
                TextBlock::new().text(progress.to_string()).text_wrapping(TextWrapping::Wrap),
                export_progress(vm, context),
                        StackPanel::new().orientation(Orientation::Horizontal).spacing(8.0).children((
                            Button::new().is_enabled(false).content("音声素材"),
                            Button::new().is_enabled(!vm.busy).on_click(context.message(Message::ShowSchedule(true))).content("スケジュール"),
                            Button::new().is_enabled(interactive).on_click(context.message(Message::ShowDefaults(true))).content("共通合成設定"),
                        )),
                        StackPanel::new().spacing(5.0).children((
                            TextBlock::new().text("プロジェクト"),
                            TextBox::new().text(vm.project.name.clone()).is_enabled(interactive).on_text_changed(context.callback(|v: std::rc::Rc<str>| Message::ProjectName(v.to_string()))),
                            TextBlock::new().text(if vm.project_path.is_empty() { "未保存のプロジェクト".to_string() } else { vm.project_path.clone() }).text_wrapping(TextWrapping::Wrap),
                            StackPanel::new().orientation(Orientation::Horizontal).spacing(8.0).children((
                                Button::new().is_enabled(interactive).on_click(context.message(Message::NewProject)).content("新規"),
                                Button::new().is_enabled(interactive).on_click(context.message(Message::OpenProject)).content("開く"),
                                Button::new().is_enabled(interactive).on_click(context.message(Message::SaveProject)).content("保存"),
                                Button::new().is_enabled(interactive).on_click(context.message(Message::SaveProjectAs)).content("名前を付けて保存"),
                            )),
                            TextBlock::new().text(format!("音声一覧（{}件）{}", vm.project.voices.len(), if vm.dirty { "・未保存" } else { "" })),
                            voice_list(vm, context),
                            StackPanel::new().orientation(Orientation::Horizontal).spacing(6.0).children((
                                Button::new().is_enabled(interactive).on_click(context.message(Message::NewVoice)).content("音声追加"),
                                Button::new().is_enabled(interactive && vm.selected_voice.is_some()).on_click(context.message(Message::DuplicateVoice)).content("複製"),
                                Button::new().is_enabled(interactive && vm.selected_voice.is_some()).on_click(context.message(Message::DeleteVoice)).content("削除"),
                                Button::new().is_enabled(interactive).on_click(context.message(Message::MoveVoice(-1))).content("↑"),
                                Button::new().is_enabled(interactive).on_click(context.message(Message::MoveVoice(1))).content("↓"),
                            )),
                            TextBlock::new().text("表示名・WAVファイル名"),
                            TextBox::new().text(vm.voice_name.clone()).placeholder_text("起床など").is_enabled(editing).on_text_changed(context.callback(|v: std::rc::Rc<str>| Message::VoiceName(v.to_string()))),
                            TextBox::new().text(vm.file_name.clone()).placeholder_text("wake_up.wav").is_enabled(editing).on_text_changed(context.callback(|v: std::rc::Rc<str>| Message::FileName(v.to_string()))),
                        )),
                        TextBlock::new().text("読ませたい文字"),
                        TextBox::new()
                            .text(vm.text.clone())
                            .placeholder_text("ここに入力した文字を読み上げます")
                            .accepts_return(true)
                            .text_wrapping(TextWrapping::Wrap)
                            .height(94.0)
                            .is_enabled(editing)
                            .on_text_changed(context.callback(|value: std::rc::Rc<str>| {
                                Message::TextChanged(value.to_string())
                            })),
                        TextBlock::new().text("キャラクター"),
                        ComboBox::new()
                            .items_source(character_names)
                            .selected_index(character_index)
                            .placeholder_text("キャラクターを選択")
                            .horizontal_alignment(HorizontalAlignment::Stretch)
                            .is_enabled(editing)
                            .on_selection_changed(context.callback(move |index: Option<usize>| {
                                Message::CharacterSelected(index.and_then(|i| character_values.get(i).cloned()))
                            })),
                        TextBlock::new().text("スタイル"),
                        ComboBox::new()
                            .items_source(style_names)
                            .selected_index(style_index)
                            .placeholder_text("スタイルを選択")
                            .horizontal_alignment(HorizontalAlignment::Stretch)
                            .is_enabled(editing)
                            .on_selection_changed(context.callback(move |index: Option<usize>| {
                                Message::StyleSelected(index.and_then(|i| style_ids.get(i).copied()))
                            })),
                        Button::new().is_enabled(editing && vm.overrides.style_id.is_some()).on_click(context.message(Message::SetVoiceStyle(None, false))).content("共通のキャラクター・スタイルに戻す"),
                        synthesis_parameters(vm, context, false),
                        StackPanel::new()
                            .orientation(Orientation::Horizontal)
                            .spacing(8.0)
                            .children((
                                Button::new()
                                    .is_enabled(vm.can_speak())
                                    .on_click(context.message(Message::Speak))
                                    .content("読み上げ"),
                                Button::new()
                                    .is_enabled(vm.can_save())
                                    .on_click(context.message(Message::Save))
                                    .content("WAV保存"),
                            )),
                        StackPanel::new().orientation(Orientation::Horizontal).spacing(8.0).children((
                            Button::new().is_enabled(interactive && vm.ready() && !vm.project.voices.is_empty()).on_click(context.message(Message::ExportProject)).content("WAV・Voice Clock Pack 一括出力"),
                        )),
                    )),
            );
        ScrollViewer::new()
            .vertical_scroll_bar_visibility(ScrollBarVisibility::Auto)
            .content(content)
            .into()
    }
}

fn voice_list(vm: &ViewModel, context: &mut ViewContext<VoiceApp>) -> View {
    let rows: Vec<KeyedView> = vm.project.voices.iter().map(|v| {
        let selected = Some(v.id) == vm.selected_voice;
        KeyedView::new(v.id.to_string(), Button::new().horizontal_alignment(HorizontalAlignment::Stretch)
            .is_enabled(!vm.busy && !selected)
            .on_click(context.message(Message::VoiceSelected(Some(v.id))))
            .content(format!("{}{} — {}", if selected { "▶ " } else { "" }, v.name, v.file_name)))
    }).collect();
    ScrollViewer::new().height(180.0).vertical_scroll_bar_visibility(ScrollBarVisibility::Auto)
        .content(StackPanel::new().spacing(4.0).keyed_children(rows)).into()
}

fn alarm_list(vm: &ViewModel, context: &mut ViewContext<VoiceApp>) -> View {
    let mut alarms: Vec<_> = vm.project.alarms.iter().collect();
    alarms.sort_by(|a,b| a.time.cmp(&b.time).then(a.id.cmp(&b.id)));
    let rows: Vec<KeyedView> = alarms.into_iter().map(|a| {
        let selected = vm.alarm_draft.as_ref().is_some_and(|d| d.id == a.id);
        let days: String = ["月","火","水","木","金","土","日"].iter().enumerate().filter(|(i,_)| a.weekdays.contains(&((*i+1) as u8))).map(|(_,s)| *s).collect::<Vec<_>>().join(" ");
        KeyedView::new(a.id.to_string(), Button::new().horizontal_alignment(HorizontalAlignment::Stretch)
            .is_enabled(!vm.busy && !selected && !vm.alarm_pending())
            .on_click(context.message(Message::AlarmSelected(Some(a.id))))
            .content(format!("{}{}  {}  [{}]{}", if selected { "▶ " } else { "" }, a.time, a.name, days, if a.enabled { "" } else { "（停止）" })))
    }).collect();
    ScrollViewer::new().height(180.0).vertical_scroll_bar_visibility(ScrollBarVisibility::Auto)
        .content(StackPanel::new().spacing(4.0).keyed_children(rows)).into()
}

fn alarm_time_editor(a: &project::Alarm, context: &mut ViewContext<VoiceApp>, active: bool) -> View {
    let (h,m) = a.time.split_once(':').unwrap_or(("06","30"));
    let h = h.parse::<usize>().unwrap_or(6).min(23);
    let m = m.parse::<usize>().unwrap_or(30).min(59);
    StackPanel::new().orientation(Orientation::Horizontal).spacing(8.0).children((
        ComboBox::new().items_source((0..24).map(|n| format!("{n:02}")).collect::<Vec<_>>()).selected_index(Some(h)).is_enabled(active)
            .on_selection_changed(context.callback(move |i: Option<usize>| Message::AlarmTimePart(true, i.filter(|v| *v != h).map(|v| v as f64)))),
        TextBlock::new().text("時"),
        ComboBox::new().items_source((0..60).map(|n| format!("{n:02}")).collect::<Vec<_>>()).selected_index(Some(m)).is_enabled(active)
            .on_selection_changed(context.callback(move |i: Option<usize>| Message::AlarmTimePart(false, i.filter(|v| *v != m).map(|v| v as f64)))),
        TextBlock::new().text("分"),
    )).into()
}

fn parameter_row(vm: &ViewModel, context: &mut ViewContext<VoiceApp>, p: Parameter, label: &str, common: bool) -> View {
    let active = !vm.busy && (common || vm.selected_voice.is_some());
    let settings = if common { vm.project.synthesis_defaults } else { vm.effective_settings() };
    let (lo, hi) = p.bounds();
    let inherited = !common && p.override_value(vm.overrides).is_none();
    StackPanel::new().orientation(Orientation::Horizontal).spacing(8.0).children((
        TextBlock::new().text(format!("{}{}", label, if inherited { "（共通）" } else { "" })),
        NumberBox::new().minimum(lo).maximum(hi).value(Some(p.get(settings))).is_enabled(active)
            .on_value_changed(context.callback(move |v: Option<f64>| match v { Some(x) if x != p.get(settings) => Message::SetParameter(p, Some(x), common), _ => Message::Noop })),
        Button::new().is_enabled(active && !common && !inherited).on_click(context.message(Message::SetParameter(p, None, false))).content("共通に戻す"),
    )).into()
}

fn synthesis_parameters(vm: &ViewModel, context: &mut ViewContext<VoiceApp>, common: bool) -> View {
    StackPanel::new().spacing(6.0).children((
        parameter_row(vm, context, Parameter::Speed, "話速", common),
        parameter_row(vm, context, Parameter::Pitch, "音高", common),
        parameter_row(vm, context, Parameter::Intonation, "抑揚", common),
        parameter_row(vm, context, Parameter::Volume, "合成音量", common),
        parameter_row(vm, context, Parameter::PreSilence, "発話前無音（秒）", common),
        parameter_row(vm, context, Parameter::PostSilence, "発話後無音（秒）", common),
    )).into()
}

fn defaults_view(vm: &ViewModel, context: &mut ViewContext<VoiceApp>, progress: &str) -> View {
    let active = !vm.busy;
    let ids: Vec<u32> = vm.characters.iter().flat_map(|c| c.styles.iter().map(|s| s.id)).collect();
    let labels: Vec<String> = vm.characters.iter().flat_map(|c| c.styles.iter().map(move |s| format!("{} — {}", c.name, s.name))).collect();
    let selected = ids.iter().position(|id| *id == vm.project.synthesis_defaults.style_id);
    ScrollViewer::new().vertical_scroll_bar_visibility(ScrollBarVisibility::Auto).content(
        Border::new().padding(Thickness::uniform(16.0)).content(
            StackPanel::new().spacing(8.0).children((
                TextBlock::new().text("プロジェクト共通合成設定").font_size(20.0),
                TextBlock::new().text("個別上書きのない音声に適用されます。"),
                TextBlock::new().text(progress.to_string()).text_wrapping(TextWrapping::Wrap),
                Button::new().is_enabled(!vm.busy).on_click(context.message(Message::ShowDefaults(false))).content("音声素材へ戻る"),
                ComboBox::new().items_source(labels).selected_index(selected).is_enabled(active).on_selection_changed(context.callback(move |i: Option<usize>| Message::SetVoiceStyle(i.and_then(|i| ids.get(i).copied()), true))),
                synthesis_parameters(vm, context, true),
            ))
        )
    ).into()
}

fn day_row(vm: &ViewModel, context: &mut ViewContext<VoiceApp>, day: u8, label: &str) -> View {
    use project::DayChoice;
    let Some(a) = &vm.alarm_draft else { return TextBlock::new().text("").into(); };
    let mut choices = vec![DayChoice::Off, DayChoice::Default];
    let mut labels = vec!["鳴らさない".to_string(), "基本音声".to_string()];
    for v in &vm.project.voices { choices.push(DayChoice::Voice(v.id)); labels.push(v.name.clone()); }
    let index = choices.iter().position(|c| *c == a.day_choice(day));
    StackPanel::new().orientation(Orientation::Horizontal).spacing(8.0).children((
        TextBlock::new().text(label.to_string()),
        ComboBox::new().items_source(labels).selected_index(index).is_enabled(!vm.busy)
            .on_selection_changed(context.callback(move |i: Option<usize>| {
                match i.and_then(|i| choices.get(i).copied()) {
                    Some(c) => Message::AlarmDay(day, c),
                    None => Message::AlarmSelected(None),
                }
            })),
        Button::new().is_enabled(vm.ready() && !vm.busy && a.effective_voice(day).is_some()).on_click(context.message(Message::PreviewDay(day))).content("試聴"),
    )).into()
}

fn schedule_view(vm: &ViewModel, context: &mut ViewContext<VoiceApp>, progress: &str) -> View {
    let active = !vm.busy;
    let ids: Vec<_> = vm.project.alarms.iter().map(|a| a.id).collect();
    let selected = ids.iter().position(|id| vm.alarm_draft.as_ref().is_some_and(|a| a.id == *id));
    let editor: View = if let Some(a) = &vm.alarm_draft {
        let voice_ids: Vec<_> = vm.project.voices.iter().map(|v| v.id).collect();
        let voice_labels: Vec<String> = vm.project.voices.iter().map(|v| v.name.clone()).collect();
        let voice_index = voice_ids.iter().position(|id| *id == a.voice_id);
        StackPanel::new().spacing(8.0).children((
            TextBlock::new().text("アラーム名・時刻 (HH:mm)"),
            TextBox::new().text(a.name.clone()).is_enabled(active).on_text_changed(context.callback(|v: std::rc::Rc<str>| Message::AlarmName(v.to_string()))),
            alarm_time_editor(a, context, active),
            TextBlock::new().text("基本音声"),
            ComboBox::new().items_source(voice_labels).selected_index(voice_index).is_enabled(active).on_selection_changed(context.callback(move |i: Option<usize>| Message::AlarmVoice(i.and_then(|i| voice_ids.get(i).copied())))),
            StackPanel::new().orientation(Orientation::Horizontal).spacing(8.0).children((
                Button::new().is_enabled(active).on_click(context.message(Message::AlarmEnabled(!a.enabled))).content(if a.enabled { "有効（クリックで停止）" } else { "停止中（クリックで有効）" }),
                Button::new().is_enabled(active).on_click(context.message(Message::AlarmRepeat(a.playback_mode == project::PlaybackMode::Once))).content(if a.playback_mode == project::PlaybackMode::Once { "一回再生" } else { "繰り返し再生" }),
            )),
            TextBlock::new().text("再生音量（%）"),
            NumberBox::new().minimum(0.0).maximum(100.0).value(Some(a.volume as f64)).is_enabled(active).on_value_changed(context.callback(Message::AlarmVolume)),
            StackPanel::new().spacing(6.0).children((
                    day_row(vm, context, 1, "月曜日"),
                    day_row(vm, context, 2, "火曜日"),
                    day_row(vm, context, 3, "水曜日"),
                    day_row(vm, context, 4, "木曜日"),
                    day_row(vm, context, 5, "金曜日"),
                    day_row(vm, context, 6, "土曜日"),
                    day_row(vm, context, 7, "日曜日"),
            )),
            StackPanel::new().orientation(Orientation::Horizontal).spacing(8.0).children((
                Button::new().is_enabled(active).on_click(context.message(Message::ApplyAlarm)).content("アラームに反映"),
                Button::new().is_enabled(active).on_click(context.message(Message::CancelAlarm)).content("取消"),
                Button::new().is_enabled(active && selected.is_some()).on_click(context.message(Message::DeleteAlarm)).content("削除"),
            )),
        )).into()
    } else { TextBlock::new().text("アラームを追加・選択してください").into() };
    ScrollViewer::new().vertical_scroll_bar_visibility(ScrollBarVisibility::Auto).content(
        Border::new().padding(Thickness::uniform(16.0)).content(
            StackPanel::new().spacing(8.0).children((
                TextBlock::new().text(format!("Voice Clock Studio — スケジュール{}", if vm.has_unsaved_changes() { " *" } else { "" })).font_size(20.0),
                TextBlock::new().text(vm.status.clone()).text_wrapping(TextWrapping::Wrap),
                TextBlock::new().text(progress.to_string()).text_wrapping(TextWrapping::Wrap),
                export_progress(vm, context),
                StackPanel::new().orientation(Orientation::Horizontal).spacing(8.0).children((
                    Button::new().is_enabled(active).on_click(context.message(Message::ShowSchedule(false))).content("音声素材"),
                    Button::new().is_enabled(false).content("スケジュール"),
                    Button::new().is_enabled(active).on_click(context.message(Message::SaveProject)).content("保存"),
                )),
                TextBlock::new().text(format!("{}件のアラーム", ids.len())),
                alarm_list(vm, context),
                StackPanel::new().orientation(Orientation::Horizontal).spacing(8.0).children((
                    Button::new().is_enabled(active && !vm.project.voices.is_empty() && !vm.alarm_pending()).on_click(context.message(Message::NewAlarm)).content("アラーム追加"),
                    Button::new().is_enabled(active && selected.is_some() && !vm.alarm_pending()).on_click(context.message(Message::DuplicateAlarm)).content("複製"),
                )),
                editor,
                Button::new().is_enabled(vm.ready() && active && !vm.project.voices.is_empty() && !vm.alarm_pending()).on_click(context.message(Message::ExportProject)).content("Voice Clock Pack 一括出力"),
            ))
        )
    ).into()
}

fn main() {
    windows_reactor::App::run_component::<VoiceApp>(()).unwrap();
}
