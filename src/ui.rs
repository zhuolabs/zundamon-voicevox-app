use super::{project, Message, VoiceApp};
use crate::viewmodel::{Parameter, ViewModel};
use windows_reactor::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    Overview,
    Voices,
    Defaults,
    Schedule,
    Export,
}

impl Page {
    fn navigation_items() -> [(Self, &'static str, &'static str, Symbol); 4] {
        [
            (Self::Overview, "overview", "プロジェクト概要", Symbol::Home),
            (Self::Voices, "voices", "音声素材", Symbol::MusicInfo),
            (Self::Schedule, "schedule", "スケジュール", Symbol::Clock),
            (
                Self::Export,
                "export",
                "Android用パック書き出し",
                Symbol::Download,
            ),
        ]
    }
}

pub(super) fn studio(app: &VoiceApp, context: &mut ViewContext<VoiceApp>) -> View {
    let vm = &app.vm;
    let progress = if app.synthesis_active {
        &app.synthesis_progress
    } else {
        &app.engine_progress
    };
    let progress = progress
        .lock()
        .map(|value| value.clone())
        .unwrap_or_default();
    let compact = app.navigation_mode == NavigationViewDisplayMode::Minimal;
    let body = match app.page {
        Page::Overview => overview(vm, context),
        Page::Voices => voices(vm, context, compact),
        Page::Defaults => defaults(vm, context),
        Page::Schedule => schedule(vm, context, compact),
        Page::Export => pack(app, context),
    };
    let nav_page = if app.page == Page::Defaults {
        Page::Voices
    } else {
        app.page
    };
    let nav_items = Page::navigation_items().map(|(page, tag, label, symbol)| {
        keyed(
            tag,
            NavigationViewItem::new()
                .tag(tag)
                .is_selected(nav_page == page)
                .icon(Icon::symbol(symbol))
                .content(label),
        )
    });
    let file_commands = [
        ("new", "新規プロジェクト"),
        ("open", "プロジェクトを開く"),
        ("save", "プロジェクトを保存"),
        ("save_as", "名前を付けて保存"),
    ];
    let file_menu = MenuBar::new().items((MenuBarItem::new().title("ファイル").menu(Menu::new(
        file_commands.map(|(key, label)| {
            if vm.busy {
                MenuItem::disabled(key, label)
            } else {
                MenuItem::item(key, label)
            }
        }),
        context.callback(|key: Key| match key.as_str() {
            Some("new") => Message::NewProject,
            Some("open") => Message::OpenProject,
            Some("save") => Message::SaveProject,
            Some("save_as") => Message::SaveProjectAs,
            _ => Message::Noop,
        }),
    )),));
    let save_state = if app.restore_pending {
        "前回のプロジェクトを確認中…"
    } else if vm.has_unsaved_changes() {
        "未保存の変更あり"
    } else if vm.saved_path.is_some() {
        "保存済み"
    } else {
        "保存先未設定"
    };
    let project_name = if vm.project.name.trim().is_empty() {
        "名前未入力"
    } else {
        &vm.project.name
    };
    let header = Grid::new()
        .columns([GridLength::Auto, GridLength::STAR, GridLength::Auto])
        .column_spacing(10.0)
        .margin(Thickness::uniform(10.0))
        .children((
            file_menu,
            StackPanel::new()
                .grid_column(1)
                .vertical_alignment(VerticalAlignment::Center)
                .children((
                    TextBlock::new()
                        .text(project_name)
                        .font_size(18.0)
                        .text_trimming(TextTrimming::CharacterEllipsis),
                    TextBlock::new().text(save_state),
                )),
            Button::new()
                .grid_column(2)
                .vertical_alignment(VerticalAlignment::Center)
                .is_enabled(!vm.busy)
                .on_click(context.message(Message::SaveProject))
                .content(if compact {
                    "保存"
                } else {
                    "プロジェクトを保存"
                }),
        ));
    let navigation = NavigationView::new()
        .grid_row(1)
        .pane_display_mode(NavigationViewPaneDisplayMode::Auto)
        .open_pane_length(228.0)
        .is_back_button_visible(NavigationViewBackButtonVisible::Collapsed)
        .is_settings_visible(false)
        .keyed_menu_items(nav_items)
        .on_display_mode_changed(context.callback(Message::NavigationModeChanged))
        .on_selected_tag_changed(context.callback(move |tag: Option<std::rc::Rc<str>>| {
            if let Some(page) = Page::navigation_items()
                .into_iter()
                .find(|(_, key, _, _)| Some(*key) == tag.as_deref())
                .map(|(page, _, _, _)| page)
                .filter(|page| *page != nav_page)
            {
                Message::Navigate(page)
            } else {
                Message::Noop
            }
        }))
        .content(body);
    Grid::new()
        .rows([GridLength::Auto, GridLength::STAR, GridLength::Auto])
        .children((
            header,
            navigation,
            StackPanel::new()
                .grid_row(2)
                .spacing(3.0)
                .margin(Thickness::uniform(10.0))
                .children((
                    TextBlock::new()
                        .text(&vm.status)
                        .text_wrapping(TextWrapping::Wrap),
                    TextBlock::new()
                        .text(progress)
                        .text_wrapping(TextWrapping::Wrap),
                )),
        ))
        .into()
}

fn scroll(content: impl Into<View>) -> ScrollViewer {
    ScrollViewer::new()
        .vertical_scroll_bar_visibility(ScrollBarVisibility::Auto)
        .content(content)
}

fn editor_page(title: &str, action: View, list: View, editor: View, compact: bool) -> View {
    let heading = Grid::new()
        .columns([GridLength::STAR, GridLength::Auto])
        .column_spacing(8.0)
        .children((
            TextBlock::new()
                .text(title)
                .font_size(22.0)
                .text_wrapping(TextWrapping::Wrap),
            Border::new().grid_column(1).content(action),
        ));
    let panes = if compact {
        Grid::new()
            .rows([GridLength::Auto, GridLength::STAR])
            .row_spacing(12.0)
            .children((list, scroll(editor).grid_row(1)))
    } else {
        Grid::new()
            .columns([GridLength::Star(1.0), GridLength::Star(2.0)])
            .column_spacing(16.0)
            .children((list, scroll(editor).grid_column(1)))
    };
    Grid::new()
        .margin(Thickness::uniform(16.0))
        .row_spacing(12.0)
        .rows([GridLength::Auto, GridLength::STAR])
        .children((heading, panes.grid_row(1)))
        .into()
}

fn overview(vm: &ViewModel, context: &mut ViewContext<VoiceApp>) -> View {
    scroll(
        StackPanel::new()
            .margin(Thickness::uniform(16.0))
            .spacing(12.0)
            .children((
                TextBlock::new().text("プロジェクト概要").font_size(22.0),
                TextBox::new()
                    .header("プロジェクト名")
                    .text(&vm.project.name)
                    .is_enabled(!vm.busy)
                    .on_text_changed(context.callback(|value: std::rc::Rc<str>| {
                        Message::ProjectName(value.to_string())
                    })),
                TextBlock::new()
                    .text(if vm.project_path.is_empty() {
                        "プロジェクトファイルの保存先は未設定です".to_string()
                    } else {
                        format!("保存先  {}", vm.project_path)
                    })
                    .text_wrapping(TextWrapping::Wrap),
                TextBlock::new().text(format!(
                    "音声 {} 件・アラーム {} 件",
                    vm.project.voices.len(),
                    vm.project.alarms.len()
                )),
                Button::new()
                    .is_enabled(!vm.busy)
                    .on_click(
                        context.message(Message::Navigate(if vm.project.voices.is_empty() {
                            Page::Voices
                        } else {
                            Page::Schedule
                        })),
                    )
                    .content(if vm.project.voices.is_empty() {
                        "最初の音声を作る"
                    } else {
                        "スケジュールを開く"
                    }),
            )),
    )
    .into()
}

fn voices(vm: &ViewModel, context: &mut ViewContext<VoiceApp>, compact: bool) -> View {
    let active = !vm.busy;
    let ids: Vec<_> = vm.project.voices.iter().map(|voice| voice.id).collect();
    let selected = ids.iter().position(|id| Some(*id) == vm.selected_voice);
    let items = vm.project.voices.iter().map(|voice| {
        DataItem::new(
            voice.id.to_string(),
            if voice.name.trim().is_empty() {
                "名前未入力"
            } else {
                &voice.name
            },
        )
    });
    let mut list = ListView::new()
        .is_enabled(active)
        .items(items)
        .selected_index(selected)
        .on_selection_changed(context.callback(move |index: Option<usize>| {
            Message::VoiceSelected(index.and_then(|index| ids.get(index).copied()))
        }));
    if compact {
        list = list.height(148.0);
    }
    let list = Grid::new()
        .rows([GridLength::Auto, GridLength::Auto, GridLength::STAR])
        .row_spacing(6.0)
        .children((
            TextBlock::new().text(format!("音声一覧（{}件）", vm.project.voices.len())),
            StackPanel::new().grid_row(1).spacing(4.0).children((
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(4.0)
                    .children((
                        Button::new()
                            .is_enabled(active)
                            .on_click(context.message(Message::NewVoice))
                            .content("音声を追加"),
                        Button::new()
                            .is_enabled(active && selected.is_some())
                            .on_click(context.message(Message::DuplicateVoice))
                            .content("複製"),
                        Button::new()
                            .is_enabled(active && selected.is_some())
                            .on_click(context.message(Message::DeleteVoice))
                            .content("削除"),
                    )),
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(4.0)
                    .children((
                        Button::new()
                            .is_enabled(active && selected.is_some_and(|index| index > 0))
                            .on_click(context.message(Message::MoveVoice(-1)))
                            .content("上へ"),
                        Button::new()
                            .is_enabled(
                                active
                                    && selected
                                        .is_some_and(|index| index + 1 < vm.project.voices.len()),
                            )
                            .on_click(context.message(Message::MoveVoice(1)))
                            .content("下へ"),
                    )),
            )),
            list.grid_row(2),
        ));
    let editor: View = if selected.is_some() {
        voice_editor(vm, context)
    } else {
        TextBlock::new()
            .text("音声を追加するか、一覧から選択してください。")
            .text_wrapping(TextWrapping::Wrap)
            .into()
    };
    let defaults = Button::new()
        .on_click(context.message(Message::Navigate(Page::Defaults)))
        .content("共通の合成設定");
    editor_page("音声素材", defaults.into(), list.into(), editor, compact)
}

fn voice_editor(vm: &ViewModel, context: &mut ViewContext<VoiceApp>) -> View {
    let editing = !vm.busy;
    let character_names: Vec<_> = vm
        .characters
        .iter()
        .map(|character| character.name.clone())
        .collect();
    let character_index = character_names
        .iter()
        .position(|name| name == &vm.selected_character);
    let character_values = character_names.clone();
    let style_names: Vec<_> = vm
        .current_styles()
        .iter()
        .map(|style| style.name.clone())
        .collect();
    let style_ids: Vec<_> = vm.current_styles().iter().map(|style| style.id).collect();
    let style_index = style_ids.iter().position(|id| *id == vm.selected_style);
    let style_source = if vm.overrides.style_id.is_some() {
        "個別"
    } else {
        "共通"
    };
    StackPanel::new()
        .spacing(9.0)
        .children((
            TextBox::new()
                .header("表示名")
                .text(&vm.voice_name)
                .is_enabled(editing)
                .on_text_changed(
                    context
                        .callback(|value: std::rc::Rc<str>| Message::VoiceName(value.to_string())),
                ),
            TextBox::new()
                .header("読み上げテキスト")
                .text(&vm.text)
                .accepts_return(true)
                .height(94.0)
                .text_wrapping(TextWrapping::Wrap)
                .is_enabled(editing)
                .on_text_changed(
                    context.callback(|value: std::rc::Rc<str>| {
                        Message::TextChanged(value.to_string())
                    }),
                ),
            TextBox::new()
                .header("パック内のWAVファイル名")
                .text(&vm.file_name)
                .is_enabled(editing)
                .on_text_changed(
                    context
                        .callback(|value: std::rc::Rc<str>| Message::FileName(value.to_string())),
                ),
            ComboBox::new()
                .header("読み上げ前のチャイム")
                .items_source(["鳴らさない", "鳴らす"])
                .selected_index(usize::from(vm.voice_chime()))
                .is_enabled(editing)
                .on_selection_changed(context.callback(|index| match index {
                    Some(0) => Message::SetVoiceChime(false),
                    Some(1) => Message::SetVoiceChime(true),
                    _ => Message::Noop,
                })),
            TextBlock::new().text(format!("キャラクター・スタイル（{style_source}）")),
            ComboBox::new()
                .header("キャラクター")
                .items_source(character_names)
                .selected_index(character_index)
                .placeholder_text("キャラクターを選択")
                .horizontal_alignment(HorizontalAlignment::Stretch)
                .is_enabled(editing)
                .on_selection_changed(context.callback(move |index: Option<usize>| {
                    Message::CharacterSelected(
                        index.and_then(|index| character_values.get(index).cloned()),
                    )
                })),
            ComboBox::new()
                .header("スタイル")
                .items_source(style_names)
                .selected_index(style_index)
                .placeholder_text("スタイルを選択")
                .horizontal_alignment(HorizontalAlignment::Stretch)
                .is_enabled(editing)
                .on_selection_changed(context.callback(move |index: Option<usize>| {
                    Message::StyleSelected(index.and_then(|index| style_ids.get(index).copied()))
                })),
            Button::new()
                .is_enabled(editing && vm.overrides.style_id.is_some())
                .on_click(context.message(Message::SetVoiceStyle(None, false)))
                .content("共通のキャラクター・スタイルに戻す"),
            synthesis_parameters(vm, context, false),
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(8.0)
                .children((
                    Button::new()
                        .is_enabled(vm.can_speak())
                        .on_click(context.message(Message::Speak))
                        .content("試聴する"),
                    Button::new()
                        .is_enabled(vm.can_save())
                        .on_click(context.message(Message::Save))
                        .content("試聴音声をWAV保存"),
                )),
        ))
        .into()
}

fn alarm_time_editor(
    a: &project::Alarm,
    context: &mut ViewContext<VoiceApp>,
    active: bool,
) -> View {
    let (h, m) = a.time.split_once(':').unwrap_or(("06", "30"));
    let h = h.parse::<usize>().unwrap_or(6).min(23);
    let m = m.parse::<usize>().unwrap_or(30).min(59);
    StackPanel::new()
        .orientation(Orientation::Horizontal)
        .spacing(8.0)
        .children((
            ComboBox::new()
                .items_source((0..24).map(|n| format!("{n:02}")).collect::<Vec<_>>())
                .selected_index(Some(h))
                .is_enabled(active)
                .on_selection_changed(context.callback(move |i: Option<usize>| {
                    Message::AlarmTimePart(true, i.filter(|v| *v != h))
                })),
            TextBlock::new().text("時"),
            ComboBox::new()
                .items_source((0..60).map(|n| format!("{n:02}")).collect::<Vec<_>>())
                .selected_index(Some(m))
                .is_enabled(active)
                .on_selection_changed(context.callback(move |i: Option<usize>| {
                    Message::AlarmTimePart(false, i.filter(|v| *v != m))
                })),
            TextBlock::new().text("分"),
        ))
        .into()
}

fn parameter_row(
    vm: &ViewModel,
    context: &mut ViewContext<VoiceApp>,
    p: Parameter,
    label: &str,
    common: bool,
) -> View {
    let active = !vm.busy && (common || vm.selected_voice.is_some());
    let settings = if common {
        vm.project.synthesis_defaults
    } else {
        vm.effective_settings()
    };
    let (lo, hi) = p.bounds();
    let inherited = !common && p.override_value(vm.overrides).is_none();
    let reset: View = if common {
        Border::new().into()
    } else {
        Button::new()
            .is_enabled(active && !inherited)
            .on_click(context.message(Message::SetParameter(p, None, false)))
            .content("共通に戻す")
            .into()
    };
    StackPanel::new()
        .orientation(Orientation::Horizontal)
        .spacing(8.0)
        .children((
            TextBlock::new().text(format!(
                "{}{}",
                label,
                if common {
                    ""
                } else if inherited {
                    "（共通）"
                } else {
                    "（個別）"
                }
            )),
            NumberBox::new()
                .minimum(lo)
                .maximum(hi)
                .value(Some(p.get(settings)))
                .is_enabled(active)
                .on_value_changed(context.callback(move |v: Option<f64>| match v {
                    Some(x) if x != p.get(settings) => Message::SetParameter(p, Some(x), common),
                    _ => Message::Noop,
                })),
            reset,
        ))
        .into()
}

fn synthesis_parameters(vm: &ViewModel, context: &mut ViewContext<VoiceApp>, common: bool) -> View {
    StackPanel::new()
        .spacing(6.0)
        .children((
            parameter_row(vm, context, Parameter::Speed, "話速", common),
            parameter_row(vm, context, Parameter::Pitch, "音高", common),
            parameter_row(vm, context, Parameter::Intonation, "抑揚", common),
            parameter_row(vm, context, Parameter::Volume, "合成音量", common),
            parameter_row(
                vm,
                context,
                Parameter::PreSilence,
                "発話前無音（秒）",
                common,
            ),
            parameter_row(
                vm,
                context,
                Parameter::PostSilence,
                "発話後無音（秒）",
                common,
            ),
        ))
        .into()
}

fn defaults(vm: &ViewModel, context: &mut ViewContext<VoiceApp>) -> View {
    let ids: Vec<_> = vm
        .characters
        .iter()
        .flat_map(|character| character.styles.iter().map(|style| style.id))
        .collect();
    let labels: Vec<_> = vm
        .characters
        .iter()
        .flat_map(|character| {
            character
                .styles
                .iter()
                .map(move |style| format!("{} — {}", character.name, style.name))
        })
        .collect();
    let selected = ids
        .iter()
        .position(|id| *id == vm.project.synthesis_defaults.style_id);
    scroll(
        StackPanel::new()
            .margin(Thickness::uniform(16.0))
            .spacing(10.0)
            .children((
                TextBlock::new()
                    .text("音声素材 › 共通の合成設定")
                    .font_size(22.0),
                TextBlock::new()
                    .text("各項目で共通設定を使う音声に適用されます。")
                    .text_wrapping(TextWrapping::Wrap),
                Button::new()
                    .on_click(context.message(Message::Navigate(Page::Voices)))
                    .content("音声素材に戻る"),
                ComboBox::new()
                    .header("共通のキャラクター・スタイル")
                    .items_source(labels)
                    .selected_index(selected)
                    .is_enabled(!vm.busy)
                    .on_selection_changed(context.callback(move |index: Option<usize>| {
                        Message::SetVoiceStyle(
                            index.and_then(|index| ids.get(index).copied()),
                            true,
                        )
                    })),
                synthesis_parameters(vm, context, true),
            )),
    )
    .into()
}

fn schedule(vm: &ViewModel, context: &mut ViewContext<VoiceApp>, compact: bool) -> View {
    if vm.project.voices.is_empty() {
        return scroll(
            StackPanel::new()
                .margin(Thickness::uniform(16.0))
                .spacing(10.0)
                .children((
                    TextBlock::new().text("スケジュール").font_size(22.0),
                    TextBlock::new()
                        .text("アラームに使う音声を先に作成してください。")
                        .text_wrapping(TextWrapping::Wrap),
                    Button::new()
                        .is_enabled(!vm.busy)
                        .on_click(context.message(Message::Navigate(Page::Voices)))
                        .content("音声素材を開く"),
                )),
        )
        .into();
    }
    let ids: Vec<_> = vm.project.alarms.iter().map(|alarm| alarm.id).collect();
    let selected = ids.iter().position(|id| Some(*id) == vm.selected_alarm);
    let active = !vm.busy;
    let items = vm.project.alarms.iter().map(|alarm| {
        let name = if alarm.name.trim().is_empty() {
            "名前未入力"
        } else {
            &alarm.name
        };
        let status = if alarm.enabled { "" } else { "（停止中）" };
        DataItem::new(
            alarm.id.to_string(),
            format!("{}  {name}{status}", alarm.time),
        )
    });
    let mut list = ListView::new()
        .is_enabled(active)
        .items(items)
        .selected_index(selected)
        .on_selection_changed(context.callback(move |index: Option<usize>| {
            Message::AlarmSelected(index.and_then(|index| ids.get(index).copied()))
        }));
    if compact {
        list = list.height(148.0);
    }
    let list = Grid::new()
        .rows([GridLength::Auto, GridLength::Auto, GridLength::STAR])
        .row_spacing(6.0)
        .children((
            TextBlock::new().text(format!("アラーム一覧（{}件）", vm.project.alarms.len())),
            StackPanel::new()
                .grid_row(1)
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .children((
                    Button::new()
                        .is_enabled(active)
                        .on_click(context.message(Message::NewAlarm))
                        .content("追加"),
                    Button::new()
                        .is_enabled(active && selected.is_some())
                        .on_click(context.message(Message::DuplicateAlarm))
                        .content("複製"),
                    Button::new()
                        .is_enabled(active && selected.is_some())
                        .on_click(context.message(Message::DeleteAlarm))
                        .content("削除"),
                )),
            list.grid_row(2),
        ));
    let editor = if let Some(alarm) = vm.selected_alarm() {
        alarm_editor(vm, alarm, context)
    } else {
        TextBlock::new()
            .text("アラームを追加するか、一覧から選択してください。")
            .text_wrapping(TextWrapping::Wrap)
            .into()
    };
    editor_page(
        "スケジュール",
        Border::new().into(),
        list.into(),
        editor,
        compact,
    )
}

fn alarm_editor(
    vm: &ViewModel,
    alarm: &project::Alarm,
    context: &mut ViewContext<VoiceApp>,
) -> View {
    let active = !vm.busy;
    let voice_ids: Vec<_> = vm.project.voices.iter().map(|voice| voice.id).collect();
    let voice_index = voice_ids.iter().position(|id| *id == alarm.voice_id);
    let weekdays = [
        "月曜日",
        "火曜日",
        "水曜日",
        "木曜日",
        "金曜日",
        "土曜日",
        "日曜日",
    ];
    StackPanel::new()
        .spacing(9.0)
        .children((
            TextBlock::new()
                .text("変更は「プロジェクトを保存」でファイルに残せます。")
                .text_wrapping(TextWrapping::Wrap),
            InfoBar::new()
                .is_open(alarm.name.trim().is_empty())
                .is_closable(false)
                .severity(InfoBarSeverity::Warning)
                .message("アラーム名を入力してください"),
            TextBox::new()
                .header("アラーム名")
                .text(&alarm.name)
                .is_enabled(active)
                .on_text_changed(
                    context
                        .callback(|value: std::rc::Rc<str>| Message::AlarmName(value.to_string())),
                ),
            alarm_time_editor(alarm, context, active),
            ComboBox::new()
                .header("状態")
                .items_source(["有効", "停止中"])
                .selected_index(usize::from(!alarm.enabled))
                .is_enabled(active)
                .on_selection_changed(context.callback(|index| match index {
                    Some(0) => Message::AlarmEnabled(true),
                    Some(1) => Message::AlarmEnabled(false),
                    _ => Message::Noop,
                })),
            ComboBox::new()
                .header("再生方法")
                .items_source(["1回再生", "停止するまで繰り返す"])
                .selected_index(usize::from(
                    alarm.playback_mode == project::PlaybackMode::RepeatUntilStopped,
                ))
                .is_enabled(active)
                .on_selection_changed(context.callback(|index| match index {
                    Some(0) => Message::AlarmRepeat(project::PlaybackMode::Once),
                    Some(1) => Message::AlarmRepeat(project::PlaybackMode::RepeatUntilStopped),
                    _ => Message::Noop,
                })),
            ComboBox::new()
                .header("基本音声")
                .items_source(vm.project.voices.iter().map(|voice| voice.name.clone()))
                .selected_index(voice_index)
                .is_enabled(active)
                .on_selection_changed(context.callback(move |index: Option<usize>| {
                    Message::AlarmVoice(index.and_then(|index| voice_ids.get(index).copied()))
                })),
            NumberBox::new()
                .header("再生音量（%）")
                .minimum(0.0)
                .maximum(100.0)
                .value(Some(alarm.volume as f64))
                .is_enabled(active)
                .on_value_changed(context.callback(Message::AlarmVolume)),
            TextBlock::new().text("曜日ごとの音声"),
            InfoBar::new()
                .is_open(alarm.weekdays.is_empty())
                .is_closable(false)
                .severity(InfoBarSeverity::Warning)
                .message("再生する曜日を1日以上選んでください"),
            StackPanel::new().spacing(6.0).children(
                weekdays
                    .into_iter()
                    .enumerate()
                    .map(|(i, label)| day_row(vm, alarm, context, i as u8 + 1, label))
                    .collect::<Vec<_>>(),
            ),
        ))
        .into()
}

fn day_row(
    vm: &ViewModel,
    alarm: &project::Alarm,
    context: &mut ViewContext<VoiceApp>,
    day: u8,
    label: &str,
) -> View {
    use project::DayChoice;
    let mut choices = vec![DayChoice::Off, DayChoice::Default];
    let mut labels = vec!["鳴らさない".to_string(), "基本音声を使う".to_string()];
    for voice in &vm.project.voices {
        choices.push(DayChoice::Voice(voice.id));
        labels.push(voice.name.clone());
    }
    let index = choices
        .iter()
        .position(|choice| *choice == alarm.day_choice(day));
    StackPanel::new()
        .orientation(Orientation::Horizontal)
        .spacing(8.0)
        .children((
            ComboBox::new()
                .header(label)
                .items_source(labels)
                .selected_index(index)
                .is_enabled(!vm.busy)
                .on_selection_changed(context.callback(move |index: Option<usize>| {
                    match index.and_then(|index| choices.get(index).copied()) {
                        Some(choice) => Message::AlarmDay(day, choice),
                        None => Message::Noop,
                    }
                })),
            Button::new()
                .vertical_alignment(VerticalAlignment::Bottom)
                .is_enabled(vm.ready() && !vm.busy && alarm.effective_voice(day).is_some())
                .on_click(context.message(Message::PreviewDay(day)))
                .content("試聴"),
        ))
        .into()
}

fn pack(app: &VoiceApp, context: &mut ViewContext<VoiceApp>) -> View {
    let vm = &app.vm;
    let has_voices = !vm.project.voices.is_empty();
    let alarm_error = vm.invalid_alarm();
    let guidance: View = if !has_voices {
        StackPanel::new()
            .spacing(6.0)
            .children((
                TextBlock::new().text("先に音声を作成してください。"),
                Button::new()
                    .on_click(context.message(Message::Navigate(Page::Voices)))
                    .content("音声素材を開く"),
            ))
            .into()
    } else if let Some((alarm, error)) = alarm_error {
        let name = if alarm.name.trim().is_empty() {
            "名前未入力"
        } else {
            &alarm.name
        };
        StackPanel::new()
            .spacing(6.0)
            .children((
                InfoBar::new()
                    .is_open(true)
                    .is_closable(false)
                    .severity(InfoBarSeverity::Warning)
                    .title(format!("{}  {name}", alarm.time))
                    .message(error),
                Button::new()
                    .is_enabled(!vm.busy)
                    .on_click(context.message(Message::EditInvalidAlarm))
                    .content("アラームの入力を確認する"),
            ))
            .into()
    } else if !vm.ready() {
        TextBlock::new()
            .text("書き出しには音声エンジンの準備が必要です。")
            .into()
    } else if vm.has_unsaved_changes() {
        TextBlock::new().text("現在の編集内容で書き出します。編集用ファイルは「プロジェクトを保存」で保存できます。")
            .text_wrapping(TextWrapping::Wrap).into()
    } else {
        Border::new().into()
    };
    let destination = app
        .export_directory
        .as_ref()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| "未選択".into());
    let progress: View = if let Some(control) = &vm.export_control {
        StackPanel::new()
            .spacing(6.0)
            .children((
                TextBlock::new().text(format!(
                    "生成済み  {} / {}",
                    vm.export_completed,
                    vm.project.voices.len()
                )),
                ProgressBar::new()
                    .maximum(vm.project.voices.len() as f64)
                    .value(vm.export_completed as f64),
                Button::new()
                    .is_enabled(!control.cancelled())
                    .on_click(context.message(Message::CancelExport))
                    .content("書き出しをキャンセル"),
            ))
            .into()
    } else {
        Border::new().into()
    };
    let result: View = if let Some(path) = &app.exported_pack {
        InfoBar::new()
            .is_open(true)
            .is_closable(false)
            .severity(InfoBarSeverity::Success)
            .title("直近の書き出し  Androidに取り込むファイル")
            .message(path.display().to_string())
            .into()
    } else {
        Border::new().into()
    };
    scroll(
        StackPanel::new()
            .margin(Thickness::uniform(16.0))
            .spacing(10.0)
            .children((
                TextBlock::new()
                    .text("Android用パック書き出し")
                    .font_size(22.0),
                TextBlock::new()
                    .text(format!(
                        "プロジェクト全体の音声 {} 件・アラーム {} 件を出力します。",
                        vm.project.voices.len(),
                        vm.project.alarms.len()
                    ))
                    .text_wrapping(TextWrapping::Wrap),
                TextBlock::new()
                    .text("Androidに取り込むファイル  schedule.voiceclock.zip")
                    .text_wrapping(TextWrapping::Wrap),
                guidance,
                TextBlock::new()
                    .text(format!("出力先  {destination}"))
                    .text_wrapping(TextWrapping::Wrap),
                Button::new()
                    .is_enabled(!vm.busy && has_voices)
                    .on_click(context.message(Message::ChooseExportDirectory))
                    .content("出力先を選ぶ"),
                Button::new()
                    .is_enabled(
                        !vm.busy
                            && vm.ready()
                            && has_voices
                            && app.export_directory.is_some()
                            && alarm_error.is_none(),
                    )
                    .on_click(context.message(Message::ExportProject))
                    .content("プロジェクト全体をパックに書き出す"),
                progress,
                result,
            )),
    )
    .into()
}
