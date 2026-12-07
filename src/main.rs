#![cfg_attr(not(test), windows_subsystem = "windows")]

mod engine;
mod playback;
mod project;
mod viewmodel;

use std::sync::Arc;
use windows_reactor::*;
use engine::SynthEngine;
use viewmodel::{Effect, ViewModel};

#[derive(Clone)]
enum Message {
    EngineReady(Arc<SynthEngine>),
    EngineFailed(String),
    TextChanged(String),
    CharacterSelected(Option<String>),
    StyleSelected(Option<u32>),
    SpeedChanged(Option<f64>),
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
    ProjectPath(String),
    NewVoice,
    ApplyVoice,
    DuplicateVoice,
    DeleteVoice,
    MoveVoice(isize),
    NewProject,
    SaveProject,
    OpenProject,
    ExportProject,
    ProjectSaved(String),
    ProjectOpened(project::Project),
}

struct VoiceApp {
    vm: ViewModel,
}

/// ViewModel の Effect を背景スレッドで実行し、結果を Message で戻す。
fn run_effect(context: &ComponentContext<VoiceApp>, effect: Effect) {
    match effect {
        Effect::LoadEngine => {
            _ = context.spawn_background(|_| match SynthEngine::load() {
                Ok(engine) => Message::EngineReady(Arc::new(engine)),
                Err(err) => Message::EngineFailed(format!("{err:#}")),
            });
        }
        Effect::SynthesizePlay { engine, text, style_id, speed } => {
            _ = context.spawn_background(move |_| {
                match engine.synthesize(&text, style_id, speed) {
                    Ok(wav) => {
                        if let Err(err) = playback::play_wav(wav.clone()) {
                            return Message::PlaybackFailed(wav, format!("{err:#}"));
                        }
                        Message::SpeakDone(wav)
                    }
                    Err(err) => Message::SpeakFailed(format!("{err:#}")),
                }
            });
        }
        Effect::SaveProject { project, path } => {
            _ = context.spawn_background(move |_| match project.save(&path) {
                Ok(()) => Message::ProjectSaved(path.display().to_string()),
                Err(e) => Message::SaveFailed(format!("{e:#}")),
            });
        }
        Effect::OpenProject { path } => {
            _ = context.spawn_background(move |_| match project::Project::load(&path) {
                Ok(p) => Message::ProjectOpened(p),
                Err(e) => Message::SaveFailed(format!("{e:#}")),
            });
        }
        Effect::Export { engine, project, directory } => {
            _ = context.spawn_background(move |_| {
                let credits: Vec<String> = engine.characters.iter().filter(|c| c.styles.iter().any(|s| project.voices.iter().any(|v| v.style_id == s.id))).map(|c| format!("VOICEVOX:{}", c.name)).collect();
                match project::export(&project, &directory, |v| engine.synthesize(&v.text, v.style_id, v.speed), &credits) {
                    Ok(path) => Message::Saved(path.display().to_string()),
                    Err(e) => Message::SaveFailed(format!("{e:#}")),
                }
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

impl Component for VoiceApp {
    type Input = ();
    type Message = Message;

    fn create(_input: &(), context: &ComponentContext<Self>) -> Self {
        let (vm, effect) = ViewModel::new();
        run_effect(context, effect);
        Self { vm }
    }

    fn update(&mut self, message: Message, context: &ComponentContext<Self>) {
        match message {
            Message::EngineReady(engine) => self.vm.on_engine_ready(engine),
            Message::EngineFailed(err) => self.vm.on_engine_failed(err),
            Message::TextChanged(text) => self.vm.on_text_changed(text),
            Message::CharacterSelected(Some(name)) => self.vm.on_character_selected(&name),
            Message::StyleSelected(Some(id)) => self.vm.on_style_selected(id),
            Message::CharacterSelected(None) | Message::StyleSelected(None) => {},
            Message::SpeedChanged(value) => self.vm.on_speed_changed(value),
            Message::Speak => {
                if let Some(effect) = self.vm.on_speak() {
                    run_effect(context, effect);
                }
            }
            Message::SpeakDone(wav) => self.vm.on_speak_done(wav),
            Message::SpeakFailed(err) => self.vm.on_speak_failed(err),
            Message::PlaybackFailed(wav, err) => self.vm.on_playback_failed(wav, err),
            Message::Save => {
                if let Some(effect) = self.vm.on_save() {
                    run_effect(context, effect);
                }
            }
            Message::Saved(path) => self.vm.on_saved(path),
            Message::SaveFailed(err) => self.vm.on_save_failed(err),
            Message::VoiceSelected(Some(id)) => self.vm.select_voice(id),
            Message::VoiceSelected(None) => {},
            Message::VoiceName(v) => self.vm.voice_name = v,
            Message::FileName(v) => self.vm.file_name = v,
            Message::ProjectName(v) => { if self.vm.project.name != v { self.vm.project.name = v; self.vm.dirty = true; } },
            Message::ProjectPath(v) => self.vm.project_path = v,
            Message::NewVoice => self.vm.new_voice(),
            Message::ApplyVoice => self.vm.apply_voice(false),
            Message::DuplicateVoice => self.vm.apply_voice(true),
            Message::DeleteVoice => self.vm.delete_voice(),
            Message::MoveVoice(d) => self.vm.move_voice(d),
            Message::NewProject => self.vm.new_project(),
            Message::SaveProject => { if let Some(e) = self.vm.save_project() { run_effect(context, e); } },
            Message::OpenProject => { if let Some(e) = self.vm.open_project() { run_effect(context, e); } },
            Message::ExportProject => { if let Some(e) = self.vm.export_project() { run_effect(context, e); } },
            Message::ProjectSaved(path) => { self.vm.dirty = false; self.vm.on_saved(path); },
            Message::ProjectOpened(p) => self.vm.project_opened(p),
        }
    }

    fn view(&self, _input: &(), context: &mut ViewContext<Self>) -> View {
        context.window_title("Voice Studio");
        context.window_visuals(WindowVisuals::new().client_size(650.0, 780.0));
        let vm = &self.vm;
        let interactive = vm.ready() && !vm.busy;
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
        let voice_ids: Vec<_> = vm.project.voices.iter().map(|v| v.id).collect();
        let voice_index = voice_ids.iter().position(|id| Some(*id) == vm.selected_voice);
        let voice_labels: Vec<String> = vm.project.voices.iter().map(|v| format!("{} — {}", v.name, v.file_name)).collect();
        let content = Border::new()
            .padding(Thickness::uniform(16.0))
            .content(
                StackPanel::new()
                    .spacing(8.0)
                    .children((
                        TextBlock::new().text("Voice Studio").font_size(20.0),
                        TextBlock::new().text(vm.status.clone()).text_wrapping(TextWrapping::Wrap),
                        StackPanel::new().spacing(5.0).children((
                            TextBlock::new().text("プロジェクト"),
                            TextBox::new().text(vm.project.name.clone()).is_enabled(interactive).on_text_changed(context.callback(Message::ProjectName)),
                            TextBox::new().text(vm.project_path.clone()).placeholder_text("プロジェクトJSONのパス（保存は新規ファイル）").is_enabled(interactive).on_text_changed(context.callback(Message::ProjectPath)),
                            StackPanel::new().orientation(Orientation::Horizontal).spacing(8.0).children((
                                Button::new().content("新規").is_enabled(interactive && !vm.dirty).on_click(context.message(Message::NewProject)),
                                Button::new().content("開く").is_enabled(interactive && !vm.dirty).on_click(context.message(Message::OpenProject)),
                                Button::new().content("名前を付けて保存").is_enabled(interactive).on_click(context.message(Message::SaveProject)),
                            )),
                            TextBlock::new().text(format!("音声一覧（{}件）{}", vm.project.voices.len(), if vm.dirty { "・未保存" } else { "" })),
                            ComboBox::new().items_source(voice_labels).selected_index(voice_index).placeholder_text("音声を選択").horizontal_alignment(HorizontalAlignment::Stretch).is_enabled(interactive).on_selection_changed(context.callback(move |i: Option<usize>| Message::VoiceSelected(i.and_then(|i| voice_ids.get(i).copied())))),
                            StackPanel::new().orientation(Orientation::Horizontal).spacing(6.0).children((
                                Button::new().content("追加用入力").is_enabled(interactive).on_click(context.message(Message::NewVoice)),
                                Button::new().content("複製").is_enabled(interactive && vm.selected_voice.is_some()).on_click(context.message(Message::DuplicateVoice)),
                                Button::new().content("削除").is_enabled(interactive && vm.selected_voice.is_some()).on_click(context.message(Message::DeleteVoice)),
                                Button::new().content("↑").is_enabled(interactive).on_click(context.message(Message::MoveVoice(-1))),
                                Button::new().content("↓").is_enabled(interactive).on_click(context.message(Message::MoveVoice(1))),
                            )),
                            TextBlock::new().text("表示名・WAVファイル名"),
                            TextBox::new().text(vm.voice_name.clone()).placeholder_text("起床など").is_enabled(interactive).on_text_changed(context.callback(Message::VoiceName)),
                            TextBox::new().text(vm.file_name.clone()).placeholder_text("wake_up.wav").is_enabled(interactive).on_text_changed(context.callback(Message::FileName)),
                        )),
                        TextBlock::new().text("読ませたい文字"),
                        TextBox::new()
                            .text(vm.text.clone())
                            .placeholder_text("ここに入力した文字を読み上げます")
                            .accepts_return(true)
                            .text_wrapping(TextWrapping::Wrap)
                            .height(94.0)
                            .is_enabled(interactive)
                            .on_text_changed(context.callback(|value: String| {
                                Message::TextChanged(value)
                            })),
                        TextBlock::new().text("キャラクター"),
                        ComboBox::new()
                            .items_source(character_names)
                            .selected_index(character_index)
                            .placeholder_text("キャラクターを選択")
                            .horizontal_alignment(HorizontalAlignment::Stretch)
                            .is_enabled(interactive)
                            .on_selection_changed(context.callback(move |index: Option<usize>| {
                                Message::CharacterSelected(index.and_then(|i| character_values.get(i).cloned()))
                            })),
                        TextBlock::new().text("スタイル"),
                        ComboBox::new()
                            .items_source(style_names)
                            .selected_index(style_index)
                            .placeholder_text("スタイルを選択")
                            .horizontal_alignment(HorizontalAlignment::Stretch)
                            .is_enabled(interactive)
                            .on_selection_changed(context.callback(move |index: Option<usize>| {
                                Message::StyleSelected(index.and_then(|i| style_ids.get(i).copied()))
                            })),
                        TextBlock::new().text("速度"),
                        NumberBox::new()
                            .minimum(0.5)
                            .maximum(2.0)
                            .value(Some(vm.speed))
                            .is_enabled(interactive)
                            .on_value_changed(context.callback(Message::SpeedChanged)),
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
                            Button::new().content("音声一覧に反映").is_enabled(interactive).on_click(context.message(Message::ApplyVoice)),
                            Button::new().content("WAV・Voice Pack 一括出力").is_enabled(interactive && !vm.project.voices.is_empty()).on_click(context.message(Message::ExportProject)),
                        )),
                    )),
            );
        ScrollViewer::new()
            .vertical_scroll_bar_visibility(ScrollBarVisibility::Auto)
            .content(content)
            .into()
    }
}

fn main() {
    windows_reactor::App::run_component::<VoiceApp>(()).unwrap();
}
