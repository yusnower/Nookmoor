//! General tab: default model, notification switches and the shortcut tip.

use nookmoor_core::models::Settings;
use nsh_base::theme;
use nsh_core::prelude::*;

use crate::state::{i18n, AppStore, NoticeTone};
use crate::ui::controls;
use crate::ui::icons::{icon, IconName};
use crate::ui::theme as tokens;

use super::ui as s;

pub(super) fn general_tab(app: AppStore) -> impl IntoElement {
    let saving = signal(false);

    view()
        .gap(px(18.0))
        .child(defaults_card(app, saving))
        .child(notifications_card(app, saving))
        .child(shortcut_tip(app))
}

fn save_settings(app: AppStore, saving: Signal<bool>, next: Settings) {
    if saving.get_untracked() {
        return;
    }
    saving.set(true);
    app.run_with(
        move |core| async move { core.save_settings_shared(next).await },
        move |store, result| {
            saving.set(false);
            match result {
                Ok(data) => store.apply_shared_snapshot(data),
                Err(raw) => store.notify(
                    store.t("settings.saveFailed"),
                    i18n::error_message(store.locale(), &raw),
                    NoticeTone::Error,
                ),
            }
        },
    );
}

fn defaults_card(app: AppStore, saving: Signal<bool>) -> impl IntoElement {
    let options = app.with_data(|data| {
        let enabled = data
            .profiles
            .iter()
            .filter(|profile| profile.enabled)
            .collect::<Vec<_>>();
        let source = if enabled.is_empty() {
            data.profiles.iter().collect::<Vec<_>>()
        } else {
            enabled
        };
        source
            .into_iter()
            .map(|profile| (profile.id.clone(), profile.name.clone()))
            .collect::<Vec<_>>()
    });
    let items = options.clone();
    let fallback_id = options.first().map(|(id, _)| id.clone());
    let fallback_value = fallback_id.clone();
    let options_for_trigger = std::rc::Rc::new(options.clone());
    let chosen_name = move || {
        let current = app
            .with_data(|data| data.settings.default_model_id.clone())
            .or_else(|| fallback_value.clone());
        let options = options_for_trigger.clone();
        current
            .and_then(|id| {
                options
                    .iter()
                    .find(|(profile_id, _)| *profile_id == id)
                    .map(|(_, name)| name.clone())
            })
            .unwrap_or_else(|| "—".to_string())
    };

    controls::card(
        view()
            .child(s::card_head_desc(
                move || app.t("settings.defaults"),
                move || app.t("settings.defaultHint"),
            ))
            .child(s::setting_row(
                s::row_copy(
                    move || app.t("settings.defaultModel"),
                    move || app.t("settings.defaultAgent"),
                ),
                view().flex_none().w(px(240.0)).child({
                    let trigger = view()
                        .test_id("settings-default-model-trigger")
                        .label(move || app.t("settings.defaultModel"))
                        .w_full()
                        .h(px(36.0))
                        .px(px(12.0))
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .rounded(px(12.0))
                        .border_1()
                        .border_color(tokens::line_strong())
                        .bg(move || theme().popover)
                        .style_when(move || saving.get(), |s| s.opacity(0.6))
                        .child(
                            text(chosen_name)
                                .text_size(px(13.0))
                                .line_height(px(18.0))
                                .text_color(move || theme().foreground)
                                .number_of_lines(1),
                        )
                        .child(icon(IconName::Expand, 14.0).text_color(tokens::text_faint()));
                    controls::select_menu(
                        items,
                        move || {
                            app.with_data(|data| {
                                data.settings
                                    .default_model_id
                                    .clone()
                                    .or_else(|| fallback_id.clone())
                            })
                        },
                        move |id| {
                            let current =
                                app.with_data(|data| data.settings.default_model_id.clone());
                            if current.as_deref() == Some(id.as_str()) {
                                return;
                            }
                            let next = Settings {
                                default_model_id: Some(id),
                                ..app.with_data(|data| data.settings.clone())
                            };
                            save_settings(app, saving, next);
                        },
                        trigger,
                        240.0,
                    )
                    .into_element()
                }),
            )),
    )
}

fn notifications_card(app: AppStore, saving: Signal<bool>) -> impl IntoElement {
    let reminders_copy = view()
        .flex_1()
        .min_w(px(200.0))
        .gap(px(3.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(icon(IconName::AtSign, 15.0).text_color(tokens::moss_600()))
                .child(
                    text(move || app.t("settings.reminders"))
                        .text_size(px(13.5))
                        .line_height(px(19.0))
                        .font_weight(FontWeight(650))
                        .text_color(move || theme().foreground),
                ),
        )
        .child(
            text(move || app.t("settings.remindersHint"))
                .text_size(px(12.3))
                .line_height(px(19.7))
                .text_color(tokens::text_muted()),
        );

    let reminders_switch = s::switch(
        move || app.with_data(|data| data.settings.notifications),
        move || saving.get(),
        move || app.t("settings.reminders"),
        move |next| {
            let settings = Settings {
                notifications: next,
                ..app.with_data(|data| data.settings.clone())
            };
            save_settings(app, saving, settings);
        },
    );

    let details_switch = s::switch(
        move || app.with_data(|data| data.settings.auto_open_task_detail),
        move || saving.get(),
        move || app.t("settings.openDetails"),
        move |next| {
            let settings = Settings {
                auto_open_task_detail: next,
                ..app.with_data(|data| data.settings.clone())
            };
            save_settings(app, saving, settings);
        },
    );

    controls::card(
        view()
            .child(s::card_head_desc(
                move || app.t("settings.notifications"),
                move || app.t("settings.notifyHint"),
            ))
            .child(s::setting_row(reminders_copy, reminders_switch))
            .child(s::setting_row(
                s::row_copy(
                    move || app.t("settings.openDetails"),
                    move || app.t("settings.openDetailsHint"),
                ),
                details_switch,
            )),
    )
}

fn shortcut_tip(app: AppStore) -> impl IntoElement {
    let shortcut = if cfg!(target_os = "macos") {
        "⌘ + Enter"
    } else {
        "Ctrl + Enter"
    };
    s::tip_box(
        IconName::Info,
        move || app.t("common.tip"),
        move || app.t_with("settings.shortcuts", &[("shortcut", shortcut)]),
    )
}
