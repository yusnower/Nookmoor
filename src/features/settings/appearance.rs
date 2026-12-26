//! Appearance tab: display language (nine locales or follow the system)
//! and the light / dark / system color scheme.

use nsh_base::theme;
use nsh_core::{platform::Appearance, prelude::*};

use crate::state::i18n::{Locale, LOCALES};
use crate::state::AppStore;
use crate::ui::controls;
use crate::ui::icons::{icon, IconName};
use crate::ui::theme as tokens;

use super::ui as s;

pub(super) fn appearance_tab(app: AppStore) -> impl IntoElement {
    view().gap(px(18.0)).child(controls::card(
        view()
            .child(s::card_head_desc(
                move || app.t("appearance.title"),
                move || app.t("appearance.description"),
            ))
            .child(language_row(app))
            .child(follow_row(app))
            .child(theme_row(app)),
    ))
}

fn language_row(app: AppStore) -> impl IntoElement {
    let items = LOCALES
        .iter()
        .map(|locale| (locale.tag().to_string(), locale.label().to_string()))
        .collect::<Vec<_>>();
    s::setting_row(
        s::row_copy(
            move || app.t("appearance.language"),
            move || app.t("appearance.languageHint"),
        ),
        view().flex_none().max_w_full().child({
            let trigger = view()
                .test_id("settings-language-trigger")
                .label(move || app.t("appearance.language"))
                .w(px(210.0))
                .h(px(38.0))
                .px(px(10.0))
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .rounded(px(10.0))
                .border_1()
                .border_color(tokens::line_strong())
                .bg(move || theme().card)
                .hover(|s| s.border_color(tokens::moss_500()))
                .child(
                    text(move || app.locale().label())
                        .text_size(px(13.0))
                        .line_height(px(18.0))
                        .text_color(move || theme().foreground),
                )
                .child(icon(IconName::Expand, 14.0).text_color(tokens::text_muted()));
            controls::select_menu(
                items,
                move || Some(app.locale().tag().to_string()),
                move |tag| {
                    if let Some(locale) = Locale::parse(&tag) {
                        app.set_locale_preference(Some(locale));
                    }
                },
                trigger,
                210.0,
            )
            .into_element()
        }),
    )
}

fn follow_row(app: AppStore) -> impl IntoElement {
    s::setting_row(
        s::row_copy_only(move || app.t("appearance.follow")),
        s::switch(
            move || app.locale_preference().is_none(),
            || false,
            move || app.t("appearance.follow"),
            move |next| app.set_locale_preference(if next { None } else { Some(app.locale()) }),
        ),
    )
}

fn theme_row(app: AppStore) -> impl IntoElement {
    s::setting_row(
        s::row_copy(
            move || app.t("appearance.theme"),
            move || app.t("appearance.themeHint"),
        ),
        view()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(4.0))
            .p(px(4.0))
            .rounded(px(13.0))
            .border_1()
            .border_color(tokens::line_soft())
            .bg(tokens::segmented())
            .child(theme_button(
                app,
                Appearance::System,
                "appearance.system",
                IconName::Monitor,
            ))
            .child(theme_button(
                app,
                Appearance::Light,
                "appearance.light",
                IconName::Sun,
            ))
            .child(theme_button(
                app,
                Appearance::Dark,
                "appearance.dark",
                IconName::Moon,
            )),
    )
}

fn theme_button(
    app: AppStore,
    appearance: Appearance,
    key: &'static str,
    icon_name: IconName,
) -> impl IntoElement {
    let selected = move || app.appearance() == appearance;
    nsh_base::button()
        .cursor_pointer()
        .selected(selected)
        .on_press(move || app.set_appearance(appearance))
        .min_h(px(32.0))
        .px(px(12.0))
        .py(px(6.0))
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .rounded(px(9.0))
        .hover(|s| s.text_color(tokens::heading()))
        .selected_style(|s| s.bg(tokens::panel_hover()).shadow_sm())
        .child(icon(icon_name, 16.0).text_color(move || {
            if selected() {
                tokens::moss_700()()
            } else {
                tokens::text_muted()()
            }
        }))
        .child(
            text(move || app.t(key))
                .text_size(px(13.0))
                .line_height(px(17.0))
                .font_weight(FontWeight(650))
                .text_color(move || {
                    if selected() {
                        tokens::moss_700()()
                    } else {
                        tokens::text_muted()()
                    }
                }),
        )
}
