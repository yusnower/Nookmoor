//! Settings feature: Models & agents, MCP & Skills, Appearance, General,
//! About, account quota / local usage, and the Markdown / image file preview
//! host.
//!
//! Public entry points (wired by the shell):
//! - [`settings_page`]: the `Route::Settings` page.
//! - [`profile_form_modal`]: the create/edit profile dialog host.
//! - [`file_preview_host`]: the global file preview overlay host.

mod about;
mod appearance;
mod general;
mod models;
mod preview;
mod profile_form;
mod tools;
mod ui;

use nsh_core::prelude::*;

use crate::state::{AppStore, UiStore};
use crate::ui::icons::{icon, IconName};
use crate::ui::theme as tokens;

pub use preview::file_preview_host;
pub use profile_form::profile_form_modal;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
enum SettingsTab {
    #[default]
    Models,
    Tools,
    Appearance,
    General,
    About,
}

impl SettingsTab {
    const ALL: [SettingsTab; 5] = [
        SettingsTab::Models,
        SettingsTab::Tools,
        SettingsTab::Appearance,
        SettingsTab::General,
        SettingsTab::About,
    ];

    fn key(self) -> &'static str {
        match self {
            Self::Models => "settings.models",
            Self::Tools => "settings.tools",
            Self::Appearance => "settings.appearance",
            Self::General => "settings.general",
            Self::About => "settings.about",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Self::Models => IconName::Sparkles,
            Self::Tools => IconName::Wrench,
            Self::Appearance => IconName::Palette,
            Self::General => IconName::Sliders,
            Self::About => IconName::Info,
        }
    }
}

/// Settings route page: header plus the section tabs.
pub fn settings_page(app: AppStore, ui: UiStore) -> impl IntoElement {
    let tab = signal(SettingsTab::Models);
    view()
        .flex_1()
        .min_h(px(0.0))
        .flex_col()
        .child(
            view()
                .flex_shrink_0()
                .flex_row()
                .flex_wrap()
                .items_end()
                .justify_between()
                .gap(px(16.0))
                .px(px(30.0))
                .pt(px(4.0))
                .pb(px(14.0))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(240.0))
                        .gap(px(0.0))
                        .child(
                            text(move || app.t("settings.eyebrow"))
                                .text_size(px(10.5))
                                .line_height(px(14.0))
                                .font_weight(FontWeight(750))
                                .letter_spacing(px(1.3))
                                .text_color(tokens::text_faint()),
                        )
                        .child(
                            text(move || app.t("nav.settings"))
                                .pt(px(3.0))
                                .text_size(px(26.0))
                                .line_height(px(31.2))
                                .font_weight(FontWeight(800))
                                .letter_spacing(px(-0.91))
                                .text_color(tokens::heading()),
                        )
                        .child(
                            text(move || app.t("settings.description"))
                                .pt(px(4.0))
                                .text_size(px(13.0))
                                .line_height(px(19.0))
                                .text_color(tokens::text_muted()),
                        ),
                )
                .child(tabs(app, tab)),
        )
        .child(
            scroll()
                .wheel_line_height(px(36.0))
                .flex_1()
                .min_h(px(0.0))
                .w_full()
                .child(
                    view().w_full().px(px(30.0)).pt(px(4.0)).pb(px(38.0)).child(
                        view()
                            .w_full()
                            .max_w(px(980.0))
                            .self_center()
                            .child(dynamic(move || {
                                let selected = tab.get();
                                untracked(|| match selected {
                                    SettingsTab::Models => {
                                        models::models_tab(app, ui).into_element()
                                    }
                                    SettingsTab::Tools => tools::tools_tab(app).into_element(),
                                    SettingsTab::Appearance => {
                                        appearance::appearance_tab(app).into_element()
                                    }
                                    SettingsTab::General => {
                                        general::general_tab(app).into_element()
                                    }
                                    SettingsTab::About => about::about_tab(app, ui).into_element(),
                                })
                            })),
                    ),
                ),
        )
}

fn tabs(app: AppStore, tab: Signal<SettingsTab>) -> impl IntoElement {
    nsh_base::tabs()
        .accessibility_label(move || Some(SharedString::from(app.t("settings.sections"))))
        .flex_row()
        .flex_wrap()
        .flex_none()
        .items_center()
        .gap(px(3.0))
        .p(px(4.0))
        .rounded(px(14.0))
        .border_1()
        .border_color(tokens::line_soft())
        .bg(tokens::segmented())
        .child(each(
            move || SettingsTab::ALL.to_vec(),
            |item| *item,
            move |item, _| {
                let item = item.get_untracked();
                nsh_base::tab()
                    .selected(move || tab.get() == item)
                    .accessibility_label(move || Some(SharedString::from(app.t(item.key()))))
                    .on_press(move || tab.set(item))
                    .h(px(34.0))
                    .px(px(13.0))
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .gap(px(6.0))
                    .rounded(px(11.0))
                    .text_color(move || {
                        if tab.get() == item {
                            tokens::heading()()
                        } else {
                            tokens::text_muted()()
                        }
                    })
                    .hover(|s| s.text_color(tokens::heading()))
                    .selected_style(|s| s.bg(tokens::panel_hover()).shadow_sm())
                    .child(icon(item.icon(), 16.0).text_color(move || {
                        if tab.get() == item {
                            tokens::moss_600()()
                        } else {
                            tokens::text_faint()()
                        }
                    }))
                    .child(
                        text(move || app.t(item.key()))
                            .text_size(px(13.0))
                            .line_height(px(17.0))
                            .font_weight(FontWeight(650))
                            .text_color(move || {
                                if tab.get() == item {
                                    tokens::heading()()
                                } else {
                                    tokens::text_muted()()
                                }
                            }),
                    )
            },
        ))
}
