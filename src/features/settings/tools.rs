//! MCP & Skills guide tab: hero, copyable examples, built-in tool rows,
//! where-it-works / boundaries facts and the project Skill fallback.

use std::time::Duration;

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::state::AppStore;
use crate::ui::controls;
use crate::ui::icons::{icon, IconName};
use crate::ui::theme as tokens;

use super::ui as s;

const TOOL_ROWS: [(&str, &str); 8] = [
    ("list_models", "bot.toolsListModels"),
    ("get_usage", "bot.toolsGetUsage"),
    ("list_bots", "bot.toolsListBots"),
    ("list_tasks", "bot.toolsListTasks"),
    ("get_task", "bot.toolsGetTask"),
    ("create_task", "bot.toolsCreateTask"),
    ("ask_bot", "bot.toolsAskBot"),
    ("update_task_tags", "bot.toolsUpdateTags"),
];

const EXAMPLE_KEYS: [&str; 7] = [
    "settings.toolsAskModels",
    "settings.toolsAskUsage",
    "settings.toolsAskTasks",
    "settings.toolsAskTag",
    "settings.toolsAskBotChat",
    "settings.toolsAskDelegate",
    "settings.toolsAskCreateTask",
];

pub(super) fn tools_tab(app: AppStore) -> impl IntoElement {
    let copied_example = signal(None::<usize>);
    let skill_open = signal(false);

    view()
        .gap(px(18.0))
        .child(hero(app))
        .child(examples_card(app, copied_example))
        .child(tools_card(app))
        .child(
            view()
                .flex_row()
                .items_start()
                .flex_wrap()
                .gap(px(16.0))
                .child(view().flex_1().min_w(px(320.0)).child(facts_card(
                    app,
                    "settings.toolsWhereHeading",
                    &[
                        (
                            "settings.toolsWhereAgentsTitle",
                            "settings.toolsWhereAgentsDesc",
                            IconName::Monitor,
                        ),
                        (
                            "settings.toolsWherePreviewTitle",
                            "settings.toolsWherePreviewDesc",
                            IconName::Info,
                        ),
                        (
                            "settings.toolsWhereRulesTitle",
                            "settings.toolsWhereRulesDesc",
                            IconName::Sliders,
                        ),
                    ],
                )))
                .child(view().flex_1().min_w(px(320.0)).child(facts_card(
                    app,
                    "settings.toolsBoundsHeading",
                    &[
                        (
                            "settings.toolsBoundsScopeTitle",
                            "settings.toolsBoundsScopeDesc",
                            IconName::FolderOpen,
                        ),
                        (
                            "settings.toolsBoundsDataTitle",
                            "settings.toolsBoundsDataDesc",
                            IconName::ChartBar,
                        ),
                        (
                            "settings.toolsBoundsWriteTitle",
                            "settings.toolsBoundsWriteDesc",
                            IconName::ShieldCheck,
                        ),
                    ],
                ))),
        )
        .child(skill_card(app, skill_open))
}

fn hero_pill(label: impl IntoReactive<SharedString>) -> impl IntoElement {
    view()
        .items_center()
        .justify_center()
        .px(px(9.0))
        .py(px(4.0))
        .rounded_full()
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().popover)
        .child(
            text(label)
                .text_size(px(11.3))
                .line_height(px(16.0))
                .font_weight(FontWeight(650))
                .text_color(tokens::text_2()),
        )
}

fn hero(app: AppStore) -> impl IntoElement {
    view()
        .relative()
        .overflow_hidden()
        .rounded(px(22.0))
        .border_1()
        .border_color(move || theme().border)
        .bg_linear_to_br()
        .gradient_from(move || theme().card)
        .gradient_to(tokens::surface_2())
        .shadow_sm()
        .child(
            view()
                .absolute()
                .top(px(-70.0))
                .right(px(-40.0))
                .w(px(480.0))
                .h(px(260.0))
                .bg_radial()
                .gradient_from(tokens::app_glow())
                .gradient_to(AdaptiveColor::TRANSPARENT)
                .gradient_to_position(percentage(0.45)),
        )
        .child(
            view()
                .relative()
                .flex_row()
                .flex_wrap()
                .items_start()
                .gap(px(18.0))
                .px(px(24.0))
                .py(px(22.0))
                .child(
                    view()
                        .flex_none()
                        .size(px(48.0))
                        .items_center()
                        .justify_center()
                        .rounded(px(15.0))
                        .border_1()
                        .border_color(tokens::lime_line())
                        .bg(tokens::lime_soft())
                        .text_color(tokens::moss_700())
                        .child(icon(IconName::Wrench, 24.0)),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w(px(320.0))
                        .child(
                            text(move || app.t("bot.toolsHint"))
                                .text_size(px(10.5))
                                .line_height(px(14.0))
                                .font_weight(FontWeight(750))
                                .letter_spacing(px(1.37))
                                .text_color(tokens::moss_700()),
                        )
                        .child(
                            text(move || app.t("settings.toolsHeroTitle"))
                                .pt(px(6.0))
                                .text_size(px(22.0))
                                .line_height(px(29.0))
                                .font_weight(FontWeight(780))
                                .letter_spacing(px(-0.55))
                                .text_color(tokens::heading()),
                        )
                        .child(
                            text(move || app.t("settings.toolsHeroDesc"))
                                .pt(px(8.0))
                                .max_w(px(720.0))
                                .text_size(px(13.2))
                                .line_height(px(22.7))
                                .text_color(tokens::text_muted()),
                        )
                        .child(
                            view()
                                .flex_row()
                                .flex_wrap()
                                .gap(px(6.0))
                                .pt(px(14.0))
                                .child(hero_pill(move || app.t("settings.toolsPillAgents")))
                                .child(hero_pill(move || app.t("settings.toolsPillActive")))
                                .child(hero_pill(move || app.t("settings.toolsPillPreview"))),
                        ),
                ),
        )
}

fn examples_card(app: AppStore, copied_example: Signal<Option<usize>>) -> impl IntoElement {
    controls::card(
        view()
            .child(s::card_head_desc(
                move || app.t("bot.toolsExamplesHeading"),
                move || app.t("settings.toolsAskHint"),
            ))
            .child(each(
                move || EXAMPLE_KEYS.iter().copied().enumerate().collect::<Vec<_>>(),
                |(index, _)| *index,
                move |entry, _| {
                    let (index, key) = entry.get_untracked();
                    let text_to_copy = app.t(key);
                    let copy = text_to_copy.clone();
                    let copied_icon = move || copied_example.get() == Some(index);
                    let copied_label = move || copied_example.get() == Some(index);
                    view()
                        .flex_row()
                        .items_center()
                        .flex_wrap()
                        .justify_between()
                        .gap(px(10.0))
                        .gap_x(px(14.0))
                        .px(px(20.0))
                        .py(px(12.0))
                        .border_t_1()
                        .border_color(tokens::line_soft())
                        .child(
                            view().flex_1().min_w(px(280.0)).child(
                                text(text_to_copy)
                                    .text_size(px(13.0))
                                    .line_height(px(21.5))
                                    .text_color(move || theme().foreground),
                            ),
                        )
                        .child(s::soft_icon_button(
                            dynamic(move || {
                                if copied_icon() {
                                    icon(IconName::Check, 14.0).into_element()
                                } else {
                                    icon(IconName::Copy, 14.0).into_element()
                                }
                            }),
                            move || {
                                if copied_label() {
                                    app.t("common.copied")
                                } else {
                                    app.t("common.copy")
                                }
                            },
                            || false,
                            move || {
                                std::mem::drop(set_clipboard_text(copy.clone()));
                                copied_example.set(Some(index));
                                set_timeout(Duration::from_millis(1400), move || {
                                    if copied_example.get() == Some(index) {
                                        copied_example.set(None);
                                    }
                                });
                            },
                        ))
                },
            )),
    )
}

fn tools_card(app: AppStore) -> impl IntoElement {
    controls::card(
        view()
            .child(s::card_head_desc(
                move || app.t("bot.toolsCapabilitiesHeading"),
                move || app.t("settings.toolsCountHint"),
            ))
            .child(each(
                move || TOOL_ROWS.to_vec(),
                |(name, _)| *name,
                move |entry, _| {
                    let (name, desc_key) = entry.get_untracked();
                    view()
                        .flex_row()
                        .items_start()
                        .flex_wrap()
                        .gap(px(8.0))
                        .gap_x(px(12.0))
                        .px(px(20.0))
                        .py(px(11.0))
                        .border_t_1()
                        .border_color(tokens::line_soft())
                        .child(s::tool_chip(name))
                        .child(
                            view().flex_1().min_w(px(280.0)).child(
                                text(app.t(desc_key))
                                    .text_size(px(12.6))
                                    .line_height(px(20.4))
                                    .text_color(tokens::text_muted()),
                            ),
                        )
                },
            )),
    )
}

fn facts_card(
    app: AppStore,
    title_key: &'static str,
    facts: &[(&'static str, &'static str, IconName)],
) -> impl IntoElement {
    let facts = facts.to_vec();
    controls::card(
        view()
            .child(s::card_head(move || app.t(title_key)))
            .child(each(
                move || facts.clone(),
                |(title, _, _)| *title,
                move |entry, _| {
                    let (title_key, desc_key, icon_name) = entry.get_untracked();
                    view()
                        .flex_row()
                        .items_start()
                        .gap(px(10.0))
                        .px(px(20.0))
                        .py(px(13.0))
                        .border_t_1()
                        .border_color(tokens::line_soft())
                        .child(
                            view()
                                .flex_none()
                                .size(px(30.0))
                                .items_center()
                                .justify_center()
                                .rounded(px(10.0))
                                .border_1()
                                .border_color(tokens::line_soft())
                                .bg(tokens::surface_2())
                                .text_color(tokens::moss_700())
                                .child(icon(icon_name, 16.0)),
                        )
                        .child(
                            view()
                                .flex_1()
                                .min_w(px(0.0))
                                .child(
                                    text(app.t(title_key))
                                        .text_size(px(12.8))
                                        .line_height(px(18.0))
                                        .font_weight(FontWeight(700))
                                        .text_color(move || theme().foreground),
                                )
                                .child(
                                    text(app.t(desc_key))
                                        .pt(px(3.0))
                                        .text_size(px(12.2))
                                        .line_height(px(19.8))
                                        .text_color(tokens::text_muted()),
                                ),
                        )
                },
            )),
    )
}

fn skill_card(app: AppStore, skill_open: Signal<bool>) -> impl IntoElement {
    controls::card(
        view()
            .overflow_hidden()
            .rounded(px(20.0))
            .child(
                nsh_base::button()
                    .cursor_pointer()
                    .on_press(move || skill_open.update(|open| *open = !*open))
                    .w_full()
                    .px(px(20.0))
                    .py(px(16.0))
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .justify_start()
                    .hover(|s| s.bg(tokens::hover_bg()))
                    .focus_visible(|s| {
                        s.outline(px(2.0))
                            .outline_offset(px(-4.0))
                            .outline_color(tokens::moss_500())
                    })
                    .child(
                        view()
                            .flex_none()
                            .size(px(32.0))
                            .items_center()
                            .justify_center()
                            .rounded(px(10.0))
                            .border_1()
                            .border_color(tokens::line_soft())
                            .bg(tokens::surface_2())
                            .text_color(tokens::moss_700())
                            .child(icon(IconName::Terminal, 17.0)),
                    )
                    .child(
                        view().flex_1().min_w(px(0.0)).child(
                            text(move || app.t("settings.toolsSkillTitle"))
                                .text_size(px(14.0))
                                .line_height(px(19.0))
                                .font_weight(FontWeight(750))
                                .text_color(tokens::heading()),
                        ),
                    )
                    .child(
                        view()
                            .flex_none()
                            .text_color(tokens::text_faint())
                            .child(dynamic(move || {
                                if skill_open.get() {
                                    icon(IconName::ChevronUp, 16.0).into_element()
                                } else {
                                    icon(IconName::Expand, 16.0).into_element()
                                }
                            })),
                    ),
            )
            .child(when(
                move || skill_open.get(),
                move || {
                    view()
                        .flex_col()
                        .gap(px(10.0))
                        .px(px(20.0))
                        .pt(px(14.0))
                        .pb(px(18.0))
                        .border_t_1()
                        .border_color(tokens::line_soft())
                        .child(paragraph(app, "settings.toolsSkillIntro"))
                        .child(paragraph(app, "settings.toolsSkillNeeds"))
                        .child(
                            view()
                                .flex_row()
                                .flex_wrap()
                                .gap(px(6.0))
                                .child(s::code_chip("skills/nookmoor/SKILL.md"))
                                .child(s::code_chip("skills/nookmoor/scripts/call.mjs")),
                        )
                        .child(paragraph(app, "settings.toolsSkillRunPrefix"))
                        .child(
                            view()
                                .px(px(8.0))
                                .py(px(5.0))
                                .rounded(px(8.0))
                                .border_1()
                                .border_color(tokens::line_soft())
                                .bg(tokens::surface_2())
                                .font_family(s::mono_style())
                                .child(
                                    text("node skills/nookmoor/scripts/call.mjs get_usage")
                                        .text_size(px(11.5))
                                        .line_height(px(17.8))
                                        .text_color(tokens::text_2()),
                                ),
                        )
                        .child(
                            view()
                                .flex_row()
                                .items_start()
                                .gap(px(7.0))
                                .px(px(12.0))
                                .py(px(10.0))
                                .rounded(px(12.0))
                                .border_1()
                                .border_color(tokens::warning_line())
                                .bg(tokens::warning_bg())
                                .child(
                                    view()
                                        .flex_none()
                                        .pt(px(2.0))
                                        .text_color(tokens::warning_strong())
                                        .child(icon(IconName::ShieldCheck, 14.0)),
                                )
                                .child(
                                    text(move || app.t("settings.toolsSkillWarning"))
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .text_size(px(12.2))
                                        .line_height(px(19.5))
                                        .text_color(tokens::warning_strong()),
                                ),
                        )
                },
            )),
    )
}

fn paragraph(app: AppStore, key: &'static str) -> impl IntoElement {
    text(move || app.t(key))
        .text_size(px(12.4))
        .line_height(px(20.8))
        .text_color(tokens::text_muted())
}
