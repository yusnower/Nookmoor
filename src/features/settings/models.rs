//! Models & agents tab: dark ACP hero, profile cards (enable/disable,
//! concurrency, connection test, usage/quota panel, edit/copy/delete menu)
//! and the "about agents" note.

use std::collections::HashMap;

use chrono::Utc;
use nookmoor_core::models::{AgentProfile, AgentTestResult, ProfileQuota, QuotaMeter, Settings};
use nsh_base::theme;
use nsh_core::prelude::*;

use crate::domain::format::format_relative_time;
use crate::domain::usage::{
    collect_profile_usage, flatten_quota_meters, format_quota_amount, format_remaining_percent,
    format_reset_at, format_usage_totals, meter_remaining_percent, pool_state_label,
    profile_description, quota_meter_label, quota_meter_tone, quota_window_label, QuotaTone,
};
use crate::state::i18n;
use crate::state::ui::{ConfirmRequest, ConfirmTone, LocalizedText};
use crate::state::{AppStore, NoticeTone, UiStore};
use crate::ui::controls::{self, ButtonVariant};
use crate::ui::icons::{brand_mark, icon, IconName};
use crate::ui::theme as tokens;

use super::profile_form::{parse_concurrency, test_result_block, MODEL_PRESETS};
use super::ui as s;

#[derive(Clone, Default, PartialEq)]
struct CardTestState {
    loading: bool,
    result: Option<Result<AgentTestResult, String>>,
}

#[derive(Clone, Copy)]
struct ModelsState {
    card_tests: Signal<HashMap<String, CardTestState>>,
    usage_open: Signal<Vec<String>>,
    usage_loading: Signal<Vec<String>>,
    usage_errors: Signal<HashMap<String, String>>,
    toggling: Signal<Option<String>>,
    menu_open: Signal<Option<String>>,
    concurrency_drafts: Signal<HashMap<String, String>>,
}

fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

/// `command` + `args` as a single display string.
pub(super) fn command_of(profile: &AgentProfile) -> String {
    if profile.command.is_empty() {
        return String::new();
    }
    let mut parts = vec![profile.command.clone()];
    parts.extend(profile.args.iter().cloned());
    parts.join(" ")
}

/// `http://127.0.0.1:7890/` → `127.0.0.1:7890`.
pub(super) fn proxy_host(proxy: &str) -> String {
    let trimmed = proxy.trim();
    let without_scheme = trimmed
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(trimmed);
    without_scheme.trim_end_matches('/').to_string()
}

/// When the profile that is the default gets disabled or deleted, the
/// default moves to the first other enabled profile (any other as fallback).
pub(super) fn fallback_default(profiles: &[AgentProfile], excluded_id: &str) -> Option<String> {
    profiles
        .iter()
        .find(|profile| profile.id != excluded_id && profile.enabled)
        .or_else(|| profiles.iter().find(|profile| profile.id != excluded_id))
        .map(|profile| profile.id.clone())
}

/// Quota chips on a card: meters that expose a percentage, first two.
pub(super) fn quota_chip_meters(quota: Option<&ProfileQuota>) -> Vec<QuotaMeter> {
    let Some(quota) = quota else {
        return Vec::new();
    };
    flatten_quota_meters(&quota.pools)
        .into_iter()
        .filter(|(_, meter)| meter_remaining_percent(meter).is_some())
        .take(2)
        .map(|(_, meter)| meter.clone())
        .collect()
}

pub(super) fn models_tab(app: AppStore, ui: UiStore) -> impl IntoElement {
    let state = ModelsState {
        card_tests: signal(HashMap::new()),
        usage_open: signal(Vec::new()),
        usage_loading: signal(Vec::new()),
        usage_errors: signal(HashMap::new()),
        toggling: signal(None),
        menu_open: signal(None),
        concurrency_drafts: signal(HashMap::new()),
    };

    view()
        .gap(px(18.0))
        .child(hero(app))
        .child(
            view()
                .flex_row()
                .items_end()
                .justify_between()
                .flex_wrap()
                .gap(px(12.0))
                .pt(px(4.0))
                .child(s::section_heading(
                    move || app.t("settings.configured"),
                    Some(move || {
                        app.t_with(
                            "settings.modelCount",
                            &[(
                                "count",
                                &app.with_data(|data| data.profiles.len()).to_string(),
                            )],
                        )
                    }),
                ))
                .child(s::action_icon_button(
                    icon(IconName::Add, 16.0),
                    move || app.t("model.add"),
                    ButtonVariant::Primary,
                    false,
                    || false,
                    move || ui.open_profile_modal(None),
                )),
        )
        .child(view().gap(px(10.0)).child(each(
            move || app.with_data(|data| data.profiles.clone()),
            |profile| profile.id.clone(),
            move |profile, _| profile_card(app, ui, profile, state),
        )))
        .child(s::tip_box(
            IconName::Info,
            move || app.t("settings.aboutAgents"),
            move || app.t("settings.aboutAgentsInfo"),
        ))
}

fn preset_label(app: AppStore, preset: &super::profile_form::Preset) -> String {
    preset
        .label_key
        .map(|key| app.t(key))
        .unwrap_or_else(|| preset.label.to_string())
}

fn hero_pill(label: &'static str) -> impl IntoElement {
    view()
        .items_center()
        .justify_center()
        .px(px(8.0))
        .py(px(3.0))
        .rounded(px(7.0))
        .border_1()
        .border_color(s::tok("sidebar-hover-bg"))
        .bg(s::tok("sidebar-hover-bg"))
        .font_family(s::mono_style())
        .child(
            view().opacity(0.76).child(
                text(label)
                    .text_size(px(10.5))
                    .line_height(px(15.5))
                    .text_color(s::tok("sidebar-foreground")),
            ),
        )
}

fn flow_agent(app: AppStore, preset: &'static super::profile_form::Preset) -> impl IntoElement {
    let label = preset_label(app, preset);
    let initial = label.chars().next().unwrap_or('?').to_string();
    view()
        .flex_1()
        .min_w(px(0.0))
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .px(px(8.0))
        .py(px(6.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(s::tok("sidebar-hover-bg"))
        .bg(s::tok("sidebar-hover-bg"))
        .child(controls::icon_tile(
            text(initial)
                .text_size(px(10.5))
                .line_height(px(13.0))
                .font_weight(FontWeight(800))
                .text_color(tokens::accent_fg(preset.accent)),
            preset.accent,
            20.0,
            6.0,
        ))
        .child(
            text(label)
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(11.5))
                .line_height(px(15.0))
                .font_weight(FontWeight(600))
                .text_color(s::tok("sidebar-foreground"))
                .number_of_lines(1),
        )
}

fn flow_row(app: AppStore, presets: &'static [super::profile_form::Preset]) -> impl IntoElement {
    let mut row = view().flex_row().items_center().gap(px(6.0));
    for preset in presets {
        row = row.child(flow_agent(app, preset));
    }
    row
}

fn acp_flow(app: AppStore) -> impl IntoElement {
    view()
        .flex_none()
        .w(px(400.0))
        .max_w_full()
        .flex_col()
        .items_stretch()
        .gap(px(6.0))
        .p(px(12.0))
        .rounded(px(18.0))
        .border_1()
        .border_color(s::tok("sidebar-hover-bg"))
        .bg(s::tok("code-block-bg"))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(9.0))
                .px(px(11.0))
                .py(px(9.0))
                .rounded(px(13.0))
                .border_1()
                .border_color(s::tok("sidebar-hover-bg"))
                .bg(s::tok("sidebar-hover-bg"))
                .child(brand_mark(24.0))
                .child(
                    view()
                        .flex_col()
                        .child(
                            text("Nookmoor")
                                .text_size(px(13.5))
                                .line_height(px(17.5))
                                .font_weight(FontWeight(750))
                                .text_color(s::tok("sidebar-foreground")),
                        )
                        .child(
                            text(move || app.t("settings.acpClient"))
                                .font_family(s::mono_style())
                                .text_size(px(10.0))
                                .line_height(px(13.0))
                                .text_color(s::tok("sidebar-muted")),
                        ),
                ),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .px(px(8.0))
                .py(px(1.0))
                .child(view().flex_1().h(px(1.0)).bg(s::tok("sidebar-active-line")))
                .child(
                    text("JSON-RPC")
                        .font_family(s::mono_style())
                        .text_size(px(10.0))
                        .line_height(px(13.0))
                        .letter_spacing(px(0.6))
                        .text_color(tokens::lime_300()),
                )
                .child(view().flex_1().h(px(1.0)).bg(s::tok("sidebar-active-line"))),
        )
        .child(flow_row(app, &MODEL_PRESETS[0..2]))
        .child(flow_row(app, &MODEL_PRESETS[2..4]))
        .child(flow_row(app, &MODEL_PRESETS[4..6]))
        .child(flow_row(app, &MODEL_PRESETS[6..8]))
        .child(
            view()
                .items_center()
                .justify_center()
                .px(px(8.0))
                .py(px(6.0))
                .rounded(px(10.0))
                .border_1()
                .border_dashed()
                .border_color(s::tok("sidebar-hover-bg"))
                .child(
                    text(move || app.t("settings.anyAgent"))
                        .text_size(px(11.5))
                        .line_height(px(15.0))
                        .font_weight(FontWeight(600))
                        .text_color(tokens::lime_300()),
                ),
        )
}

fn hero(app: AppStore) -> impl IntoElement {
    view()
        .relative()
        .overflow_hidden()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(24.0))
        .pl(px(26.0))
        .pr(px(24.0))
        .py(px(24.0))
        .rounded(px(24.0))
        .border_1()
        .border_color(tokens::ink_950())
        .bg(tokens::ink_950())
        .bg_linear_to_br()
        .gradient_from(tokens::ink_800())
        .gradient_via(tokens::ink_900())
        .gradient_to(tokens::ink_950())
        .shadow_sm()
        .child(
            view()
                .absolute()
                .top(px(-70.0))
                .right(px(-30.0))
                .w(px(460.0))
                .h(px(300.0))
                .bg_radial()
                .gradient_from(tokens::app_glow())
                .gradient_to(AdaptiveColor::TRANSPARENT),
        )
        .child(
            view()
                .absolute()
                .bottom(px(-110.0))
                .left(px(-70.0))
                .w(px(380.0))
                .h(px(280.0))
                .bg_radial()
                .gradient_from(tokens::app_glow_warm())
                .gradient_to(AdaptiveColor::TRANSPARENT),
        )
        .child(
            view()
                .relative()
                .flex_1()
                .min_w(px(320.0))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(view().size(px(6.0)).rounded_full().bg(tokens::lime_400()))
                        .child(
                            text("AGENT CLIENT PROTOCOL")
                                .text_size(px(10.5))
                                .line_height(px(14.0))
                                .font_weight(FontWeight(750))
                                .letter_spacing(px(1.47))
                                .text_color(tokens::lime_300()),
                        ),
                )
                .child(
                    text(move || app.t("settings.capabilities"))
                        .pt(px(10.0))
                        .text_size(px(24.0))
                        .line_height(px(31.2))
                        .font_weight(FontWeight(780))
                        .letter_spacing(px(-0.72))
                        .text_color(s::tok("sidebar-foreground")),
                )
                .child(
                    view().pt(px(10.0)).opacity(0.7).child(
                        text(move || app.t("settings.capabilitiesInfo"))
                            .max_w(px(520.0))
                            .text_size(px(13.2))
                            .line_height(px(23.0))
                            .text_color(s::tok("sidebar-foreground")),
                    ),
                )
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(6.0))
                        .pt(px(16.0))
                        .child(hero_pill("stdio JSON-RPC"))
                        .child(hero_pill("session/prompt"))
                        .child(hero_pill("session/request_permission"))
                        .child(hero_pill("fs/read_text_file")),
                ),
        )
        .child(acp_flow(app))
}

fn accent_tile(profile: ReadSignal<AgentProfile>) -> impl IntoElement {
    view()
        .flex_shrink_0()
        .size(px(42.0))
        .items_center()
        .justify_center()
        .rounded(px(13.0))
        .bg(move || {
            let accent = profile.with(|profile| tokens::normalize_accent(&profile.accent));
            tokens::accent_bg(accent)()
        })
        .text_color(move || {
            let accent = profile.with(|profile| tokens::normalize_accent(&profile.accent));
            tokens::accent_fg(accent)()
        })
        .child(icon(IconName::Sparkles, 19.0))
}

#[derive(Clone, Copy, PartialEq)]
enum MetaTone {
    Plain,
    Proxy,
    Muted,
    Quota(QuotaTone),
}

fn meta_chip(label: impl IntoReactive<SharedString>, tone: MetaTone) -> impl IntoElement {
    let (bg, fg) = match tone {
        MetaTone::Plain => (Some("paper-2"), "text-muted"),
        MetaTone::Proxy => (Some("info-bg"), "info-strong"),
        MetaTone::Muted => (None, "text-faint"),
        MetaTone::Quota(QuotaTone::Ok) => (Some("moss-100"), "moss-700"),
        MetaTone::Quota(QuotaTone::Warning) => (Some("warning-bg"), "warning-strong"),
        MetaTone::Quota(QuotaTone::Exceeded) => (Some("danger-bg"), "danger-strong"),
    };
    let mut chip = view()
        .flex_shrink_0()
        .h(px(24.0))
        .px(px(8.0))
        .items_center()
        .justify_center()
        .rounded(px(8.0));
    if let Some(bg) = bg {
        chip = chip.bg(s::tok(bg));
    }
    if matches!(tone, MetaTone::Proxy) {
        chip = chip.border_1().border_color(s::tok("info-line"));
    }
    chip.child(
        text(label)
            .text_size(px(11.0))
            .line_height(px(15.0))
            .font_weight(if matches!(tone, MetaTone::Muted) {
                FontWeight(500)
            } else {
                FontWeight(600)
            })
            .text_color(s::tok(fg)),
    )
}

fn profile_card(
    app: AppStore,
    ui: UiStore,
    profile: ReadSignal<AgentProfile>,
    state: ModelsState,
) -> impl IntoElement {
    let profile_id = profile.with_untracked(|profile| profile.id.clone());
    let initial = profile.with_untracked(|profile| {
        nookmoor_core::models::clamp_max_concurrent(profile.max_concurrent).to_string()
    });
    state.concurrency_drafts.update(|drafts| {
        drafts.entry(profile_id.clone()).or_insert_with(|| initial);
    });

    let enabled_switch = s::switch(
        move || profile.with(|profile| profile.enabled),
        {
            let toggle_id = profile_id.clone();
            move || {
                state
                    .toggling
                    .with(|id| id.as_deref() == Some(toggle_id.as_str()))
            }
        },
        move || {
            app.t_with(
                "settings.enable",
                &[("name", &profile.with(|profile| profile.name.clone()))],
            )
        },
        {
            let profile_id = profile_id.clone();
            move |next| toggle_enabled(app, state, profile_id.clone(), next)
        },
    );

    let concurrency = concurrency_control(app, profile, state);

    let usage_button = {
        let busy_id = profile_id.clone();
        let label_id = profile_id.clone();
        s::soft_icon_button(
            icon(IconName::ChartBar, 14.0),
            move || {
                if state
                    .usage_loading
                    .with(|loading| loading.contains(&label_id))
                {
                    app.t("settings.fetching")
                } else {
                    app.t("settings.usage")
                }
            },
            move || {
                state
                    .usage_loading
                    .with(|loading| loading.contains(&busy_id))
            },
            {
                let profile_id = profile_id.clone();
                move || toggle_usage(app, state, profile_id.clone())
            },
        )
    };

    let test_button = {
        let label_id = profile_id.clone();
        let busy_id = profile_id.clone();
        s::soft_icon_button(
            icon(IconName::Bolt, 14.0),
            move || {
                if state.card_tests.with(|tests| {
                    tests
                        .get(&label_id)
                        .map(|test| test.loading)
                        .unwrap_or(false)
                }) {
                    app.t("settings.connecting")
                } else {
                    app.t("settings.test")
                }
            },
            move || {
                state.card_tests.with(|tests| {
                    tests
                        .get(&busy_id)
                        .map(|test| test.loading)
                        .unwrap_or(false)
                })
            },
            {
                let profile_id = profile_id.clone();
                move || run_card_test(app, state, profile_id.clone())
            },
        )
    };

    let more_button = controls::icon_button_label(
        icon(IconName::More, 18.0),
        move || {
            format!(
                "{} · {}",
                profile.with(|profile| profile.name.clone()),
                app.t("settings.more")
            )
        },
        {
            let profile_id = profile_id.clone();
            move || {
                state.menu_open.update(|open| {
                    *open = if open.as_deref() == Some(profile_id.as_str()) {
                        None
                    } else {
                        Some(profile_id.clone())
                    };
                })
            }
        },
    );

    let card = view()
        .flex_col()
        .gap(px(10.0))
        .px(px(16.0))
        .py(px(15.0))
        .rounded(px(18.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || {
            if profile.with(|profile| profile.enabled) {
                theme().card
            } else {
                tokens::surface_2()()
            }
        })
        .shadow_sm()
        .hover(|s| s.border_color(tokens::line_strong()).shadow_md())
        .child(
            view()
                .flex_row()
                .items_start()
                .flex_wrap()
                .gap(px(12.0))
                .child(
                    view()
                        .opacity(move || {
                            if profile.with(|p| p.enabled) {
                                1.0_f32
                            } else {
                                0.62_f32
                            }
                        })
                        .child(accent_tile(profile)),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w(px(240.0))
                        .opacity(move || {
                            if profile.with(|p| p.enabled) {
                                1.0_f32
                            } else {
                                0.62_f32
                            }
                        })
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .flex_wrap()
                                .gap(px(6.0))
                                .child(
                                    text(move || profile.with(|profile| profile.name.clone()))
                                        .text_size(px(15.0))
                                        .line_height(px(20.0))
                                        .font_weight(FontWeight(750))
                                        .letter_spacing(px(-0.225))
                                        .text_color(tokens::heading()),
                                )
                                .child(when(
                                    move || {
                                        app.with_data(|data| {
                                            data.settings.default_model_id.as_deref()
                                                == Some(
                                                    profile
                                                        .with(|profile| profile.id.clone())
                                                        .as_str(),
                                                )
                                        })
                                    },
                                    move || {
                                        s::pill_compact(
                                            move || app.t("settings.default"),
                                            s::PillTone::Ink,
                                        )
                                    },
                                ))
                                .child(when(
                                    move || !profile.with(|profile| profile.enabled),
                                    move || {
                                        s::pill_compact(
                                            move || app.t("settings.disabled"),
                                            s::PillTone::Default,
                                        )
                                    },
                                )),
                        )
                        .child(
                            text(move || {
                                let description = profile.with(|profile| {
                                    profile_description(app.locale(), &profile.description)
                                });
                                if description.trim().is_empty() {
                                    app.t("settings.noDescription")
                                } else {
                                    description
                                }
                            })
                            .pt(px(5.0))
                            .text_size(px(12.8))
                            .line_height(px(20.7))
                            .text_color(tokens::text_muted()),
                        )
                        .child(meta_row(app, profile)),
                )
                .child(
                    view()
                        .flex_none()
                        .flex_row()
                        .items_center()
                        .flex_wrap()
                        .gap(px(6.0))
                        .pt(px(2.0))
                        .child(enabled_switch)
                        .child(concurrency)
                        .child(usage_button)
                        .child(test_button)
                        .child(more_button),
                ),
        )
        .child(when(
            {
                let menu_id = profile_id.clone();
                move || {
                    state
                        .menu_open
                        .with(|open| open.as_deref() == Some(menu_id.as_str()))
                }
            },
            move || action_menu(app, ui, profile, state),
        ))
        .child(when(
            {
                let usage_id = profile_id.clone();
                move || state.usage_open.with(|open| open.contains(&usage_id))
            },
            move || usage_panel(app, profile, state),
        ))
        .child(when(
            {
                let result_id = profile_id.clone();
                move || {
                    state.card_tests.with(|tests| {
                        tests
                            .get(&result_id)
                            .map(|test| test.result.is_some())
                            .unwrap_or(false)
                    })
                }
            },
            move || {
                let result = state
                    .card_tests
                    .with(|tests| tests.get(&profile_id).and_then(|test| test.result.clone()));
                match result {
                    Some(result) => test_result_block(app, &result).into_element(),
                    None => view().into_element(),
                }
            },
        ));

    card
}

fn meta_row(app: AppStore, profile: ReadSignal<AgentProfile>) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .flex_wrap()
        .gap(px(6.0))
        .pt(px(9.0))
        .child(s::command_chip(move || profile.with(command_of)))
        .child(when(
            move || !profile.with(|profile| profile.env.is_empty()),
            move || {
                meta_chip(
                    move || {
                        app.t_with(
                            "settings.envCount",
                            &[(
                                "count",
                                &profile.with(|profile| profile.env.len()).to_string(),
                            )],
                        )
                    },
                    MetaTone::Plain,
                )
            },
        ))
        .child(when(
            move || !profile.with(|profile| profile.proxy.trim().is_empty()),
            move || {
                meta_chip(
                    move || {
                        format!(
                            "{} {}",
                            app.t("settings.proxy"),
                            proxy_host(&profile.with(|profile| profile.proxy.clone()))
                        )
                    },
                    MetaTone::Proxy,
                )
            },
        ))
        .child(when(
            move || profile.with(|profile| profile.proxy.trim().is_empty()),
            move || meta_chip(move || app.t("settings.noProxy"), MetaTone::Muted),
        ))
        .child(each(
            move || {
                app.with_data(|data| {
                    let profile_id = profile.with(|profile| profile.id.clone());
                    quota_chip_meters(data.profile_quotas.get(&profile_id))
                })
            },
            |meter| meter.meter_id.clone(),
            move |meter, _| {
                let meter = meter.get_untracked();
                let percent = meter_remaining_percent(&meter);
                let tone = quota_meter_tone(&meter, None, percent, now_ms());
                let window = quota_window_label(app.locale(), &meter);
                let percent_text = percent
                    .map(|value| format_remaining_percent(app.locale(), value))
                    .unwrap_or_else(|| "—".to_string());
                meta_chip(format!("{window} {percent_text}"), MetaTone::Quota(tone))
            },
        ))
}

pub(super) fn tone_tokens(
    tone: QuotaTone,
) -> (
    impl Fn() -> AdaptiveColor,
    impl Fn() -> AdaptiveColor,
    impl Fn() -> AdaptiveColor,
) {
    fn token(name: &'static str) -> impl Fn() -> AdaptiveColor {
        move || theme().color(name).unwrap_or(theme().foreground)
    }
    match tone {
        QuotaTone::Ok => (
            token("success-bg"),
            token("success-strong"),
            token("success-line"),
        ),
        QuotaTone::Warning => (
            token("warning-bg"),
            token("warning-strong"),
            token("warning-line"),
        ),
        QuotaTone::Exceeded => (
            token("danger-bg"),
            token("danger-strong"),
            token("danger-line"),
        ),
    }
}

fn concurrency_control(
    app: AppStore,
    profile: ReadSignal<AgentProfile>,
    state: ModelsState,
) -> impl IntoElement {
    let profile_id = profile.with_untracked(|profile| profile.id.clone());
    let name_for_label = profile.with_untracked(|profile| profile.name.clone());
    view()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .h(px(32.0))
        .pl(px(9.0))
        .pr(px(4.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(tokens::line_soft())
        .bg(tokens::surface_2())
        .label({
            let name_for_label = name_for_label.clone();
            move || app.t_with("settings.limitFor", &[("name", &name_for_label)])
        })
        .child(
            text(move || app.t("settings.concurrent"))
                .text_size(px(11.5))
                .line_height(px(15.0))
                .font_weight(FontWeight(650))
                .text_color(tokens::text_muted()),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .h(px(28.0))
                .rounded(px(7.0))
                .border_1()
                .border_color(tokens::line_soft())
                .bg(move || theme().card)
                .overflow_hidden()
                .child(
                    nsh_base::input()
                        .value({
                            let profile_id = profile_id.clone();
                            move || {
                                state
                                    .concurrency_drafts
                                    .with(|drafts| drafts.get(&profile_id).cloned())
                                    .unwrap_or_else(|| {
                                        profile.with(|profile| {
                                            nookmoor_core::models::clamp_max_concurrent(
                                                profile.max_concurrent,
                                            )
                                            .to_string()
                                        })
                                    })
                            }
                        })
                        .on_change({
                            let profile_id = profile_id.clone();
                            move |text: &str| {
                                state.concurrency_drafts.update(|drafts| {
                                    drafts.insert(profile_id.clone(), text.to_string());
                                });
                            }
                        })
                        .on_submit({
                            let profile_id = profile_id.clone();
                            move |text: &str| {
                                commit_concurrency(app, state, profile_id.clone(), text);
                            }
                        })
                        .keyboard_type(nsh_core::KeyboardType::NumbersAndPunctuation)
                        .w(px(30.0))
                        .h(px(26.0))
                        .px(px(0.0))
                        .text_center()
                        .text_size(px(12.0))
                        .line_height(px(16.0))
                        .font_weight(FontWeight(750))
                        .text_color(tokens::heading())
                        .bg(tokens::surface_2()),
                )
                .child(
                    view()
                        .flex_col()
                        .h_full()
                        .border_l_1()
                        .border_color(tokens::line_soft())
                        .child(step_button(
                            IconName::ChevronUp,
                            {
                                let name_for_label = name_for_label.clone();
                                move || {
                                    app.t_with("settings.raiseLimit", &[("name", &name_for_label)])
                                }
                            },
                            {
                                let profile_id = profile_id.clone();
                                move || step_concurrency(app, state, profile_id.clone(), 1)
                            },
                        ))
                        .child(step_button(
                            IconName::Expand,
                            {
                                let name_for_label = name_for_label.clone();
                                move || {
                                    app.t_with("settings.lowerLimit", &[("name", &name_for_label)])
                                }
                            },
                            {
                                let profile_id = profile_id.clone();
                                move || step_concurrency(app, state, profile_id.clone(), -1)
                            },
                        )),
                ),
        )
}

fn step_button(
    icon_name: IconName,
    label: impl Fn() -> String + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    nsh_base::button()
        .cursor_pointer()
        .accessibility_label(move || Some(SharedString::from(label())))
        .on_press(on_press)
        .w(px(20.0))
        .h(px(13.0))
        .items_center()
        .justify_center()
        .text_color(tokens::text_muted())
        .hover(|s| s.bg(tokens::paper_2()).text_color(tokens::heading()))
        .active(|s| s.bg(tokens::lime_100()))
        .focus_visible(|s| {
            s.outline(px(1.0))
                .outline_offset(px(-1.0))
                .outline_color(tokens::moss_500())
        })
        .child(icon(icon_name, 10.0))
}

fn action_menu(
    app: AppStore,
    ui: UiStore,
    profile: ReadSignal<AgentProfile>,
    state: ModelsState,
) -> impl IntoElement {
    view().justify_end().child(
        view()
            .w(px(200.0))
            .p(px(4.0))
            .flex_col()
            .gap(px(1.0))
            .rounded(px(14.0))
            .border_1()
            .border_color(move || theme().border)
            .bg(move || theme().popover)
            .shadow_md()
            .child(s::menu_row(
                IconName::Edit,
                move || app.t("settings.edit"),
                false,
                || false,
                {
                    let profile_id = profile.with_untracked(|profile| profile.id.clone());
                    move || {
                        let profile = app.with_data(|data| {
                            data.profiles
                                .iter()
                                .find(|item| item.id == profile_id)
                                .cloned()
                        });
                        if let Some(profile) = profile {
                            ui.open_profile_modal(Some(profile));
                        }
                        state.menu_open.set(None);
                    }
                },
            ))
            .child(s::menu_row(
                IconName::Copy,
                move || app.t("settings.copyCommand"),
                false,
                || false,
                move || {
                    let command = profile.with(command_of);
                    std::mem::drop(set_clipboard_text(command.clone()));
                    app.notify(
                        app.t("settings.commandCopied"),
                        command,
                        NoticeTone::Success,
                    );
                    state.menu_open.set(None);
                },
            ))
            .child(s::menu_row(
                IconName::Delete,
                move || app.t("settings.delete"),
                true,
                move || app.with_data(|data| data.profiles.len() <= 1),
                {
                    let profile_id = profile.with_untracked(|profile| profile.id.clone());
                    let name = profile.with_untracked(|profile| profile.name.clone());
                    move || {
                        request_delete(app, ui, profile_id.clone(), name.clone());
                        state.menu_open.set(None);
                    }
                },
            )),
    )
}

fn request_delete(app: AppStore, ui: UiStore, profile_id: String, name: String) {
    let request = ConfirmRequest {
        title: LocalizedText::with("settings.deleteQuestion", &[("name", &name)]),
        message: LocalizedText::key("settings.deleteWarning"),
        confirm_label: Some(LocalizedText::key("settings.delete")),
        cancel_label: None,
        tone: ConfirmTone::Danger,
        on_confirm: std::rc::Rc::new(move || {
            let profile_id = profile_id.clone();
            let name = name.clone();
            app.run_with(
                move |core| async move { core.delete_profile(profile_id).await },
                move |store, result| match result {
                    Ok(data) => {
                        store.apply_snapshot(data);
                        store.notify(store.t("settings.deleted"), name, NoticeTone::Success);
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
        }),
    };
    ui.confirm(request);
}

fn toggle_enabled(app: AppStore, state: ModelsState, profile_id: String, enabled: bool) {
    if state.toggling.with(|id| id.is_some()) {
        return;
    }
    state.toggling.set(Some(profile_id.clone()));
    app.run_with(
        move |core| async move {
            let mut next = core
                .save_profile(AgentProfile {
                    enabled,
                    ..app.with_data(|data| {
                        data.profiles
                            .iter()
                            .find(|profile| profile.id == profile_id)
                            .cloned()
                            .unwrap_or_default()
                    })
                })
                .await?;
            if !enabled && next.settings.default_model_id.as_deref() == Some(profile_id.as_str()) {
                if let Some(fallback) = fallback_default(&next.profiles, &profile_id) {
                    next = core
                        .save_settings(Settings {
                            default_model_id: Some(fallback),
                            ..next.settings.clone()
                        })
                        .await?;
                }
            }
            Ok(next)
        },
        move |store, result| {
            state.toggling.set(None);
            match result {
                Ok(data) => store.apply_snapshot(data),
                Err(raw) => store.notify(
                    store.t("settings.updateFailed"),
                    i18n::error_message(store.locale(), &raw),
                    NoticeTone::Error,
                ),
            }
        },
    );
}

fn step_concurrency(app: AppStore, state: ModelsState, profile_id: String, delta: i64) {
    let Some(profile) = app.with_data(|data| {
        data.profiles
            .iter()
            .find(|profile| profile.id == profile_id)
            .cloned()
    }) else {
        return;
    };
    let current = nookmoor_core::models::clamp_max_concurrent(profile.max_concurrent) as i64;
    let next = (current + delta).clamp(1, 64) as u32;
    change_concurrency(app, state, profile_id, next);
}

fn commit_concurrency(app: AppStore, state: ModelsState, profile_id: String, raw: &str) {
    let Some(profile) = app.with_data(|data| {
        data.profiles
            .iter()
            .find(|profile| profile.id == profile_id)
            .cloned()
    }) else {
        return;
    };
    let next = parse_concurrency(raw);
    let canonical = nookmoor_core::models::clamp_max_concurrent(profile.max_concurrent).to_string();
    if parse_concurrency(&canonical) == next {
        state
            .concurrency_drafts
            .update(|drafts| _ = drafts.insert(profile_id, canonical));
        return;
    }
    change_concurrency(app, state, profile_id, next);
}

fn change_concurrency(app: AppStore, state: ModelsState, profile_id: String, next: u32) {
    let Some(profile) = app.with_data(|data| {
        data.profiles
            .iter()
            .find(|profile| profile.id == profile_id)
            .cloned()
    }) else {
        return;
    };
    let saving = AgentProfile {
        max_concurrent: next,
        ..profile
    };
    state
        .concurrency_drafts
        .update(|drafts| _ = drafts.insert(profile_id.clone(), next.to_string()));
    app.run_with(
        move |core| async move { core.save_profile(saving).await },
        move |store, result| match result {
            Ok(data) => store.apply_snapshot(data),
            Err(raw) => {
                store.notify(
                    store.t("settings.updateLimitFailed"),
                    i18n::error_message(store.locale(), &raw),
                    NoticeTone::Error,
                );
                let canonical = store.with_data(|data| {
                    data.profiles
                        .iter()
                        .find(|profile| profile.id == profile_id)
                        .map(|profile| {
                            nookmoor_core::models::clamp_max_concurrent(profile.max_concurrent)
                                .to_string()
                        })
                });
                if let Some(canonical) = canonical {
                    state
                        .concurrency_drafts
                        .update(|drafts| _ = drafts.insert(profile_id.clone(), canonical));
                }
            }
        },
    );
}

fn run_card_test(app: AppStore, state: ModelsState, profile_id: String) {
    if state.card_tests.with(|tests| {
        tests
            .get(&profile_id)
            .map(|test| test.loading)
            .unwrap_or(false)
    }) {
        return;
    }
    let Some(profile) = app.with_data(|data| {
        data.profiles
            .iter()
            .find(|profile| profile.id == profile_id)
            .cloned()
    }) else {
        return;
    };
    state.card_tests.update(|tests| {
        tests.insert(
            profile_id.clone(),
            CardTestState {
                loading: true,
                result: None,
            },
        );
    });
    app.run_with(
        move |core| async move { core.test_profile(profile).await },
        move |_, result| {
            state.card_tests.update(|tests| {
                tests.insert(
                    profile_id.clone(),
                    CardTestState {
                        loading: false,
                        result: Some(result),
                    },
                );
            });
        },
    );
}

fn toggle_usage(app: AppStore, state: ModelsState, profile_id: String) {
    if state.usage_open.with(|open| open.contains(&profile_id)) {
        state
            .usage_open
            .update(|open| open.retain(|id| id != &profile_id));
        return;
    }
    state
        .usage_open
        .update(|open| open.push(profile_id.clone()));
    refresh_quota(app, state, profile_id);
}

fn refresh_quota(app: AppStore, state: ModelsState, profile_id: String) {
    if state
        .usage_loading
        .with(|loading| loading.contains(&profile_id))
    {
        return;
    }
    state
        .usage_loading
        .update(|loading| loading.push(profile_id.clone()));
    state
        .usage_errors
        .update(|errors| _ = errors.remove(&profile_id));
    let refresh_id = profile_id.clone();
    app.run_with(
        move |core| async move { core.refresh_profile_quota(refresh_id).await },
        move |store, result| {
            state
                .usage_loading
                .update(|loading| loading.retain(|id| id != &profile_id));
            match result {
                Ok(data) => store.apply_snapshot(data),
                Err(raw) => {
                    state.usage_errors.update(|errors| {
                        errors.insert(
                            profile_id.clone(),
                            i18n::error_message(store.locale(), &raw),
                        );
                    });
                }
            }
        },
    );
}

fn usage_panel(
    app: AppStore,
    profile: ReadSignal<AgentProfile>,
    state: ModelsState,
) -> impl IntoElement {
    let profile_id = profile.with_untracked(|profile| profile.id.clone());
    let quota_id = profile_id.clone();
    let quota =
        std::rc::Rc::new(move || app.with_data(|data| data.profile_quotas.get(&quota_id).cloned()));
    let busy_id = profile_id.clone();
    view()
        .flex_col()
        .gap(px(10.0))
        .px(px(14.0))
        .pt(px(12.0))
        .pb(px(13.0))
        .rounded(px(14.0))
        .border_1()
        .border_color(tokens::line_soft())
        .bg(tokens::surface_2())
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    view()
                        .flex_col()
                        .gap(px(2.0))
                        .min_w_0()
                        .child(
                            text(move || app.t("settings.quota"))
                                .text_size(px(12.5))
                                .line_height(px(17.0))
                                .font_weight(FontWeight(750))
                                .text_color(tokens::heading()),
                        )
                        .child({
                            let quota = quota.clone();
                            let busy_id = busy_id.clone();
                            text(move || match quota() {
                                Some(quota) if !quota.updated_at.is_empty() => app.t_with(
                                    "settings.updated",
                                    &[(
                                        "time",
                                        &format_relative_time(app.locale(), &quota.updated_at),
                                    )],
                                ),
                                Some(_) => app.t("settings.noQuota"),
                                None if state
                                    .usage_loading
                                    .with(|loading| loading.contains(&busy_id)) =>
                                {
                                    app.t("settings.readingQuota")
                                }
                                None => app.t("settings.noQuota"),
                            })
                            .text_size(px(11.2))
                            .line_height(px(15.0))
                            .text_color(tokens::text_muted())
                        }),
                )
                .child(controls::icon_button_label(
                    icon(IconName::Refresh, 15.0),
                    move || app.t("settings.refresh"),
                    {
                        let profile_id = profile_id.clone();
                        move || refresh_quota(app, state, profile_id.clone())
                    },
                )),
        )
        .child(when(
            {
                let error_id = profile_id.clone();
                move || {
                    state
                        .usage_errors
                        .with(|errors| errors.contains_key(&error_id))
                }
            },
            {
                let error_id = profile_id.clone();
                move || {
                    let value_id = error_id.clone();
                    let message = state
                        .usage_errors
                        .with(|errors| errors.get(&value_id).cloned())
                        .unwrap_or_default();
                    s::note_box(s::NoteTone::Warning, message)
                }
            },
        ))
        .child(quota_pools(app, quota))
        .child(
            view()
                .border_t_1()
                .border_dashed()
                .border_color(tokens::line_soft())
                .pt(px(9.0))
                .gap(px(6.0))
                .child(
                    text(move || app.t("settings.localUsage"))
                        .text_size(px(11.8))
                        .line_height(px(16.0))
                        .font_weight(FontWeight(700))
                        .text_color(tokens::text_2()),
                )
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(6.0))
                        .gap_x(px(18.0))
                        .child(local_usage(app, profile, true))
                        .child(local_usage(app, profile, false)),
                ),
        )
}

fn quota_pools(
    app: AppStore,
    quota: std::rc::Rc<impl Fn() -> Option<ProfileQuota> + 'static>,
) -> impl IntoElement {
    let has_pools = {
        let quota = quota.clone();
        move || {
            quota()
                .map(|quota| quota.pools.iter().any(|pool| !pool.meters.is_empty()))
                .unwrap_or(false)
        }
    };
    when(has_pools, move || {
        let pools = quota().map(|quota| quota.pools).unwrap_or_default();
        view().flex_col().gap(px(9.0)).child(each(
            move || pools.clone(),
            |pool| pool.pool_id.clone(),
            move |pool, _| {
                let pool = pool.get_untracked();
                let pool_title = pool
                    .label
                    .clone()
                    .filter(|label| !label.trim().is_empty())
                    .unwrap_or_else(|| pool.pool_id.clone());
                let pool_state = pool.state.clone();
                let pool_description = pool.description.clone();
                view()
                    .flex_col()
                    .gap(px(8.0))
                    .px(px(11.0))
                    .pt(px(9.0))
                    .pb(px(10.0))
                    .rounded(px(11.0))
                    .border_1()
                    .border_color(move || theme().border)
                    .bg(move || theme().card)
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .child(
                                text(pool_title)
                                    .text_size(px(12.0))
                                    .line_height(px(16.0))
                                    .font_weight(FontWeight(700))
                                    .text_color(tokens::heading()),
                            )
                            .child({
                                let state_key = pool_state.clone();
                                let tone = match state_key.as_deref() {
                                    Some("exhausted") => s::PillTone::Danger,
                                    Some("available") | Some("ok") => s::PillTone::Moss,
                                    _ => s::PillTone::Default,
                                };
                                s::pill_compact(
                                    move || pool_state_label(app.locale(), state_key.as_deref()),
                                    tone,
                                )
                            }),
                    )
                    .child(each(
                        move || pool.meters.clone(),
                        |meter| meter.meter_id.clone(),
                        move |meter, _| meter_row(app, meter),
                    ))
                    .child({
                        let has_description = pool_description
                            .as_deref()
                            .map(|text| !text.trim().is_empty())
                            .unwrap_or(false);
                        when(
                            move || has_description,
                            move || {
                                text(pool_description.clone().unwrap_or_default())
                                    .text_size(px(11.0))
                                    .line_height(px(16.0))
                                    .text_color(tokens::text_muted())
                            },
                        )
                    })
            },
        ))
    })
}

fn meter_row(
    app: AppStore,
    meter: ReadSignal<nookmoor_core::models::QuotaMeter>,
) -> impl IntoElement {
    view()
        .flex_col()
        .gap(px(5.0))
        .child({
            let tone = meter.with_untracked(|meter| {
                quota_meter_tone(meter, None, meter_remaining_percent(meter), now_ms())
            });
            let (_, fg, _) = tone_tokens(tone);
            view()
                .flex_row()
                .items_baseline()
                .justify_between()
                .gap(px(10.0))
                .child(
                    text(move || {
                        let meter = meter.get();
                        quota_meter_label(app.locale(), &meter)
                    })
                    .text_size(px(11.8))
                    .line_height(px(16.0))
                    .font_weight(FontWeight(600))
                    .text_color(tokens::text_2()),
                )
                .child(
                    text(move || {
                        let meter = meter.get();
                        match meter_remaining_percent(&meter) {
                            Some(value) => format_remaining_percent(app.locale(), value),
                            None => format_quota_amount(app.locale(), &meter)
                                .unwrap_or_else(|| "—".to_string()),
                        }
                    })
                    .text_size(px(12.0))
                    .line_height(px(16.0))
                    .font_weight(FontWeight(750))
                    .text_color(fg()),
                )
        })
        .child(when(
            move || meter.with(|meter| meter_remaining_percent(meter).is_some()),
            move || {
                let ratio = meter.with(|meter| {
                    meter_remaining_percent(meter)
                        .map(|value| (value / 100.0).clamp(0.0, 1.0))
                        .unwrap_or(0.0)
                });
                let tone = meter.with(|meter| {
                    quota_meter_tone(meter, None, meter_remaining_percent(meter), now_ms())
                });
                let fill = match tone {
                    QuotaTone::Ok => tokens::moss_500()(),
                    QuotaTone::Warning => tokens::warning()(),
                    QuotaTone::Exceeded => tokens::danger()(),
                };
                view()
                    .h(px(6.0))
                    .w_full()
                    .rounded_full()
                    .bg(tokens::paper_2())
                    .overflow_hidden()
                    .child(
                        view()
                            .h_full()
                            .w(relative(ratio as f32))
                            .rounded_full()
                            .bg(fill),
                    )
            },
        ))
        .child(
            view()
                .flex_row()
                .items_center()
                .flex_wrap()
                .gap(px(4.0))
                .gap_x(px(10.0))
                .child(when(
                    move || {
                        meter.with(|meter| {
                            meter_remaining_percent(meter).is_some()
                                && format_quota_amount(app.locale(), meter).is_some()
                        })
                    },
                    move || {
                        text(move || {
                            format_quota_amount(app.locale(), &meter.get()).unwrap_or_default()
                        })
                        .text_size(px(10.8))
                        .line_height(px(14.0))
                        .text_color(tokens::text_muted())
                    },
                ))
                .child(when(
                    move || {
                        meter.with(|meter| {
                            format_reset_at(app.locale(), meter.resets_at.as_deref(), now_ms())
                                .is_some()
                        })
                    },
                    move || {
                        text(move || {
                            format_reset_at(
                                app.locale(),
                                meter.get().resets_at.as_deref(),
                                now_ms(),
                            )
                            .unwrap_or_default()
                        })
                        .text_size(px(10.8))
                        .line_height(px(14.0))
                        .text_color(tokens::text_muted())
                    },
                ))
                .child(when(
                    move || {
                        meter.with(|meter| {
                            quota_meter_tone(meter, None, meter_remaining_percent(meter), now_ms())
                                == QuotaTone::Exceeded
                        })
                    },
                    move || {
                        text(move || app.t("quota.reached"))
                            .text_size(px(10.8))
                            .line_height(px(14.0))
                            .font_weight(FontWeight(700))
                            .text_color(tokens::danger_strong())
                    },
                )),
        )
}

fn local_usage(
    app: AppStore,
    profile: ReadSignal<AgentProfile>,
    five_hours: bool,
) -> impl IntoElement {
    view()
        .flex_row()
        .items_baseline()
        .gap(px(6.0))
        .child(
            text(move || {
                if five_hours {
                    app.t("settings.lastHours")
                } else {
                    app.t("settings.lastDays")
                }
            })
            .text_size(px(11.5))
            .line_height(px(15.0))
            .font_weight(FontWeight(650))
            .text_color(tokens::text_faint()),
        )
        .child(
            text(move || {
                let usage = app.with_data(|data| {
                    collect_profile_usage(
                        data,
                        &profile.with(|profile| profile.id.clone()),
                        now_ms(),
                    )
                });
                format_usage_totals(
                    app.locale(),
                    if five_hours {
                        &usage.last_5h
                    } else {
                        &usage.last_7d
                    },
                )
            })
            .text_size(px(11.5))
            .line_height(px(15.0))
            .text_color(tokens::text_muted()),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use nookmoor_core::models::QuotaMeter;

    fn profile(id: &str, enabled: bool) -> AgentProfile {
        AgentProfile {
            id: id.to_string(),
            name: id.to_string(),
            enabled,
            ..Default::default()
        }
    }

    #[test]
    fn command_and_proxy_formatting_match_legacy() {
        let mut profile = profile("a", true);
        profile.command = "npx".to_string();
        profile.args = vec!["-y".to_string(), "claude-agent-acp".to_string()];
        assert_eq!(command_of(&profile), "npx -y claude-agent-acp");
        profile.args = Vec::new();
        assert_eq!(command_of(&profile), "npx");

        assert_eq!(proxy_host("http://127.0.0.1:7890/"), "127.0.0.1:7890");
        assert_eq!(proxy_host("socks5://127.0.0.1:1080"), "127.0.0.1:1080");
        assert_eq!(proxy_host("127.0.0.1:7890"), "127.0.0.1:7890");
    }

    #[test]
    fn fallback_default_skips_the_excluded_profile() {
        let profiles = vec![profile("a", true), profile("b", false), profile("c", true)];
        assert_eq!(fallback_default(&profiles, "a"), Some("c".to_string()));
        assert_eq!(fallback_default(&profiles, "c"), Some("a".to_string()));
        assert_eq!(fallback_default(&profiles, "x"), Some("a".to_string()));
        let only = vec![profile("solo", true)];
        assert_eq!(fallback_default(&only, "solo"), None);
    }

    #[test]
    fn quota_chips_take_meters_with_percentages_only() {
        let meter_with_percent = |id: &str| QuotaMeter {
            meter_id: id.to_string(),
            used_percent: Some(10.0),
            ..Default::default()
        };
        let meter_amount_only = QuotaMeter {
            meter_id: "amount".to_string(),
            remaining: Some(3.0),
            ..Default::default()
        };
        let quota = ProfileQuota {
            pools: vec![nookmoor_core::models::QuotaPool {
                pool_id: "pool".to_string(),
                meters: vec![
                    meter_amount_only,
                    meter_with_percent("one"),
                    meter_with_percent("two"),
                    meter_with_percent("three"),
                ],
                ..Default::default()
            }],
            updated_at: String::new(),
        };
        let chips = quota_chip_meters(Some(&quota));
        assert_eq!(chips.len(), 2);
        assert_eq!(chips[0].meter_id, "one");
        assert_eq!(chips[1].meter_id, "two");
        assert!(quota_chip_meters(None).is_empty());
    }
}
