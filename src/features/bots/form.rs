use nookmoor_core::models::{AgentProfile, Bot, ProjectInfo};
use nsh_base::theme;
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;
use nsh_core::Checked;

use crate::domain::format::{now_iso, shorten_path};
use crate::state::i18n;
use crate::state::{AppStore, UiStore};
use crate::ui::controls::{self, ButtonVariant};
use crate::ui::icons::{icon, IconName};
use crate::ui::inputs::{defer_action, TextInputExt};
use crate::ui::theme as tokens;

const BOT_EMOJIS: [&str; 12] = [
    "🧭", "🛠️", "🧪", "✍️", "📊", "🪄", "🧩", "🛰️", "🌱", "🦉", "🐝", "⚡",
];
const ACCENT_KEYS: [&str; 8] = [
    "lime", "coral", "sky", "violet", "amber", "rose", "teal", "ink",
];

pub(crate) fn parse_bot_tags(raw: &str) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    raw.split([',', '，', ';', '；', '\n'])
        .map(str::trim)
        .filter(|tag| !tag.is_empty())
        .filter_map(|tag| {
            let tag = tag.trim_start_matches('#').trim().to_string();
            (!tag.is_empty() && seen.insert(tag.to_lowercase())).then_some(tag)
        })
        .collect()
}

pub fn bot_form_modal(app: AppStore, ui: UiStore, bot: Option<Bot>) -> impl IntoElement {
    let editing = bot.is_some();
    let bot_id = bot
        .as_ref()
        .map(|bot| bot.id.clone())
        .unwrap_or_else(|| format!("bot_{}", uuid::Uuid::new_v4().simple()));
    let created_at = bot
        .as_ref()
        .map(|bot| bot.created_at.clone())
        .unwrap_or_else(now_iso);
    let name = signal(bot.as_ref().map(|bot| bot.name.clone()).unwrap_or_default());
    let role = signal(bot.as_ref().map(|bot| bot.role.clone()).unwrap_or_default());
    let tags_text = signal(
        bot.as_ref()
            .map(|bot| bot.tags.join(", "))
            .unwrap_or_default(),
    );
    let project_path = signal(
        bot.as_ref()
            .map(|bot| bot.project_path.clone())
            .unwrap_or_default(),
    );
    let protocol = signal(
        bot.as_ref()
            .map(|bot| bot.protocol.clone())
            .unwrap_or_else(|| default_protocol(app)),
    );
    let avatar = signal(
        bot.as_ref()
            .map(|bot| bot.avatar.clone())
            .filter(|avatar| !avatar.trim().is_empty())
            .unwrap_or_else(|| "🧭".to_string()),
    );
    let accent = signal(
        bot.as_ref()
            .map(|bot| bot.accent.clone())
            .unwrap_or_else(|| "lime".to_string()),
    );
    let initial_model = bot
        .as_ref()
        .map(|bot| bot.model_id.clone())
        .filter(|id| !id.is_empty())
        .or_else(|| app.with_data(|data| data.settings.default_model_id.clone()))
        .or_else(|| {
            app.with_data(|data| {
                data.profiles
                    .iter()
                    .find(|profile| profile.enabled)
                    .map(|profile| profile.id.clone())
            })
        })
        .unwrap_or_default();
    let model_id = signal(Some(SharedString::from(initial_model)));
    let error = signal(None::<String>);
    let saving = signal(false);
    let closing = signal(false);
    let modal_motion = crate::ui::controls::enter_motion(210.0, 8.0);
    let request_close = move || {
        if closing.get_untracked() {
            return;
        }
        closing.set(true);
        controls::play_exit(&modal_motion, 210.0, 8.0, move || ui.close_bot_modal());
    };
    let project_info = signal(None::<ProjectInfo>);
    let inspecting = signal(false);
    let inspect_error = signal(None::<String>);
    let inspect_revision = stored(0u64);
    let show_agents = signal(false);
    let tools_open = signal(false);

    let inspect_now = move |raw_path: String| {
        let path = raw_path.trim().to_string();
        if path.is_empty() {
            inspect_revision.try_with(|revision| *revision += 1);
            project_info.try_set(None);
            inspect_error.try_set(None);
            inspecting.try_set(false);
            return;
        }
        let Some(revision) = inspect_revision.try_with(|revision| {
            *revision += 1;
            *revision
        }) else {
            return;
        };
        if !inspecting.try_set(true) {
            return;
        }
        inspect_error.try_set(None);
        app.run_with(
            move |core| async move { core.inspect_project(path).await },
            move |store, result| {
                let Some(current) = inspect_revision.try_with(|current| *current) else {
                    return;
                };
                if current != revision {
                    return;
                }
                if !inspecting.try_set(false) {
                    return;
                }
                match result {
                    Ok(info) if info.exists && info.is_dir => {
                        project_info.try_set(Some(info));
                        inspect_error.try_set(None);
                    }
                    Ok(info) => {
                        let message = store.t("bot.pathInvalid");
                        project_info.try_set(Some(info));
                        inspect_error.try_set(Some(message));
                    }
                    Err(raw) => {
                        let message = i18n::error_message(store.locale(), &raw);
                        project_info.try_set(None);
                        inspect_error.try_set(Some(message));
                    }
                }
            },
        );
    };

    if editing {
        if let Some(path) = bot
            .as_ref()
            .map(|bot| bot.project_path.trim().to_string())
            .filter(|path| !path.is_empty())
        {
            inspect_now(path);
        }
    }

    let on_path_edit = move |next: &str| {
        project_path.set(next.to_owned());
        inspect_revision.with(|revision| *revision += 1);
        project_info.set(None);
        inspect_error.set(None);
        inspecting.set(false);
    };

    let on_path_blur = move || {
        let path = project_path.with_untracked(|value| value.trim().to_string());
        if path.is_empty() {
            return;
        }
        if project_info.with_untracked(|info| info.is_none())
            && inspect_error.with_untracked(|error| error.is_none())
            && !inspecting.get_untracked()
        {
            inspect_now(path);
        }
    };

    let title = if editing {
        bot.as_ref()
            .map(|bot| app.t_with("common.editNamed", &[("name", &bot.name)]))
            .unwrap_or_else(|| app.t("bot.edit"))
    } else {
        app.t("bot.new")
    };
    let subtitle = if editing {
        app.t("bot.editSubtitle")
    } else {
        app.t("bot.createSubtitle")
    };

    let save = move || {
        if saving.get_untracked() {
            return;
        }
        let bot_name = name.with_untracked(|name| name.trim().to_string());
        if bot_name.is_empty() {
            error.set(Some(app.t("bot.nameRequired")));
            return;
        }
        let path = project_path.with_untracked(|path| path.trim().to_string());
        if path.is_empty() {
            error.set(Some(app.t("bot.pathRequired")));
            return;
        }
        let selected_model = model_id.get_untracked().unwrap_or_default().to_string();
        if selected_model.is_empty() {
            error.set(Some(app.t("bot.modelRequired")));
            return;
        }
        error.set(None);
        saving.set(true);
        let role_value = role.with_untracked(|role| role.trim().to_string());
        let role_value = if role_value.is_empty() {
            app.t("bot.roleDefault")
        } else {
            role_value
        };
        let avatar_value = avatar.with_untracked(|avatar| avatar.trim().to_string());
        let avatar_value = if avatar_value.is_empty() {
            "🧭".to_string()
        } else {
            avatar_value
        };
        let mut model = Bot {
            id: bot_id.clone(),
            name: bot_name.clone(),
            role: role_value,
            avatar: avatar_value,
            accent: accent.with_untracked(|accent| accent.clone()),
            project_path: String::new(),
            protocol: protocol.with_untracked(|protocol| protocol.trim().to_string()),
            model_id: selected_model,
            tags: parse_bot_tags(&tags_text.with_untracked(|raw| raw.clone())),
            created_at: created_at.clone(),
            updated_at: now_iso(),
        };
        app.run_with(
            move |core| async move {
                let project = core.inspect_project(path).await?;
                if !project.is_dir {
                    return Err(app.t("bot.pathInvalid"));
                }
                model.project_path = project.path;
                core.save_bot_shared(model).await
            },
            move |app, result| {
                saving.try_set(false);
                match result {
                    Ok(data) => {
                        app.apply_shared_snapshot(data);
                        app.notify(
                            app.t("bot.updated"),
                            app.t_with("bot.ready", &[("name", &bot_name)]),
                            crate::state::NoticeTone::Success,
                        );
                        request_close();
                    }
                    Err(raw) => {
                        error.try_set(Some(i18n::error_message(app.locale(), &raw)));
                    }
                }
            },
        );
    };

    let header = view()
        .flex_none()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .pt(px(20.0))
        .pr(px(20.0))
        .pb(px(16.0))
        .pl(px(24.0))
        .border_b_1()
        .border_color(tokens::line_soft())
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .flex_1()
                .min_w(px(0.0))
                .child(dynamic(move || {
                    if editing {
                        controls::avatar_tile(&avatar.get(), &accent.get(), 42.0, 13.0)
                            .into_element()
                    } else {
                        sparkles_tile().into_element()
                    }
                }))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap(px(2.0))
                        .child(
                            text(title.clone())
                                .text_size(px(19.0))
                                .line_height(px(25.0))
                                .font_weight(FontWeight(780))
                                .letter_spacing(px(-0.48))
                                .text_color(tokens::heading()),
                        )
                        .child(
                            text(subtitle)
                                .text_size(px(12.5))
                                .line_height(px(19.0))
                                .text_color(tokens::text_muted()),
                        ),
                ),
        )
        .child(controls::icon_button_label(
            icon(IconName::Close, 19.0),
            move || app.t("common.close"),
            request_close,
        ));

    let body = scroll()
        .wheel_line_height(px(36.0))
        .flex_1()
        .min_h(px(0.0))
        .child(
            view()
                .flex_col()
                .gap(px(16.0))
                .pt(px(18.0))
                .pr(px(24.0))
                .pb(px(20.0))
                .pl(px(24.0))
                .child(
                    view()
                        .flex_row()
                        .items_start()
                        .gap(px(14.0))
                        .child(
                            view()
                                .flex_1()
                                .min_w(px(0.0))
                                .gap(px(7.0))
                                .child(
                                    view()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(4.0))
                                        .child(field_label(move || app.t("bot.name")))
                                        .child(required_star()),
                                )
                                .child(form_input(
                                    "bot-name-input",
                                    app.t("bot.nameExample"),
                                    name,
                                    saving,
                                )),
                        )
                        .child(
                            view()
                                .flex_1()
                                .min_w(px(0.0))
                                .gap(px(7.0))
                                .child(field_label(move || app.t("bot.role")))
                                .child(form_input(
                                    "bot-role-input",
                                    app.t("bot.roleExample"),
                                    role,
                                    saving,
                                )),
                        ),
                )
                .child(
                    view()
                        .gap(px(7.0))
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(field_label(move || app.t("bot.tags")))
                                .child(
                                    text(move || app.t("bot.tagsHint"))
                                        .flex_1()
                                        .min_w(px(120.0))
                                        .text_size(px(11.5))
                                        .line_height(px(17.0))
                                        .text_color(tokens::text_faint())
                                        .text_right(),
                                ),
                        )
                        .child(form_input(
                            "bot-tags-input",
                            app.t("bot.tagsPlaceholder"),
                            tags_text,
                            saving,
                        ))
                        .child(dynamic(move || {
                            let tags = parse_bot_tags(&tags_text.get());
                            if tags.is_empty() {
                                return view().into_element();
                            }
                            let mut row = view().flex_row().flex_wrap().items_center().gap(px(5.0));
                            for tag in tags {
                                row = row.child(
                                    view()
                                        .h(px(22.0))
                                        .px(px(8.0))
                                        .flex_row()
                                        .items_center()
                                        .rounded_full()
                                        .border_1()
                                        .border_color(tokens::lime_line())
                                        .bg(tokens::lime_soft())
                                        .child(
                                            text(format!("#{tag}"))
                                                .text_size(px(11.0))
                                                .line_height(px(15.0))
                                                .font_weight(FontWeight(650))
                                                .text_color(tokens::lime_text()),
                                        ),
                                );
                            }
                            row.into_element()
                        })),
                )
                .child(identity_block(app, avatar, accent, saving))
                .child(
                    view()
                        .gap(px(7.0))
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .flex_wrap()
                                .gap(px(8.0))
                                .child(
                                    view()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(4.0))
                                        .child(field_label(move || app.t("bot.memory")))
                                        .child(required_star()),
                                )
                                .child(
                                    text(move || app.t("bot.memoryHint"))
                                        .flex_1()
                                        .min_w(px(120.0))
                                        .text_size(px(11.5))
                                        .line_height(px(17.0))
                                        .text_color(tokens::text_faint())
                                        .text_right(),
                                ),
                        )
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    view()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .h(px(40.0))
                                        .flex_row()
                                        .items_center()
                                        .gap(px(8.0))
                                        .px(px(12.0))
                                        .rounded(px(12.0))
                                        .border_1()
                                        .border_color(move || theme().border)
                                        .bg(move || theme().card)
                                        .hover(|s| s.border_color(tokens::line_strong()))
                                        .focus_within(|s| s.border_color(tokens::moss_500()))
                                        .style_when(move || saving.get(), |s| s.opacity(0.6))
                                        .child(
                                            view()
                                                .flex_none()
                                                .text_color(tokens::text_faint())
                                                .child(icon(IconName::Folder, 16.0)),
                                        )
                                        .child(
                                            nsh_base::input()
                                                .bind_text(move || project_path.get(), on_path_edit)
                                                .on_blur(on_path_blur)
                                                .placeholder(move || app.t("bot.pathExample"))
                                                .placeholder_color(move || {
                                                    color(tokens::text_faint()())
                                                })
                                                .caret_color(move || color(tokens::moss_500()()))
                                                .flex_1()
                                                .min_w(px(0.0))
                                                .h_full()
                                                .px(px(0.0))
                                                .border(px(0.0))
                                                .bg(AdaptiveColor::TRANSPARENT)
                                                .text_size(px(13.5))
                                                .line_height(px(20.0))
                                                .text_color(move || theme().foreground)
                                                .disabled(move || saving.get()),
                                        ),
                                )
                                .child(soft_button(
                                    Some(
                                        icon(IconName::FolderOpen, 16.0)
                                            .text_color(move || theme().foreground)
                                            .into_element(),
                                    ),
                                    move || app.t("bot.chooseFolder"),
                                    move || saving.get(),
                                    move || {
                                        pick_folder(app, project_path, move |picked| {
                                            project_info.set(None);
                                            inspect_now(picked);
                                        });
                                    },
                                ))
                                .child(soft_icon_button(
                                    dynamic(move || {
                                        if inspecting.get() {
                                            text("…")
                                                .text_size(px(14.0))
                                                .line_height(px(16.0))
                                                .text_color(tokens::text_muted())
                                                .into_element()
                                        } else {
                                            icon(IconName::Refresh, 16.0).into_element()
                                        }
                                    }),
                                    move || app.t("bot.recheck"),
                                    move || {
                                        saving.get()
                                            || inspecting.get()
                                            || project_path.with(|path| path.trim().is_empty())
                                    },
                                    move || {
                                        inspect_now(
                                            project_path.with_untracked(|path| path.clone()),
                                        );
                                    },
                                )),
                        )
                        .child(dynamic(move || {
                            if let Some(message) = inspect_error.get() {
                                return inspect_error_box(message).into_element();
                            }
                            let Some(info) = project_info.get() else {
                                if inspecting.get() {
                                    return view().into_element();
                                }
                                return text(move || app.t("bot.localOnly"))
                                    .text_size(px(11.5))
                                    .line_height(px(17.0))
                                    .text_color(tokens::text_faint())
                                    .into_element();
                            };
                            if !info.exists || !info.is_dir {
                                return inspect_error_box(app.t("bot.pathInvalid")).into_element();
                            }
                            project_inspect_card(app, &info, show_agents).into_element()
                        })),
                )
                .child(
                    view()
                        .gap(px(7.0))
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(field_label(move || app.t("bot.instructions")))
                                .child(
                                    nsh_base::button()
                                        .cursor_pointer()
                                        .disabled(move || saving.get())
                                        .accessibility_label(move || {
                                            Some(SharedString::from(app.t("bot.restoreTemplate")))
                                        })
                                        .on_press(move || protocol.set(default_protocol(app)))
                                        .px(px(4.0))
                                        .py(px(2.0))
                                        .rounded(px(6.0))
                                        .hover(|s| s.bg(tokens::hover_bg()))
                                        .active(|s| s.opacity(0.82))
                                        .focus_visible(|s| {
                                            s.outline(px(2.0))
                                                .outline_offset(px(1.0))
                                                .outline_color(move || theme().ring)
                                        })
                                        .disabled_style(|s| s.opacity(0.5))
                                        .child(
                                            text(move || app.t("bot.restoreTemplate"))
                                                .text_size(px(11.5))
                                                .line_height(px(16.0))
                                                .font_weight(FontWeight(650))
                                                .text_color(tokens::moss_700()),
                                        ),
                                ),
                        )
                        .child(protocol_textarea(app, protocol, saving))
                        .child(tools_guide(app, protocol, tools_open, saving))
                        .child(
                            text(move || app.t("bot.instructionsInfo"))
                                .text_size(px(11.5))
                                .line_height(px(17.0))
                                .text_color(tokens::text_faint()),
                        ),
                )
                .child(model_picker(app, model_id, saving)),
        );

    let error_region = when(
        move || error.get().is_some(),
        move || {
            view()
                .flex_none()
                .px(px(24.0))
                .pb(px(10.0))
                .child(error_banner(error.get().unwrap_or_default()))
        },
    );

    let footer = view()
        .flex_none()
        .flex_row()
        .items_center()
        .justify_between()
        .flex_wrap()
        .gap(px(10.0))
        .pt(px(13.0))
        .pr(px(20.0))
        .pb(px(14.0))
        .pl(px(24.0))
        .border_t_1()
        .border_color(tokens::line_soft())
        .bg(move || theme().card)
        .child(
            text(move || {
                if editing {
                    app.t("bot.historyHint")
                } else {
                    app.t("bot.editLater")
                }
            })
            .flex_1()
            .min_w(px(160.0))
            .text_size(px(11.5))
            .line_height(px(17.0))
            .text_color(tokens::text_faint()),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(controls::button_disabled(
                    move || app.t("common.cancel"),
                    ButtonVariant::Secondary,
                    move || saving.get(),
                    request_close,
                ))
                .child(controls::button_disabled(
                    move || {
                        if editing {
                            app.t("common.saveChanges")
                        } else {
                            app.t("bot.create")
                        }
                    },
                    ButtonVariant::Primary,
                    move || saving.get(),
                    save,
                )),
        );

    nsh_base::dialog()
        .animation(ModalAnimation::Fade)
        .on_cancel(request_close)
        .label(title.clone())
        .flex_1()
        .items_center()
        .justify_center()
        .bg(tokens::overlay())
        .child(
            view()
                .w(px(700.0))
                .max_w(relative(0.92))
                .h(px(860.0))
                .max_h(relative(0.86))
                .flex_col()
                .rounded(px(24.0))
                .border_1()
                .border_color(tokens::line_soft())
                .bg(move || theme().card)
                .shadow_lg()
                .overflow_hidden()
                .bind_motion(&modal_motion)
                .child(header)
                .child(body)
                .child(error_region)
                .child(footer),
        )
}

fn sparkles_tile() -> impl IntoElement {
    view()
        .flex_none()
        .size(px(42.0))
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(13.0))
        .border_1()
        .border_color(tokens::lime_line())
        .bg(tokens::lime_100())
        .text_color(tokens::lime_text())
        .child(icon(IconName::Sparkles, 20.0))
}

fn required_star() -> impl IntoElement {
    text("*")
        .text_size(px(12.5))
        .line_height(px(17.0))
        .font_weight(FontWeight(650))
        .text_color(tokens::warning_strong())
}

fn field_label(label: impl IntoReactive<SharedString>) -> impl IntoElement {
    text(label)
        .text_size(px(12.5))
        .line_height(px(17.0))
        .font_weight(FontWeight(650))
        .text_color(tokens::text_2())
}

fn form_input(
    test_id: &'static str,
    placeholder: impl IntoReactive<String>,
    value: Signal<String>,
    saving: Signal<bool>,
) -> impl IntoElement {
    nsh_base::input()
        .test_id(test_id)
        .bind_text(
            move || value.get(),
            move |text: &str| value.set(text.to_owned()),
        )
        .placeholder(placeholder)
        .placeholder_color(move || color(tokens::text_faint()()))
        .caret_color(move || color(tokens::moss_500()()))
        .w_full()
        .h(px(40.0))
        .px(px(12.0))
        .text_size(px(13.5))
        .line_height(px(20.0))
        .text_color(move || theme().foreground)
        .rounded(px(12.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .hover(|s| s.border_color(tokens::line_strong()))
        .focus(|s| s.border_color(tokens::moss_500()))
        .disabled(move || saving.get())
        .disabled_style(|s| s.opacity(0.6))
}

fn identity_block(
    app: AppStore,
    avatar: Signal<String>,
    accent: Signal<String>,
    saving: Signal<bool>,
) -> impl IntoElement {
    view()
        .gap(px(7.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(field_label(move || app.t("bot.avatarColor")))
                .child(dynamic(move || {
                    controls::avatar_tile(&avatar.get(), &accent.get(), 26.0, 8.0).into_element()
                })),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .flex_wrap()
                .gap(px(10.0))
                .pt(px(9.0))
                .pb(px(9.0))
                .pl(px(11.0))
                .pr(px(11.0))
                .rounded(px(14.0))
                .border_1()
                .border_color(tokens::line_soft())
                .bg(tokens::surface_2())
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(4.0))
                        .role(AccessibilityRole::Radiogroup)
                        .label(move || app.t("bot.avatar"))
                        .child(each(
                            move || BOT_EMOJIS.to_vec(),
                            |emoji| *emoji,
                            move |emoji, _| {
                                let emoji: &'static str = emoji.get_untracked();
                                let active = move || avatar.with(|current| current == emoji);
                                nsh_base::button()
                                    .cursor_pointer()
                                    .selected(active)
                                    .role(move || Some(AccessibilityRole::Radio))
                                    .accessibility_state(move || AccessibilityState {
                                        checked: Some(if active() {
                                            Checked::True
                                        } else {
                                            Checked::False
                                        }),
                                        selected: active(),
                                        ..AccessibilityState::default()
                                    })
                                    .disabled(move || saving.get())
                                    .accessibility_label(move || Some(SharedString::from(emoji)))
                                    .on_press(move || avatar.set(emoji.to_string()))
                                    .size(px(32.0))
                                    .flex_row()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(9.0))
                                    .border_1()
                                    .border_color(move || {
                                        if active() {
                                            tokens::moss_500()()
                                        } else {
                                            AdaptiveColor::TRANSPARENT
                                        }
                                    })
                                    .bg(move || {
                                        if active() {
                                            theme().popover
                                        } else {
                                            AdaptiveColor::TRANSPARENT
                                        }
                                    })
                                    .style_when(active, |s| {
                                        s.outline(px(2.0))
                                            .outline_color(move || tokens::focus_ring()())
                                    })
                                    .hover(|s| s.bg(tokens::panel_hover()))
                                    .active(|s| s.opacity(0.82))
                                    .focus_visible(|s| {
                                        s.outline(px(2.0))
                                            .outline_offset(px(1.0))
                                            .outline_color(move || theme().ring)
                                    })
                                    .disabled_style(|s| s.opacity(0.5))
                                    .child(text(emoji).text_size(px(17.0)).line_height(px(22.0)))
                            },
                        )),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .flex_wrap()
                        .gap(px(6.0))
                        .role(AccessibilityRole::Radiogroup)
                        .label(move || app.t("bot.color"))
                        .child(each(
                            move || ACCENT_KEYS.to_vec(),
                            |key| *key,
                            move |key, _| {
                                let key: &'static str = key.get_untracked();
                                let active = move || accent.with(|current| current == key);
                                let label = app.t(&format!("color.{key}"));
                                nsh_base::button()
                                    .cursor_pointer()
                                    .selected(active)
                                    .role(move || Some(AccessibilityRole::Radio))
                                    .accessibility_state(move || AccessibilityState {
                                        checked: Some(if active() {
                                            Checked::True
                                        } else {
                                            Checked::False
                                        }),
                                        selected: active(),
                                        ..AccessibilityState::default()
                                    })
                                    .disabled(move || saving.get())
                                    .accessibility_label(move || {
                                        Some(SharedString::from(label.clone()))
                                    })
                                    .on_press(move || accent.set(key.to_string()))
                                    .size(px(28.0))
                                    .flex_row()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(9.0))
                                    .border(px(1.5))
                                    .border_color(move || {
                                        if active() {
                                            tokens::heading()()
                                        } else {
                                            AdaptiveColor::TRANSPARENT
                                        }
                                    })
                                    .style_when(active, |s| {
                                        s.outline(px(2.0))
                                            .outline_color(move || tokens::focus_ring()())
                                    })
                                    .active(|s| s.opacity(0.82))
                                    .focus_visible(|s| {
                                        s.outline(px(2.0))
                                            .outline_offset(px(2.0))
                                            .outline_color(move || theme().ring)
                                    })
                                    .disabled_style(|s| s.opacity(0.5))
                                    .child(
                                        view()
                                            .w_full()
                                            .h_full()
                                            .flex_row()
                                            .items_center()
                                            .justify_center()
                                            .rounded(px(7.0))
                                            .bg(tokens::accent_bg(key))
                                            .text_color(tokens::accent_fg(key))
                                            .child(when(active, move || {
                                                icon(IconName::Check, 13.0)
                                                    .text_color(tokens::accent_fg(key))
                                            })),
                                    )
                            },
                        )),
                ),
        )
}

fn protocol_textarea(
    app: AppStore,
    value: Signal<String>,
    saving: Signal<bool>,
) -> impl IntoElement {
    nsh_base::input()
        .multiline(true)
        .bind_text(
            move || value.get(),
            move |text: &str| value.set(text.to_owned()),
        )
        .placeholder(move || app.t("bot.instructionsHint"))
        .placeholder_color(move || color(tokens::text_faint()()))
        .caret_color(move || color(tokens::moss_500()()))
        .w_full()
        .min_h(px(150.0))
        .max_h(px(150.0))
        .pt(px(10.0))
        .pb(px(10.0))
        .pl(px(12.0))
        .pr(px(12.0))
        .text_size(px(13.0))
        .line_height(px(22.4))
        .text_color(move || theme().foreground)
        .rounded(px(12.0))
        .border_1()
        .border_color(move || theme().border)
        .hover(|s| s.border_color(tokens::line_strong()))
        .focus(|s| s.border_color(tokens::moss_500()))
        .disabled(move || saving.get())
        .disabled_style(|s| s.opacity(0.6))
}

fn tools_guide(
    app: AppStore,
    protocol: Signal<String>,
    tools_open: Signal<bool>,
    saving: Signal<bool>,
) -> impl IntoElement {
    let tag_rule = app.t("bot.toolsAppendRule");
    let included_rule = tag_rule.trim().to_string();
    let included_disabled_rule = included_rule.clone();
    let included_label_rule = included_rule.clone();
    let included_press_rule = included_rule.clone();
    let is_included = move |rule: &str| {
        let snippet = rule.trim();
        !snippet.is_empty() && protocol.with(|current| current.contains(snippet))
    };

    view()
        .mt(px(1.0))
        .rounded(px(12.0))
        .border_1()
        .border_color(tokens::line_soft())
        .bg(tokens::surface_2())
        .overflow_hidden()
        .child(
            nsh_base::button()
                .cursor_pointer()
                .expanded(move || Some(tools_open.get()))
                .accessibility_label(move || Some(SharedString::from(app.t("bot.toolsTitle"))))
                .on_press(move || tools_open.update(|open| *open = !*open))
                .w_full()
                .min_h(px(32.0))
                .pt(px(5.0))
                .pb(px(5.0))
                .pl(px(10.0))
                .pr(px(10.0))
                .flex_row()
                .items_center()
                .justify_start()
                .gap(px(6.0))
                .hover(|s| s.bg(tokens::panel_hover()))
                .active(|s| s.opacity(0.85))
                .focus_visible(|s| {
                    s.outline(px(2.0))
                        .outline_offset(px(-2.0))
                        .outline_color(tokens::moss_500())
                })
                .child(dynamic(move || {
                    let chevron = if tools_open.get() {
                        IconName::Expand
                    } else {
                        IconName::ChevronRight
                    };
                    icon(chevron, 14.0)
                        .text_color(tokens::text_faint())
                        .into_element()
                }))
                .child(icon(IconName::Wrench, 14.0).text_color(tokens::moss_600()))
                .child(
                    text(move || app.t("bot.toolsTitle"))
                        .text_size(px(12.0))
                        .line_height(px(17.0))
                        .font_weight(FontWeight(650))
                        .text_color(tokens::heading()),
                )
                .child(
                    text(move || app.t("bot.toolsHint"))
                        .flex_1()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .number_of_lines(1)
                        .text_size(px(12.0))
                        .line_height(px(17.0))
                        .font_weight(FontWeight(550))
                        .text_color(tokens::text_faint()),
                ),
        )
        .child(when(
            move || tools_open.get(),
            move || {
                let append_disabled_rule = included_disabled_rule.clone();
                let append_label_rule = included_label_rule.clone();
                let append_press_rule = included_press_rule.clone();
                view()
                    .pt(px(2.0))
                    .pb(px(11.0))
                    .pl(px(12.0))
                    .pr(px(12.0))
                    .border_t_1()
                    .border_color(tokens::line_soft())
                    .child(
                        text(move || app.t("bot.toolsDesktopNote"))
                            .mt(px(8.0))
                            .text_size(px(11.8))
                            .line_height(px(18.9))
                            .text_color(tokens::text_2()),
                    )
                    .child(
                        text(move || app.t("bot.toolsScope"))
                            .mt(px(4.0))
                            .text_size(px(11.8))
                            .line_height(px(18.9))
                            .text_color(tokens::text_muted()),
                    )
                    .child(tools_heading(move || app.t("bot.toolsCapabilitiesHeading")))
                    .child(
                        view()
                            .pl(px(4.0))
                            .gap(px(3.0))
                            .child(tool_info_row("list_models", move || {
                                app.t("bot.toolsListModels")
                            }))
                            .child(tool_info_row("get_usage", move || {
                                app.t("bot.toolsGetUsage")
                            }))
                            .child(tool_info_row("list_tasks", move || {
                                app.t("bot.toolsListTasks")
                            }))
                            .child(tool_info_row("get_task", move || app.t("bot.toolsGetTask")))
                            .child(tool_info_row("update_task_tags", move || {
                                app.t("bot.toolsUpdateTags")
                            })),
                    )
                    .child(tools_heading(move || app.t("bot.toolsExamplesHeading")))
                    .child(
                        view()
                            .pl(px(4.0))
                            .gap(px(3.0))
                            .child(tool_example_row(move || app.t("bot.toolsExampleFix")))
                            .child(tool_example_row(move || app.t("bot.toolsExampleTypes")))
                            .child(tool_example_row(move || app.t("bot.toolsExampleChat"))),
                    )
                    .child(
                        view().mt(px(9.0)).flex_row().items_center().child(
                            nsh_base::button()
                                .cursor_pointer()
                                .disabled(move || {
                                    saving.get()
                                        || is_included(&append_disabled_rule)
                                        || append_disabled_rule.trim().is_empty()
                                })
                                .on_press(move || {
                                    let already = protocol
                                        .with(|current| current.contains(append_press_rule.trim()));
                                    if already {
                                        return;
                                    }
                                    let current = protocol.get_untracked();
                                    let next =
                                        append_protocol_example(&current, &append_press_rule);
                                    if next != current {
                                        protocol.set(next);
                                    }
                                })
                                .h(px(28.0))
                                .px(px(11.0))
                                .flex_row()
                                .items_center()
                                .justify_center()
                                .gap(px(6.0))
                                .rounded(px(10.0))
                                .border_1()
                                .border_color(move || theme().border)
                                .bg(move || theme().card)
                                .hover(|s| {
                                    s.bg(tokens::panel_hover())
                                        .border_color(tokens::line_strong())
                                })
                                .active(|s| s.opacity(0.82))
                                .focus_visible(|s| {
                                    s.outline(px(2.0))
                                        .outline_offset(px(2.0))
                                        .outline_color(move || theme().ring)
                                })
                                .disabled_style(|s| s.opacity(0.5))
                                .child(
                                    icon(IconName::Add, 14.0)
                                        .text_color(move || theme().foreground),
                                )
                                .child(
                                    text(move || {
                                        let included = {
                                            let rule = append_label_rule.trim();
                                            !rule.is_empty()
                                                && protocol.with(|current| current.contains(rule))
                                        };
                                        if included {
                                            app.t("bot.toolsAppended")
                                        } else {
                                            app.t("bot.toolsAppend")
                                        }
                                    })
                                    .text_size(px(11.5))
                                    .line_height(px(16.0))
                                    .font_weight(FontWeight(650))
                                    .text_color(move || theme().foreground),
                                ),
                        ),
                    )
            },
        ))
}

fn tools_heading(label: impl IntoReactive<SharedString>) -> impl IntoElement {
    text(label)
        .mt(px(9.0))
        .mb(px(3.0))
        .text_size(px(10.5))
        .line_height(px(15.0))
        .font_weight(FontWeight(750))
        .letter_spacing(px(0.63))
        .uppercase()
        .text_color(tokens::text_faint())
}

fn tool_code_chip(label: &'static str) -> impl IntoElement {
    view()
        .flex_none()
        .mt(px(1.0))
        .h(px(17.0))
        .px(px(4.0))
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(5.0))
        .border_1()
        .border_color(tokens::line_soft())
        .bg(move || theme().popover)
        .child(
            text(label)
                .font_family(tokens::font_mono)
                .text_size(px(10.8))
                .line_height(px(14.0))
                .font_weight(FontWeight(650))
                .text_color(tokens::moss_700()),
        )
}

fn tool_info_row(
    code: &'static str,
    description: impl IntoReactive<SharedString>,
) -> impl IntoElement {
    view()
        .flex_row()
        .items_start()
        .gap(px(5.0))
        .child(
            text("•")
                .flex_none()
                .text_size(px(11.8))
                .line_height(px(18.9))
                .text_color(tokens::text_muted()),
        )
        .child(tool_code_chip(code))
        .child(
            view().flex_1().min_w(px(0.0)).child(
                text(description)
                    .text_size(px(11.8))
                    .line_height(px(18.9))
                    .text_color(tokens::text_muted()),
            ),
        )
}

fn tool_example_row(description: impl IntoReactive<SharedString>) -> impl IntoElement {
    view()
        .flex_row()
        .items_start()
        .gap(px(5.0))
        .child(
            text("•")
                .flex_none()
                .text_size(px(11.8))
                .line_height(px(18.9))
                .text_color(tokens::text_muted()),
        )
        .child(
            text(description)
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(11.8))
                .line_height(px(18.9))
                .text_color(tokens::text_2()),
        )
}

fn append_protocol_example(protocol: &str, example: &str) -> String {
    let snippet = example.trim();
    if snippet.is_empty() {
        return protocol.to_string();
    }
    if protocol.contains(snippet) {
        return protocol.to_string();
    }
    if protocol.trim().is_empty() {
        return snippet.to_string();
    }
    let separator = if protocol.ends_with("\n\n") {
        ""
    } else if protocol.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    format!("{protocol}{separator}{snippet}")
}

fn inspect_error_box(message: String) -> impl IntoElement {
    view()
        .mt(px(2.0))
        .pt(px(10.0))
        .pb(px(10.0))
        .pl(px(12.0))
        .pr(px(12.0))
        .rounded(px(14.0))
        .border_1()
        .border_color(tokens::danger_line())
        .bg(tokens::danger_bg())
        .child(
            text(message)
                .text_size(px(12.0))
                .line_height(px(18.0))
                .font_weight(FontWeight(550))
                .text_color(tokens::danger_strong()),
        )
}

fn error_banner(message: String) -> impl IntoElement {
    view()
        .px(px(12.0))
        .py(px(9.0))
        .rounded(px(11.0))
        .border_1()
        .border_color(tokens::danger_line())
        .bg(tokens::danger_bg())
        .child(
            text(message)
                .text_size(px(12.0))
                .line_height(px(18.0))
                .font_weight(FontWeight(550))
                .text_color(tokens::danger_strong()),
        )
}

fn project_inspect_card(
    app: AppStore,
    info: &ProjectInfo,
    show_agents: Signal<bool>,
) -> impl IntoElement {
    let entries: Vec<String> = info.top_entries.iter().take(7).cloned().collect();
    let entry_count = info.top_entries.len();
    let agents_excerpt = info
        .agents_md_excerpt
        .clone()
        .filter(|excerpt| !excerpt.trim().is_empty());
    let has_agents = info.has_agents_md && agents_excerpt.is_some();
    let readme = info
        .readme_excerpt
        .clone()
        .filter(|excerpt| !excerpt.trim().is_empty());

    let branch = info
        .git_branch
        .clone()
        .filter(|branch| !branch.trim().is_empty())
        .unwrap_or_else(|| "git".to_string());

    let mut badges = view().flex_row().items_center().flex_wrap().gap(px(4.0));
    if info.is_git {
        badges = badges.child(inspect_pill(
            branch,
            Some(
                mini_icon(
                    "<path d=\"M6 3v12\"/><circle cx=\"18\" cy=\"6\" r=\"3\"/><circle cx=\"6\" cy=\"18\" r=\"3\"/><path d=\"M18 9a9 9 0 0 1-9 9\"/>",
                    12.0,
                )
                .text_color(tokens::text_muted())
                .into_element(),
            ),
            PillTone::Neutral,
        ));
    }
    if info.has_agents_md {
        badges = badges.child(inspect_pill(
            "AGENTS.md",
            Some(
                icon(IconName::FileText, 12.0)
                    .text_color(tokens::success_strong())
                    .into_element(),
            ),
            PillTone::Done,
        ));
    } else {
        badges = badges.child(inspect_pill(
            app.t("bot.noInstructions"),
            None,
            PillTone::Neutral,
        ));
    }
    if entry_count > 0 {
        badges = badges.child(inspect_pill(
            app.t_with("bot.entries", &[("count", &entry_count.to_string())]),
            None,
            PillTone::Neutral,
        ));
    }

    let main_row = view()
        .flex_row()
        .items_center()
        .flex_wrap()
        .gap(px(9.0))
        .child(
            view()
                .flex_none()
                .size(px(30.0))
                .flex_row()
                .items_center()
                .justify_center()
                .rounded(px(9.0))
                .border_1()
                .border_color(tokens::line_soft())
                .bg(move || theme().popover)
                .text_color(tokens::moss_700())
                .child(icon(IconName::Folder, 17.0)),
        )
        .child(
            view()
                .flex_1()
                .min_w(px(100.0))
                .gap(px(1.0))
                .child(
                    text(info.name.clone())
                        .text_size(px(12.5))
                        .line_height(px(17.0))
                        .font_weight(FontWeight(700))
                        .text_color(tokens::heading()),
                )
                .child(
                    text(shorten_path(&info.path))
                        .font_family(tokens::font_mono)
                        .min_w(px(0.0))
                        .number_of_lines(1)
                        .text_size(px(11.0))
                        .line_height(px(15.0))
                        .text_color(tokens::text_muted()),
                ),
        )
        .child(badges);

    let mut card = view()
        .mt(px(2.0))
        .pt(px(10.0))
        .pb(px(10.0))
        .pl(px(12.0))
        .pr(px(12.0))
        .rounded(px(14.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(tokens::surface_2())
        .gap(px(8.0))
        .child(main_row);

    if !entries.is_empty() {
        let mut row = view()
            .flex_row()
            .flex_wrap()
            .gap(px(4.0))
            .pt(px(8.0))
            .border_t_1()
            .border_dashed()
            .border_color(move || theme().border);
        for entry in entries {
            row = row.child(
                view()
                    .px(px(6.0))
                    .py(px(1.0))
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(tokens::line_soft())
                    .bg(move || theme().popover)
                    .child(
                        text(entry)
                            .font_family(tokens::font_mono)
                            .text_size(px(10.5))
                            .line_height(px(15.0))
                            .text_color(tokens::text_muted()),
                    ),
            );
        }
        card = card.child(row);
    }

    if has_agents {
        if let Some(excerpt) = agents_excerpt {
            let summary = excerpt.clone();
            card = card.child(
                view()
                    .pt(px(7.0))
                    .border_t_1()
                    .border_dashed()
                    .border_color(move || theme().border)
                    .child(
                        nsh_base::button()
                            .cursor_pointer()
                            .on_press(move || show_agents.update(|open| *open = !*open))
                            .flex_row()
                            .items_center()
                            .gap(px(5.0))
                            .px(px(0.0))
                            .py(px(2.0))
                            .rounded(px(6.0))
                            .hover(|s| s.opacity(0.82))
                            .active(|s| s.opacity(0.7))
                            .focus_visible(|s| {
                                s.outline(px(2.0))
                                    .outline_offset(px(2.0))
                                    .outline_color(move || theme().ring)
                            })
                            .child(icon(IconName::FileText, 13.0).text_color(tokens::moss_700()))
                            .child(
                                text(move || {
                                    if show_agents.get() {
                                        app.t("bot.hideSummary")
                                    } else {
                                        app.t("bot.showSummary")
                                    }
                                })
                                .text_size(px(11.5))
                                .line_height(px(16.0))
                                .font_weight(FontWeight(650))
                                .text_color(tokens::moss_700()),
                            ),
                    )
                    .child(when(
                        move || show_agents.get(),
                        move || summary_box(summary.clone()),
                    )),
            );
        }
    } else if let Some(readme) = readme {
        card = card.child(
            view()
                .pt(px(7.0))
                .border_t_1()
                .border_dashed()
                .border_color(move || theme().border)
                .flex_row()
                .items_baseline()
                .gap(px(4.0))
                .child(
                    text("README")
                        .flex_none()
                        .text_size(px(10.5))
                        .line_height(px(16.0))
                        .font_weight(FontWeight(700))
                        .letter_spacing(px(0.63))
                        .text_color(tokens::moss_700()),
                )
                .child(
                    text(readme)
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(11.5))
                        .line_height(px(17.8))
                        .text_color(tokens::text_muted()),
                ),
        );
    }

    card
}

fn summary_box(excerpt: String) -> impl IntoElement {
    view()
        .mt(px(7.0))
        .max_h(px(112.0))
        .overflow_hidden()
        .rounded(px(9.0))
        .border_1()
        .border_color(tokens::line_soft())
        .bg(move || theme().popover)
        .child(
            scroll().wheel_line_height(px(36.0)).max_h(px(112.0)).child(
                view()
                    .pt(px(9.0))
                    .pb(px(9.0))
                    .pl(px(10.0))
                    .pr(px(10.0))
                    .child(
                        text(excerpt)
                            .font_family(tokens::font_mono)
                            .text_size(px(11.0))
                            .line_height(px(17.6))
                            .text_color(tokens::text_muted()),
                    ),
            ),
        )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PillTone {
    Neutral,
    Done,
}

fn inspect_pill(
    label: impl IntoReactive<SharedString>,
    leading: Option<AnyElement>,
    tone: PillTone,
) -> impl IntoElement {
    let mut pill = view()
        .h(px(22.0))
        .px(px(7.0))
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .rounded_full()
        .border_1()
        .border_color(move || match tone {
            PillTone::Neutral => tokens::paper_2()(),
            PillTone::Done => tokens::success_line()(),
        })
        .bg(move || match tone {
            PillTone::Neutral => tokens::paper_2()(),
            PillTone::Done => tokens::success_bg()(),
        });
    if let Some(leading) = leading {
        pill = pill.child(leading);
    }
    pill.child(
        text(label)
            .text_size(px(10.5))
            .line_height(px(14.0))
            .font_weight(FontWeight(650))
            .text_color(move || match tone {
                PillTone::Neutral => tokens::text_muted()(),
                PillTone::Done => tokens::success_strong()(),
            }),
    )
}

fn mini_icon(body: &str, size: f32) -> Svg {
    let markup = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\">{body}</svg>"
    );
    svg(ImageSrc::svg_markup(&markup))
        .size(px(size))
        .flex_none()
}

fn soft_button(
    leading: Option<AnyElement>,
    label: impl IntoReactive<SharedString>,
    disabled: impl Fn() -> bool + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let on_press = defer_action(on_press);
    let mut button = nsh_base::button()
        .cursor_pointer()
        .disabled(disabled)
        .on_press(on_press)
        .h(px(36.0))
        .px(px(14.0))
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(7.0))
        .rounded(px(12.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .hover(|s| {
            s.bg(tokens::panel_hover())
                .border_color(tokens::line_strong())
        })
        .active(|s| s.opacity(0.82))
        .focus_visible(|s| {
            s.outline(px(2.0))
                .outline_offset(px(2.0))
                .outline_color(move || theme().ring)
        })
        .disabled_style(|s| s.opacity(0.5));
    if let Some(leading) = leading {
        button = button.child(leading);
    }
    button.child(
        text(label)
            .text_size(px(13.0))
            .line_height(px(18.0))
            .font_weight(FontWeight(650))
            .text_color(move || theme().foreground),
    )
}

fn soft_icon_button(
    child: impl IntoElement,
    label: impl Fn() -> String + 'static,
    disabled: impl Fn() -> bool + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let on_press = defer_action(on_press);
    nsh_base::button()
        .cursor_pointer()
        .disabled(disabled)
        .accessibility_label(move || Some(SharedString::from(label())))
        .on_press(on_press)
        .size(px(36.0))
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(12.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .text_color(tokens::text_muted())
        .hover(|s| {
            s.bg(tokens::panel_hover())
                .border_color(tokens::line_strong())
                .text_color(tokens::text_2())
        })
        .active(|s| s.opacity(0.82))
        .focus_visible(|s| {
            s.outline(px(2.0))
                .outline_offset(px(2.0))
                .outline_color(move || theme().ring)
        })
        .disabled_style(|s| s.opacity(0.5))
        .child(child)
}

fn model_picker(
    app: AppStore,
    value: Signal<Option<SharedString>>,
    saving: Signal<bool>,
) -> impl IntoElement {
    let profiles = app.with_data(|data| {
        data.profiles
            .iter()
            .filter(|profile| profile.enabled)
            .cloned()
            .collect::<Vec<AgentProfile>>()
    });
    let items = profiles
        .iter()
        .map(|profile| (profile.id.clone(), profile.name.clone()))
        .collect::<Vec<_>>();
    let selected_name = move || {
        let selected = value.get().unwrap_or_default();
        app.with_data(|data| {
            data.profiles
                .iter()
                .find(|profile| profile.id == selected.as_str() && profile.enabled)
                .map(|profile| profile.name.clone())
                .unwrap_or_else(|| app.t("bot.pickDefault"))
        })
    };
    let has_selection = move || {
        let selected = value.get().unwrap_or_default();
        app.with_data(|data| {
            data.profiles
                .iter()
                .any(|profile| profile.enabled && profile.id == selected.as_str())
        })
    };
    view()
        .gap(px(7.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(field_label(move || app.t("settings.defaultModel")))
                .child(
                    text(move || app.t("bot.modelInfo"))
                        .text_size(px(11.5))
                        .line_height(px(17.0))
                        .font_weight(FontWeight(500))
                        .text_color(tokens::text_faint())
                        .text_right(),
                ),
        )
        .child({
            let trigger = view()
                .test_id("bot-model-trigger")
                .label(move || app.t("settings.defaultModel"))
                .w_full()
                .h(px(40.0))
                .px(px(12.0))
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .rounded(px(12.0))
                .border_1()
                .border_color(move || theme().border)
                .bg(move || theme().card)
                .hover(|s| s.border_color(tokens::line_strong()))
                .focus(|s| s.border_color(tokens::moss_500()))
                .style_when(move || saving.get(), |s| s.opacity(0.6))
                .child(
                    text(selected_name)
                        .flex_1()
                        .min_w(px(0.0))
                        .number_of_lines(1)
                        .text_size(px(13.5))
                        .line_height(px(20.0))
                        .text_color(move || {
                            if has_selection() {
                                theme().foreground
                            } else {
                                tokens::text_faint()()
                            }
                        }),
                )
                .child(
                    icon(IconName::Expand, 16.0)
                        .flex_none()
                        .text_color(tokens::text_muted()),
                );
            controls::select_menu(
                items,
                move || value.get().map(|item| item.to_string()),
                move |next| value.set(Some(SharedString::from(next))),
                trigger,
                280.0,
            )
            .into_element()
        })
}

fn pick_folder(app: AppStore, project_path: Signal<String>, on_picked: impl Fn(String) + 'static) {
    let Some(core) = app.core() else {
        return;
    };
    spawn(async move {
        match core.pick_folder().await {
            Ok(Some(path)) => {
                let path = path.to_string_lossy().into_owned();
                if project_path.try_set(path.clone()) {
                    on_picked(path);
                }
            }
            Ok(None) => {}
            Err(error) => app.report_error(error),
        }
    });
}

fn default_protocol(app: AppStore) -> String {
    [
        app.t("bot.protocolIntro"),
        String::new(),
        app.t("bot.protocolHeading"),
        app.t("bot.protocolRead"),
        app.t("bot.protocolGround"),
        app.t("bot.protocolWork"),
        app.t("bot.protocolDeliver"),
    ]
    .join("\n")
}
