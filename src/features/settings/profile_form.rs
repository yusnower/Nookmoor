//! Profile create/edit dialog: presets, fields, env rows, accent, toggles,
//! connection test, save (with the default-model dance) and delete.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use nookmoor_core::models::{AgentProfile, AgentTestResult, EnvVar, Settings};
use nsh_base::theme;
use nsh_core::element::Input;
use nsh_core::prelude::*;

use crate::domain::format::now_iso;
use crate::state::i18n;
use crate::state::ui::{ConfirmRequest, ConfirmTone, LocalizedText};
use crate::state::{AppStore, NoticeTone, UiStore};
use crate::ui::controls::{self, ButtonVariant};
use crate::ui::icons::{icon, IconName};
use crate::ui::inputs::TextInputExt;
use crate::ui::theme as tokens;

use super::ui as s;

static PROFILE_ID_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Preset {
    pub key: &'static str,
    pub label: &'static str,
    pub label_key: Option<&'static str>,
    pub name: &'static str,
    pub name_key: Option<&'static str>,
    pub description_key: &'static str,
    pub command: &'static str,
    pub args: &'static [&'static str],
    pub accent: &'static str,
}

pub(super) const MODEL_PRESETS: &[Preset] = &[
    Preset {
        key: "opencode",
        label: "OpenCode",
        label_key: None,
        name: "OpenCode",
        name_key: None,
        description_key: "preset.opencode",
        command: "opencode",
        args: &["acp"],
        accent: "sky",
    },
    Preset {
        key: "codex",
        label: "Codex",
        label_key: None,
        name: "Codex",
        name_key: None,
        description_key: "preset.codex",
        command: "codex-acp",
        args: &[],
        accent: "lime",
    },
    Preset {
        key: "claude",
        label: "Claude Code",
        label_key: None,
        name: "Claude Code",
        name_key: None,
        description_key: "preset.claude",
        command: "npx",
        args: &["-y", "@agentclientprotocol/claude-agent-acp"],
        accent: "coral",
    },
    Preset {
        key: "gemini",
        label: "Gemini CLI",
        label_key: None,
        name: "Gemini CLI",
        name_key: None,
        description_key: "preset.gemini",
        command: "gemini",
        args: &["--acp"],
        accent: "violet",
    },
    Preset {
        key: "kimi",
        label: "Kimi",
        label_key: None,
        name: "Kimi Code",
        name_key: None,
        description_key: "preset.kimi",
        command: "kimi",
        args: &["acp"],
        accent: "teal",
    },
    Preset {
        key: "minimax",
        label: "MiniMax",
        label_key: None,
        name: "MiniMax Code",
        name_key: None,
        description_key: "preset.minimax",
        command: "mcode",
        args: &["acp"],
        accent: "rose",
    },
    Preset {
        key: "antigravity",
        label: "Antigravity",
        label_key: Some("preset.antigravityName"),
        name: "Antigravity",
        name_key: Some("preset.antigravityName"),
        description_key: "preset.antigravity",
        command: "agy",
        args: &["acp"],
        accent: "ink",
    },
    Preset {
        key: "qwen",
        label: "Qwen Code",
        label_key: None,
        name: "Qwen Code",
        name_key: None,
        description_key: "preset.qwen",
        command: "qwen",
        args: &["--acp"],
        accent: "amber",
    },
    Preset {
        key: "goose",
        label: "Goose",
        label_key: None,
        name: "Goose",
        name_key: None,
        description_key: "preset.goose",
        command: "goose",
        args: &["acp"],
        accent: "rose",
    },
];

fn new_profile_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let counter = PROFILE_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("profile_{nanos:x}_{counter:x}")
}

/// Parses the concurrency field like the legacy form: non-positive or
/// unparsable falls back to 5, then clamps to 1–64.
pub(super) fn parse_concurrency(raw: &str) -> u32 {
    let parsed = raw
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
        .map(|value| {
            if value <= 0.0 {
                5
            } else {
                value.round() as i64
            }
        })
        .unwrap_or(5);
    (parsed as u32).clamp(1, 64)
}

/// The default model id to persist after saving `profile_id`.
///
/// - `make_default`: the saved profile becomes the default.
/// - the saved profile was the default and stays one of the models: the
///   first other enabled profile (falling back to the first other profile).
pub(super) fn resolve_default_after_save(
    previous_default: Option<&str>,
    profiles: &[AgentProfile],
    profile_id: &str,
    make_default: bool,
) -> Option<String> {
    if make_default {
        return Some(profile_id.to_string());
    }
    if previous_default != Some(profile_id) {
        return previous_default.map(str::to_string);
    }
    profiles
        .iter()
        .find(|profile| profile.id != profile_id && profile.enabled)
        .or_else(|| profiles.iter().find(|profile| profile.id != profile_id))
        .map(|profile| profile.id.clone())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_profile(
    existing: Option<&AgentProfile>,
    editing_id: Option<&str>,
    name: &str,
    description: &str,
    command: &str,
    args: &str,
    proxy: &str,
    max_concurrent: &str,
    env: &[(String, String)],
    accent: &str,
    enabled: bool,
) -> AgentProfile {
    let now = now_iso();
    AgentProfile {
        id: editing_id
            .map(str::to_string)
            .unwrap_or_else(new_profile_id),
        name: name.trim().to_string(),
        description: description.trim().to_string(),
        command: command.trim().to_string(),
        args: args
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect(),
        env: env
            .iter()
            .map(|(key, value)| EnvVar {
                key: key.trim().to_string(),
                value: value.clone(),
            })
            .filter(|env| !env.key.is_empty())
            .collect(),
        proxy: proxy.trim().to_string(),
        accent: accent.to_string(),
        enabled,
        max_concurrent: parse_concurrency(max_concurrent),
        is_demo: existing.map(|profile| profile.is_demo).unwrap_or(false),
        cached_meta: existing.and_then(|profile| profile.cached_meta.clone()),
        cached_meta_updated_at: existing.and_then(|profile| profile.cached_meta_updated_at.clone()),
        created_at: existing
            .map(|profile| profile.created_at.clone())
            .unwrap_or_else(|| now.clone()),
        updated_at: now,
    }
}

/// Create/edit profile dialog. `profile` is `Some` when editing.
pub fn profile_form_modal(
    app: AppStore,
    ui: UiStore,
    profile: Option<AgentProfile>,
) -> impl IntoElement {
    let editing = profile.is_some();
    let existing = profile.clone();
    let editing_id = profile.as_ref().map(|profile| profile.id.clone());

    let name = signal(profile.as_ref().map(|p| p.name.clone()).unwrap_or_default());
    let description = signal(
        profile
            .as_ref()
            .map(|p| p.description.clone())
            .unwrap_or_default(),
    );
    let command = signal(
        profile
            .as_ref()
            .map(|p| p.command.clone())
            .unwrap_or_default(),
    );
    let args = signal(
        profile
            .as_ref()
            .map(|p| p.args.join("\n"))
            .unwrap_or_default(),
    );
    let proxy = signal(
        profile
            .as_ref()
            .map(|p| p.proxy.clone())
            .unwrap_or_default(),
    );
    let max_concurrent = signal(
        profile
            .as_ref()
            .map(|p| nookmoor_core::models::clamp_max_concurrent(p.max_concurrent).to_string())
            .unwrap_or_else(|| "5".to_string()),
    );
    let env = signal(
        profile
            .as_ref()
            .map(|p| {
                p.env
                    .iter()
                    .map(|env| (env.key.clone(), env.value.clone()))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default(),
    );
    let accent = signal(
        profile
            .as_ref()
            .map(|p| p.accent.clone())
            .unwrap_or_else(|| "lime".to_string()),
    );
    let enabled = signal(profile.as_ref().map(|p| p.enabled).unwrap_or(true));
    let is_default = signal(
        editing_id
            .as_deref()
            .map(|id| app.with_data(|data| data.settings.default_model_id.as_deref() == Some(id)))
            .unwrap_or(false),
    );
    let preset_key = signal(None::<&'static str>);
    let name_error = signal(false);
    let command_error = signal(false);
    let testing = signal(false);
    let saving = signal(false);
    let test_result = signal(None::<Result<AgentTestResult, String>>);
    let test_revision = stored(0u64);
    let invalidate_test = std::rc::Rc::new(move || {
        test_revision.with(|revision| *revision += 1);
        test_result.set(None);
    });
    let closing = signal(false);
    let modal_motion = crate::ui::controls::enter_motion(210.0, 8.0);
    let request_close = move || {
        if closing.get_untracked() {
            return;
        }
        closing.set(true);
        controls::play_exit(&modal_motion, 210.0, 8.0, move || {
            ui.close_profile_modal();
        });
    };

    let build_current = std::rc::Rc::new({
        let editing_id = editing_id.clone();
        let existing = existing.clone();
        move || {
            build_profile(
                existing.as_ref(),
                editing_id.as_deref(),
                &name.with_untracked(|value| value.clone()),
                &description.with_untracked(|value| value.clone()),
                &command.with_untracked(|value| value.clone()),
                &args.with_untracked(|value| value.clone()),
                &proxy.with_untracked(|value| value.clone()),
                &max_concurrent.with_untracked(|value| value.clone()),
                &env.with_untracked(|rows| rows.clone()),
                &accent.with_untracked(|value| value.clone()),
                enabled.get_untracked(),
            )
        }
    });

    let run_test = {
        let build_current = build_current.clone();
        move || {
            if testing.get_untracked() || saving.get_untracked() {
                return;
            }
            if command.with_untracked(|value| value.trim().is_empty()) {
                command_error.set(true);
                return;
            }
            command_error.set(false);
            testing.set(true);
            test_result.set(None);
            let revision = test_revision.with(|revision| *revision);
            let profile = build_current();
            app.run_with(
                move |core| async move { core.test_profile(profile).await },
                move |_, result| {
                    testing.set(false);
                    if test_revision.with(|current| *current) == revision {
                        test_result.set(Some(result));
                    }
                },
            );
        }
    };

    let save = {
        let build_current = build_current.clone();
        move || {
            if saving.get_untracked() {
                return;
            }
            let name_ok = !name.with_untracked(|value| value.trim().is_empty());
            let command_ok = !command.with_untracked(|value| value.trim().is_empty());
            name_error.set(!name_ok);
            command_error.set(!command_ok);
            if !name_ok || !command_ok {
                return;
            }
            saving.set(true);
            test_result.set(None);
            let profile = build_current();
            let profile_id = profile.id.clone();
            let display_name = profile.name.clone();
            let make_default = is_default.get_untracked();
            let previous_default = app.with_data(|data| data.settings.default_model_id.clone());
            let current_settings = app.with_data(|data| data.settings.clone());
            app.run_with(
                move |core| async move {
                    let next = core.save_profile_shared(profile).await?;
                    let desired = resolve_default_after_save(
                        previous_default.as_deref(),
                        &next.profiles,
                        &profile_id,
                        make_default,
                    );
                    if desired != previous_default {
                        core.save_settings_shared(Settings {
                            default_model_id: desired,
                            ..current_settings.clone()
                        })
                        .await
                    } else {
                        Ok(next)
                    }
                },
                move |store, result| {
                    saving.set(false);
                    match result {
                        Ok(data) => {
                            store.apply_shared_snapshot(data);
                            store.notify(
                                if editing {
                                    store.t("model.updated")
                                } else {
                                    store.t_with("model.added", &[("name", &display_name)])
                                },
                                if editing {
                                    store.t("model.nextSession")
                                } else {
                                    store.t("model.pickHint")
                                },
                                NoticeTone::Success,
                            );
                            request_close();
                        }
                        Err(raw) => {
                            store.notify(
                                store.t("model.saveFailed"),
                                i18n::error_message(store.locale(), &raw),
                                NoticeTone::Error,
                            );
                        }
                    }
                },
            );
        }
    };

    let confirm_delete = move || {
        let Some(id) = editing_id.clone() else {
            return;
        };
        let display_name = name.with_untracked(|value| value.trim().to_string());
        let can_delete = app.with_data(|data| data.profiles.len() > 1);
        if !can_delete {
            return;
        }
        let mut request = ConfirmRequest {
            title: LocalizedText::with("settings.deleteQuestion", &[("name", &display_name)]),
            message: LocalizedText::key("settings.deleteWarning"),
            confirm_label: Some(LocalizedText::key("settings.delete")),
            cancel_label: None,
            tone: ConfirmTone::Danger,
            on_confirm: std::rc::Rc::new(|| {}),
        };
        request.on_confirm = std::rc::Rc::new(move || {
            let id = id.clone();
            let display_name = display_name.clone();
            app.run_with(
                move |core| async move { core.delete_profile_shared(id).await },
                move |store, result| match result {
                    Ok(data) => {
                        store.apply_shared_snapshot(data);
                        store.notify(
                            store.t("settings.deleted"),
                            display_name.clone(),
                            NoticeTone::Success,
                        );
                        request_close();
                    }
                    Err(raw) => {
                        store.notify(
                            store.t("settings.deleteFailed"),
                            i18n::error_message(store.locale(), &raw),
                            NoticeTone::Error,
                        );
                    }
                },
            );
        });
        ui.confirm(request);
    };

    let title = if editing {
        profile
            .as_ref()
            .map(|profile| app.t_with("common.editNamed", &[("name", &profile.name)]))
            .unwrap_or_else(|| app.t("settings.edit"))
    } else {
        app.t("model.add")
    };

    nsh_base::dialog()
        .animation(ModalAnimation::Fade)
        .on_cancel(request_close)
        .flex_1()
        .items_center()
        .justify_center()
        .bg(tokens::overlay())
        .child(
            view()
                .w(px(720.0))
                .max_w(relative(0.92))
                .h(px(700.0))
                .max_h(relative(0.9))
                .flex_col()
                .rounded(px(24.0))
                .border_1()
                .border_color(move || theme().border)
                .bg(move || theme().card)
                .shadow_lg()
                .overflow_hidden()
                .bind_motion(&modal_motion)
                .child(
                    view()
                        .flex_shrink_0()
                        .flex_row()
                        .items_start()
                        .justify_between()
                        .gap(px(12.0))
                        .pl(px(24.0))
                        .pr(px(20.0))
                        .pt(px(20.0))
                        .pb(px(16.0))
                        .border_b_1()
                        .border_color(tokens::line_soft())
                        .bg_linear_to_b()
                        .gradient_from(move || theme().popover)
                        .gradient_to(move || theme().card)
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(12.0))
                                .flex_1()
                                .min_w(px(0.0))
                                .child(
                                    view()
                                        .flex_none()
                                        .size(px(42.0))
                                        .items_center()
                                        .justify_center()
                                        .rounded(px(13.0))
                                        .border_1()
                                        .border_color(tokens::lime_line())
                                        .bg(tokens::lime_100())
                                        .text_color(tokens::lime_text())
                                        .child(icon(IconName::ShieldCheck, 21.0)),
                                )
                                .child(
                                    view()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .gap(px(2.0))
                                        .child(
                                            text(title)
                                                .text_size(px(19.0))
                                                .line_height(px(24.7))
                                                .font_weight(FontWeight(780))
                                                .letter_spacing(px(-0.475))
                                                .text_color(tokens::heading())
                                                .number_of_lines(1),
                                        )
                                        .child(
                                            text(move || app.t("model.description"))
                                                .text_size(px(12.5))
                                                .line_height(px(18.75))
                                                .text_color(tokens::text_muted()),
                                        ),
                                ),
                        )
                        .child(controls::icon_button_label(
                            icon(IconName::Close, 19.0),
                            move || app.t("common.close"),
                            request_close,
                        )),
                )
                .child(
                    scroll()
                        .wheel_line_height(px(36.0))
                        .flex_1()
                        .min_h(px(0.0))
                        .child(
                            view()
                                .flex_col()
                                .gap(px(16.0))
                                .px(px(24.0))
                                .pt(px(18.0))
                                .pb(px(20.0))
                                .child(presets_row(
                                    app,
                                    name,
                                    description,
                                    command,
                                    args,
                                    accent,
                                    enabled,
                                    preset_key,
                                    invalidate_test.clone(),
                                ))
                                .child(
                                    view()
                                        .flex_row()
                                        .items_start()
                                        .gap(px(14.0))
                                        .child(
                                            view()
                                                .flex_1()
                                                .min_w(px(0.0))
                                                .child(field_label_required(move || {
                                                    app.t("model.name")
                                                }))
                                                .child(profile_input(
                                                    app.t("model.nameExample"),
                                                    name,
                                                    invalidate_test.clone(),
                                                    false,
                                                    move || name_error.get(),
                                                ))
                                                .child(when(
                                                    move || name_error.get(),
                                                    move || {
                                                        field_error(move || {
                                                            app.t("model.nameRequired")
                                                        })
                                                    },
                                                )),
                                        )
                                        .child(
                                            view()
                                                .flex_1()
                                                .min_w(px(0.0))
                                                .child(field_label(move || app.t("model.color")))
                                                .child(
                                                    view()
                                                        .h(px(40.0))
                                                        .items_start()
                                                        .justify_center()
                                                        .child(accent_row(app, accent)),
                                                ),
                                        ),
                                )
                                .child(
                                    view()
                                        .flex_col()
                                        .child(field_label(move || app.t("model.summary")))
                                        .child(profile_input(
                                            app.t("model.summaryHint"),
                                            description,
                                            invalidate_test.clone(),
                                            false,
                                            || false,
                                        )),
                                )
                                .child(acp_config_box(
                                    app,
                                    command,
                                    args,
                                    proxy,
                                    env,
                                    invalidate_test.clone(),
                                    command_error,
                                ))
                                .child(
                                    view()
                                        .flex_row()
                                        .items_stretch()
                                        .gap(px(10.0))
                                        .child(s::checkbox_card(
                                            app,
                                            "model.enable",
                                            "model.enableInfo",
                                            enabled,
                                        ))
                                        .child(s::checkbox_card(
                                            app,
                                            "model.setDefault",
                                            "model.defaultInfo",
                                            is_default,
                                        )),
                                )
                                .child(
                                    view()
                                        .flex_col()
                                        .child(field_label_note(
                                            move || app.t("model.limit"),
                                            move || app.t("model.limitInfo"),
                                        ))
                                        .child(view().w(px(160.0)).child(profile_input(
                                            "5".to_string(),
                                            max_concurrent,
                                            std::rc::Rc::new(|| {}),
                                            false,
                                            || false,
                                        ))),
                                )
                                .child(when(
                                    move || test_result.get().is_some(),
                                    move || match test_result.get() {
                                        Some(result) => {
                                            test_result_block(app, &result).into_element()
                                        }
                                        None => view().into_element(),
                                    },
                                )),
                        ),
                )
                .child(
                    view()
                        .flex_shrink_0()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .flex_wrap()
                        .gap(px(12.0))
                        .pl(px(24.0))
                        .pr(px(20.0))
                        .pt(px(13.0))
                        .pb(px(14.0))
                        .border_t_1()
                        .border_color(tokens::line_soft())
                        .bg(move || theme().card)
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .flex_wrap()
                                .gap(px(8.0))
                                .child(when(
                                    move || {
                                        editing && app.with_data(|data| data.profiles.len() > 1)
                                    },
                                    {
                                        let confirm_delete = std::rc::Rc::new(confirm_delete);
                                        move || {
                                            let confirm_delete = confirm_delete.clone();
                                            s::action_icon_button(
                                                icon(IconName::Delete, 15.0),
                                                move || app.t("settings.delete"),
                                                ButtonVariant::QuietDanger,
                                                false,
                                                || false,
                                                move || confirm_delete(),
                                            )
                                        }
                                    },
                                ))
                                .child(s::action_icon_button(
                                    icon(IconName::ShieldCheck, 15.0),
                                    move || {
                                        if testing.get() {
                                            app.t("model.connecting")
                                        } else {
                                            app.t("model.test")
                                        }
                                    },
                                    ButtonVariant::Secondary,
                                    false,
                                    move || testing.get() || saving.get(),
                                    run_test,
                                )),
                        )
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .child(controls::button(
                                    move || app.t("common.cancel"),
                                    ButtonVariant::Secondary,
                                    request_close,
                                ))
                                .child(controls::button_disabled(
                                    move || {
                                        if editing {
                                            app.t("common.saveChanges")
                                        } else {
                                            app.t("model.add")
                                        }
                                    },
                                    ButtonVariant::Primary,
                                    move || saving.get(),
                                    save,
                                )),
                        ),
                ),
        )
}

fn field_label(label: impl IntoReactive<SharedString>) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .pb(px(7.0))
        .child(
            text(label)
                .text_size(px(12.5))
                .line_height(px(17.0))
                .font_weight(FontWeight(650))
                .text_color(tokens::text_2()),
        )
}

fn field_label_required(label: impl IntoReactive<SharedString>) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .pb(px(7.0))
        .child(
            text(label)
                .text_size(px(12.5))
                .line_height(px(17.0))
                .font_weight(FontWeight(650))
                .text_color(tokens::text_2()),
        )
        .child(
            text("*")
                .text_size(px(12.5))
                .line_height(px(17.0))
                .font_weight(FontWeight(650))
                .text_color(tokens::warning_strong()),
        )
}

fn field_label_note(
    label: impl IntoReactive<SharedString>,
    note: impl IntoReactive<SharedString>,
) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .pb(px(7.0))
        .child(
            text(label)
                .text_size(px(12.5))
                .line_height(px(17.0))
                .font_weight(FontWeight(650))
                .text_color(tokens::text_2()),
        )
        .child(
            text(note)
                .text_size(px(11.5))
                .line_height(px(16.0))
                .font_weight(FontWeight(500))
                .text_color(tokens::text_faint())
                .text_right(),
        )
}

fn field_error(message: impl IntoReactive<SharedString>) -> impl IntoElement {
    view().pt(px(5.0)).child(
        text(message)
            .text_size(px(11.5))
            .line_height(px(16.0))
            .font_weight(FontWeight(550))
            .text_color(tokens::danger()),
    )
}

fn style_form_input(input: Input, mono: bool, error: impl Fn() -> bool + 'static) -> Input {
    let error_border = std::rc::Rc::new(error);
    let error_bg = error_border.clone();
    let styled = input
        .w_full()
        .h(px(40.0))
        .px(px(12.0))
        .text_size(if mono { px(12.5) } else { px(13.5) })
        .text_color(move || theme().foreground)
        .rounded(px(12.0))
        .border_1()
        .border_color(move || {
            if error_border() {
                tokens::danger_line()()
            } else {
                theme().border
            }
        })
        .bg(move || {
            if error_bg() {
                tokens::danger_bg()()
            } else {
                theme().card
            }
        })
        .hover(|s| s.border_color(tokens::line_strong()))
        .focus(|s| s.border_color(tokens::moss_500()))
        .placeholder_color(move || color(tokens::text_faint()()))
        .caret_color(move || color(tokens::moss_500()()));
    if mono {
        styled.font_family(s::mono_style())
    } else {
        styled
    }
}

fn profile_input(
    placeholder: String,
    value: Signal<String>,
    on_edit: std::rc::Rc<dyn Fn()>,
    mono: bool,
    error: impl Fn() -> bool + 'static,
) -> impl IntoElement {
    let on_edit = on_edit.clone();
    let input = nsh_base::input()
        .bind_text(
            move || value.get(),
            move |text: &str| {
                value.set(text.to_owned());
                on_edit();
            },
        )
        .placeholder(placeholder);
    style_form_input(input, mono, error)
}

fn profile_textarea(
    placeholder: &'static str,
    value: Signal<String>,
    on_edit: std::rc::Rc<dyn Fn()>,
) -> impl IntoElement {
    nsh_base::input()
        .multiline(true)
        .bind_text(
            move || value.get(),
            move |text: &str| {
                value.set(text.to_owned());
                on_edit();
            },
        )
        .placeholder(placeholder)
        .w_full()
        .min_h(px(82.0))
        .px(px(12.0))
        .py(px(10.0))
        .text_size(px(12.5))
        .line_height(px(20.0))
        .font_family(s::mono_style())
        .text_color(move || theme().foreground)
        .rounded(px(12.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .hover(|s| s.border_color(tokens::line_strong()))
        .focus(|s| s.border_color(tokens::moss_500()))
        .placeholder_color(move || color(tokens::text_faint()()))
        .caret_color(move || color(tokens::moss_500()()))
}

fn env_input(
    label: String,
    placeholder: String,
    value: impl Fn() -> String + 'static,
    on_change: impl Fn(String) + 'static,
) -> impl IntoElement {
    nsh_base::input()
        .label(label)
        .bind_text(value, move |text: &str| on_change(text.to_string()))
        .placeholder(placeholder)
        .w_full()
        .h(px(36.0))
        .px(px(12.0))
        .text_size(px(12.0))
        .text_color(move || theme().foreground)
        .rounded(px(12.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .hover(|s| s.border_color(tokens::line_strong()))
        .focus(|s| s.border_color(tokens::moss_500()))
        .placeholder_color(move || color(tokens::text_faint()()))
        .caret_color(move || color(tokens::moss_500()()))
        .font_family(s::mono_style())
}

#[allow(clippy::too_many_arguments)]
fn presets_row(
    app: AppStore,
    name: Signal<String>,
    description: Signal<String>,
    command: Signal<String>,
    args: Signal<String>,
    accent: Signal<String>,
    enabled: Signal<bool>,
    preset_key: Signal<Option<&'static str>>,
    on_edit: std::rc::Rc<dyn Fn()>,
) -> impl IntoElement {
    view()
        .flex_col()
        .child(field_label_note(
            move || app.t("model.quickFill"),
            move || app.t("model.presetNote"),
        ))
        .child(view().flex_row().flex_wrap().gap(px(6.0)).child(each(
            move || MODEL_PRESETS.iter().collect::<Vec<_>>(),
            |preset| preset.key,
            move |preset, _| {
                let preset = preset.get_untracked();
                let label = preset_label(app, preset);
                let initial = label.chars().next().unwrap_or('?').to_string();
                let on_edit = on_edit.clone();
                let apply = move || {
                    name.set(preset_name(app, preset));
                    description.set(app.t(preset.description_key));
                    command.set(preset.command.to_string());
                    args.set(preset.args.join("\n"));
                    accent.set(preset.accent.to_string());
                    enabled.set(true);
                    preset_key.set(Some(preset.key));
                    on_edit();
                };
                nsh_base::button()
                    .cursor_pointer()
                    .on_press(apply)
                    .h(px(32.0))
                    .pl(px(5.0))
                    .pr(px(10.0))
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .rounded(px(10.0))
                    .border_1()
                    .border_color(move || {
                        if preset_key.get() == Some(preset.key) {
                            tokens::moss_500()()
                        } else {
                            theme().border
                        }
                    })
                    .bg(move || {
                        if preset_key.get() == Some(preset.key) {
                            theme().popover
                        } else {
                            tokens::surface_2()()
                        }
                    })
                    .hover(|s| {
                        s.bg(tokens::panel_hover())
                            .border_color(tokens::line_strong())
                    })
                    .focus_visible(|s| {
                        s.outline(px(2.0))
                            .outline_offset(px(2.0))
                            .outline_color(tokens::moss_500())
                    })
                    .child(controls::icon_tile(
                        text(initial)
                            .text_size(px(10.5))
                            .line_height(px(13.0))
                            .font_weight(FontWeight(800))
                            .text_color(tokens::accent_fg(preset.accent)),
                        preset.accent,
                        22.0,
                        7.0,
                    ))
                    .child(
                        text(label)
                            .text_size(px(12.0))
                            .line_height(px(16.0))
                            .font_weight(FontWeight(650))
                            .text_color(tokens::text_2()),
                    )
            },
        )))
}

fn preset_label(app: AppStore, preset: &Preset) -> String {
    preset
        .label_key
        .map(|key| app.t(key))
        .unwrap_or_else(|| preset.label.to_string())
}

fn preset_name(app: AppStore, preset: &Preset) -> String {
    preset
        .name_key
        .map(|key| app.t(key))
        .unwrap_or_else(|| preset.name.to_string())
}

#[allow(clippy::too_many_arguments)]
fn acp_config_box(
    app: AppStore,
    command: Signal<String>,
    args: Signal<String>,
    proxy: Signal<String>,
    env: Signal<Vec<(String, String)>>,
    on_edit: std::rc::Rc<dyn Fn()>,
    command_error: Signal<bool>,
) -> impl IntoElement {
    view()
        .flex_col()
        .px(px(14.0))
        .pt(px(14.0))
        .pb(px(15.0))
        .rounded(px(16.0))
        .border_1()
        .border_color(tokens::line_soft())
        .bg(tokens::surface_2())
        .child(
            view()
                .flex_row()
                .items_start()
                .gap(px(9.0))
                .pb(px(12.0))
                .child(
                    view()
                        .flex_none()
                        .h(px(24.0))
                        .px(px(8.0))
                        .items_center()
                        .justify_center()
                        .rounded(px(8.0))
                        .bg(tokens::ink_900())
                        .child(
                            text("ACP")
                                .text_size(px(10.5))
                                .line_height(px(13.0))
                                .font_weight(FontWeight(800))
                                .letter_spacing(px(1.05))
                                .text_color(tokens::lime_300()),
                        ),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap(px(2.0))
                        .child(
                            text(move || app.t("model.launch"))
                                .text_size(px(13.0))
                                .line_height(px(17.0))
                                .font_weight(FontWeight(700))
                                .text_color(move || theme().foreground),
                        )
                        .child(
                            text(move || app.t("model.launchInfo"))
                                .text_size(px(11.5))
                                .line_height(px(17.25))
                                .text_color(tokens::text_muted()),
                        ),
                ),
        )
        .child(
            view()
                .flex_row()
                .items_start()
                .gap(px(14.0))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(field_label_required(move || app.t("model.command")))
                        .child(profile_input(
                            "opencode / npx / node / /usr/local/bin/agent".to_string(),
                            command,
                            on_edit.clone(),
                            true,
                            move || command_error.get(),
                        ))
                        .child(when(
                            move || command_error.get(),
                            move || field_error(move || app.t("model.commandRequired")),
                        )),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(field_label_note(
                            move || app.t("model.args"),
                            move || app.t("model.onePerLine"),
                        ))
                        .child(profile_textarea("acp\n--port 0", args, on_edit.clone())),
                ),
        )
        .child(
            view()
                .flex_col()
                .pt(px(14.0))
                .child(field_label_note(
                    move || app.t("model.proxy"),
                    move || app.t("model.proxyOnly"),
                ))
                .child(profile_input(
                    app.t("model.proxyExample"),
                    proxy,
                    on_edit.clone(),
                    true,
                    || false,
                ))
                .child(
                    text(move || {
                        app.t_with(
                            "model.proxyHint",
                            &[("variables", "HTTP_PROXY HTTPS_PROXY ALL_PROXY")],
                        )
                    })
                    .pt(px(6.0))
                    .text_size(px(11.5))
                    .line_height(px(17.3))
                    .text_color(tokens::text_faint()),
                ),
        )
        .child(
            view()
                .flex_col()
                .pt(px(14.0))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .pb(px(7.0))
                        .child(
                            text(move || app.t("model.env"))
                                .text_size(px(12.5))
                                .line_height(px(17.0))
                                .font_weight(FontWeight(650))
                                .text_color(tokens::text_2()),
                        )
                        .child(
                            nsh_base::button()
                                .cursor_pointer()
                                .on_press(move || {
                                    env.update(|rows| rows.push((String::new(), String::new())))
                                })
                                .flex_row()
                                .items_center()
                                .gap(px(4.0))
                                .px(px(4.0))
                                .py(px(2.0))
                                .rounded(px(6.0))
                                .hover(|s| s.bg(tokens::moss_100()))
                                .focus_visible(|s| {
                                    s.outline(px(2.0))
                                        .outline_offset(px(2.0))
                                        .outline_color(tokens::moss_500())
                                })
                                .child(icon(IconName::Add, 13.0).text_color(tokens::moss_700()))
                                .child(
                                    text(move || app.t("model.addEnv"))
                                        .text_size(px(11.5))
                                        .line_height(px(15.0))
                                        .font_weight(FontWeight(650))
                                        .text_color(tokens::moss_700()),
                                ),
                        ),
                )
                .child(when(
                    move || env.with(|rows| rows.is_empty()),
                    move || {
                        view()
                            .px(px(10.0))
                            .py(px(9.0))
                            .rounded(px(10.0))
                            .border_1()
                            .border_dashed()
                            .border_color(tokens::line_strong())
                            .bg(move || theme().card)
                            .child(
                                text(move || app.t("model.noEnv"))
                                    .text_size(px(12.0))
                                    .line_height(px(17.0))
                                    .text_color(tokens::text_faint()),
                            )
                    },
                ))
                .child(when(move || env.with(|rows| !rows.is_empty()), {
                    let on_edit = on_edit.clone();
                    move || {
                        let row_edit = on_edit.clone();
                        view().flex_col().gap(px(6.0)).child(each(
                            move || (0..env.with(|rows| rows.len())).collect::<Vec<_>>(),
                            |index| *index,
                            move |index, _| {
                                let index = index.get_untracked();
                                let key_edit = row_edit.clone();
                                let value_edit = row_edit.clone();
                                let remove_edit = row_edit.clone();
                                let key_value = move || {
                                    env.with(|rows| {
                                        rows.get(index).map(|row| row.0.clone()).unwrap_or_default()
                                    })
                                };
                                let value_value = move || {
                                    env.with(|rows| {
                                        rows.get(index).map(|row| row.1.clone()).unwrap_or_default()
                                    })
                                };
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        view().w(relative(0.4)).flex_none().min_w(px(0.0)).child(
                                            env_input(
                                                format!("{} {}", app.t("model.envName"), index + 1),
                                                app.t("model.envName"),
                                                key_value,
                                                move |text| {
                                                    env.update(|rows| {
                                                        if let Some(row) = rows.get_mut(index) {
                                                            row.0 = text;
                                                        }
                                                    });
                                                    key_edit();
                                                },
                                            ),
                                        ),
                                    )
                                    .child(view().flex_1().min_w(px(0.0)).child(env_input(
                                        format!("{} {}", app.t("model.envValue"), index + 1),
                                        app.t("model.envValue"),
                                        value_value,
                                        move |text| {
                                            env.update(|rows| {
                                                if let Some(row) = rows.get_mut(index) {
                                                    row.1 = text;
                                                }
                                            });
                                            value_edit();
                                        },
                                    )))
                                    .child(controls::icon_button_label(
                                        icon(IconName::Delete, 15.0),
                                        move || app.t("model.removeEnv"),
                                        move || {
                                            env.update(|rows| {
                                                if index < rows.len() {
                                                    rows.remove(index);
                                                }
                                            });
                                            remove_edit();
                                        },
                                    ))
                            },
                        ))
                    }
                })),
        )
}

fn accent_row(app: AppStore, accent: Signal<String>) -> impl IntoElement {
    view().flex_row().flex_wrap().gap(px(6.0)).child(each(
        move || s::ACCENTS.to_vec(),
        |accent| *accent,
        move |key, _| {
            let key: &'static str = key.get_untracked();
            nsh_base::button()
                .cursor_pointer()
                .accessibility_label(move || {
                    Some(SharedString::from(app.t(&format!("color.{key}"))))
                })
                .on_press(move || accent.set(key.to_string()))
                .size(px(28.0))
                .items_center()
                .justify_center()
                .rounded(px(9.0))
                .border_2()
                .border_color(move || {
                    if accent.with(|accent| accent.as_str() == key) {
                        tokens::heading()()
                    } else {
                        AdaptiveColor::TRANSPARENT
                    }
                })
                .hover(|s| s.bg(tokens::hover_bg()))
                .focus_visible(|s| {
                    s.outline(px(2.0))
                        .outline_offset(px(2.0))
                        .outline_color(tokens::moss_500())
                })
                .child(
                    view()
                        .size_full()
                        .items_center()
                        .justify_center()
                        .rounded(px(7.0))
                        .bg(token_bg(key))
                        .child(when(
                            move || accent.with(|accent| accent.as_str() == key),
                            move || {
                                text("✓")
                                    .text_size(px(13.0))
                                    .line_height(px(16.0))
                                    .font_weight(FontWeight(800))
                                    .text_color(token_fg(key))
                            },
                        )),
                )
        },
    ))
}

fn token_bg(accent: &'static str) -> impl Fn() -> AdaptiveColor {
    let (bg, _) = s::accent_pair(accent);
    move || theme().color(bg).unwrap_or(theme().foreground)
}

fn token_fg(accent: &'static str) -> impl Fn() -> AdaptiveColor {
    let (_, fg) = s::accent_pair(accent);
    move || theme().color(fg).unwrap_or(theme().foreground)
}

/// Success / failure block for a finished `test_profile` call.
pub(super) fn test_result_block(
    app: AppStore,
    result: &Result<AgentTestResult, String>,
) -> AnyElement {
    match result {
        Ok(test) if test.ok => {
            let info = test.agent_info.as_ref();
            let lookup = |key: &str| {
                info.and_then(|value| value.get(key))
                    .and_then(serde_json::Value::as_str)
                    .filter(|value| !value.is_empty())
            };
            let agent_name = lookup("title").or_else(|| lookup("name")).unwrap_or("—");
            let version = lookup("version").unwrap_or_default();
            let duration = crate::domain::format::format_duration(Some(test.duration_ms));
            let caps = test.capabilities.as_ref();
            let resumable = caps
                .as_ref()
                .and_then(|value| value.get("loadSession"))
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
            let images = caps
                .as_ref()
                .and_then(|value| value.pointer("/promptCapabilities/image"))
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
            let title = format!(
                "{} {}{}",
                app.t("model.connected"),
                agent_name,
                if version.is_empty() {
                    String::new()
                } else {
                    format!(" {version}")
                }
            );
            let mut detail = format!(
                "{}{} {} {}",
                app.t("model.protocol"),
                test.protocol_version.unwrap_or(1),
                app.t("model.handshake"),
                if duration.is_empty() {
                    "—"
                } else {
                    &duration
                }
            );
            if resumable {
                detail.push_str(&app.t("model.resumable"));
            }
            if images {
                detail.push_str(&app.t("model.images"));
            }
            view()
                .flex_row()
                .items_start()
                .gap(px(9.0))
                .px(px(12.0))
                .py(px(10.0))
                .rounded(px(13.0))
                .border_1()
                .border_color(tokens::success_line())
                .bg(s::tok("test-ok-bg"))
                .child(
                    view()
                        .flex_none()
                        .pt(px(1.0))
                        .text_color(s::tok("test-ok-fg"))
                        .child(icon(IconName::CircleCheck, 18.0)),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap(px(2.0))
                        .child(
                            text(title)
                                .text_size(px(12.5))
                                .line_height(px(19.4))
                                .font_weight(FontWeight(700))
                                .text_color(s::tok("test-ok-fg")),
                        )
                        .child(
                            text(detail)
                                .text_size(px(12.0))
                                .line_height(px(18.6))
                                .text_color(s::tok("test-ok-fg")),
                        ),
                )
                .into_element()
        }
        Ok(test) => {
            let message = test
                .error
                .as_deref()
                .map(|error| i18n::error_message(app.locale(), error))
                .unwrap_or_else(|| app.t("model.handshakeFailed"));
            let stderr_tail = test
                .stderr_tail
                .clone()
                .filter(|value| !value.trim().is_empty());
            error_test_result(app, message, stderr_tail).into_element()
        }
        Err(error) => {
            error_test_result(app, i18n::error_message(app.locale(), error), None).into_element()
        }
    }
}

fn error_test_result(
    app: AppStore,
    message: String,
    stderr_tail: Option<String>,
) -> impl IntoElement {
    view()
        .flex_row()
        .items_start()
        .gap(px(9.0))
        .px(px(12.0))
        .py(px(10.0))
        .rounded(px(13.0))
        .border_1()
        .border_color(tokens::danger_line())
        .bg(s::tok("test-err-bg"))
        .child(
            view()
                .flex_none()
                .pt(px(1.0))
                .text_color(s::tok("test-err-fg"))
                .child(icon(IconName::Warning, 18.0)),
        )
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .gap(px(2.0))
                .child(
                    text(move || app.t("model.connectionFailed"))
                        .text_size(px(12.5))
                        .line_height(px(19.4))
                        .font_weight(FontWeight(700))
                        .text_color(s::tok("test-err-fg")),
                )
                .child(
                    text(message)
                        .text_size(px(12.0))
                        .line_height(px(18.6))
                        .text_color(s::tok("test-err-fg")),
                )
                .child(when(
                    {
                        let stderr_tail = stderr_tail.clone();
                        move || stderr_tail.is_some()
                    },
                    move || {
                        let stderr = stderr_tail.clone().unwrap_or_default();
                        view()
                            .pt(px(5.0))
                            .px(px(9.0))
                            .py(px(8.0))
                            .rounded(px(8.0))
                            .bg(move || theme().card)
                            .font_family(s::mono_style())
                            .child(
                                text(stderr)
                                    .text_size(px(11.0))
                                    .line_height(px(17.0))
                                    .text_color(s::tok("test-err-fg")),
                            )
                    },
                )),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(id: &str, enabled: bool) -> AgentProfile {
        AgentProfile {
            id: id.to_string(),
            name: id.to_string(),
            enabled,
            ..Default::default()
        }
    }

    #[test]
    fn parses_concurrency_like_the_legacy_form() {
        assert_eq!(parse_concurrency("8"), 8);
        assert_eq!(parse_concurrency("3.6"), 4);
        assert_eq!(parse_concurrency("0"), 5);
        assert_eq!(parse_concurrency("-2"), 5);
        assert_eq!(parse_concurrency("abc"), 5);
        assert_eq!(parse_concurrency(""), 5);
        assert_eq!(parse_concurrency("100"), 64);
        assert_eq!(parse_concurrency("1"), 1);
    }

    #[test]
    fn resolves_default_model_after_save() {
        let profiles = vec![profile("a", true), profile("b", true), profile("c", false)];
        // New default: the saved profile wins.
        assert_eq!(
            resolve_default_after_save(Some("a"), &profiles, "b", true),
            Some("b".to_string())
        );
        // Unrelated save keeps the current default.
        assert_eq!(
            resolve_default_after_save(Some("a"), &profiles, "b", false),
            Some("a".to_string())
        );
        // Unchecking the default reassigns to the first other enabled model.
        assert_eq!(
            resolve_default_after_save(Some("b"), &profiles, "b", false),
            Some("a".to_string())
        );
        // Falls back to any other profile when nothing else is enabled.
        let only = vec![profile("solo", true)];
        assert_eq!(
            resolve_default_after_save(Some("solo"), &only, "solo", false),
            None
        );
    }

    #[test]
    fn build_profile_trims_and_splits_fields() {
        let built = build_profile(
            None,
            None,
            "  Codex ",
            " desc ",
            " codex-acp ",
            "acp\n\n --port 0 \n",
            " http://127.0.0.1:7890 ",
            "9",
            &[
                (" A ".to_string(), "1".to_string()),
                (String::new(), "skip".to_string()),
            ],
            "sky",
            true,
        );
        assert_eq!(built.name, "Codex");
        assert_eq!(built.command, "codex-acp");
        assert_eq!(built.args, vec!["acp", "--port 0"]);
        assert_eq!(built.env.len(), 1);
        assert_eq!(built.env[0].key, "A");
        assert_eq!(built.max_concurrent, 9);
        assert!(built.id.starts_with("profile_"));
        assert!(built.created_at.len() > 10);
    }

    #[test]
    fn presets_cover_the_nine_supported_agents() {
        assert_eq!(MODEL_PRESETS.len(), 9);
        let keys = MODEL_PRESETS
            .iter()
            .map(|preset| preset.key)
            .collect::<Vec<_>>();
        for key in [
            "opencode",
            "codex",
            "claude",
            "gemini",
            "kimi",
            "minimax",
            "antigravity",
            "qwen",
            "goose",
        ] {
            assert!(keys.contains(&key), "{key} missing");
        }
        for preset in MODEL_PRESETS {
            assert!(!preset.command.is_empty());
            assert!(s::ACCENTS.contains(&preset.accent));
        }
    }
}
