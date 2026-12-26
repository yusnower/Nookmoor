//! About tab: brand hero, runtime details, storage path copy and sample
//! data reset.

use std::time::Duration;

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::domain::format::shorten_path;
use crate::state::ui::{ConfirmRequest, ConfirmTone, LocalizedText, Route};
use crate::state::{i18n, AppStore, NoticeTone, UiStore};
use crate::ui::controls::{self, ButtonVariant};
use crate::ui::icons::{brand_mark, icon, IconName};
use crate::ui::theme as tokens;

use super::ui as s;

pub(super) fn about_tab(app: AppStore, ui: UiStore) -> impl IntoElement {
    let copied = signal(false);

    view()
        .gap(px(18.0))
        .child(hero(app))
        .child(runtime_card(app, copied))
        .child(reset_card(app, ui))
        .child(footer(app))
}

fn hero(app: AppStore) -> impl IntoElement {
    let version = move || {
        app.with_data(|data| {
            if data.meta.version.trim().is_empty() {
                "—".to_string()
            } else {
                data.meta.version.clone()
            }
        })
    };
    let tech = ["Rust", "Native Shell", "ACP", "JSON-RPC"];

    view()
        .relative()
        .overflow_hidden()
        .rounded(px(22.0))
        .border_1()
        .border_color(move || theme().border)
        .bg_linear_to_br()
        .gradient_from(move || theme().card)
        .gradient_to(tokens::surface_2())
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
                .items_start()
                .gap(px(16.0))
                .px(px(24.0))
                .py(px(22.0))
                .child(brand_mark(58.0))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .flex_wrap()
                                .gap(px(8.0))
                                .child(
                                    text("Nookmoor")
                                        .text_size(px(24.0))
                                        .line_height(px(29.0))
                                        .font_weight(FontWeight(800))
                                        .letter_spacing(px(-0.72))
                                        .text_color(tokens::heading()),
                                )
                                .child(s::pill(
                                    move || format!("v{}", version()),
                                    s::PillTone::Lime,
                                )),
                        )
                        .child(
                            text(move || app.t("about.description"))
                                .pt(px(8.0))
                                .max_w(px(660.0))
                                .text_size(px(13.5))
                                .line_height(px(23.8))
                                .text_color(tokens::text_muted()),
                        )
                        .child(
                            view()
                                .flex_row()
                                .flex_wrap()
                                .gap(px(6.0))
                                .pt(px(14.0))
                                .child(each(
                                    move || tech.to_vec(),
                                    |name| *name,
                                    move |name, _| {
                                        let name = name.get_untracked();
                                        view()
                                            .h(px(24.0))
                                            .px(px(9.0))
                                            .items_center()
                                            .justify_center()
                                            .rounded_full()
                                            .border_1()
                                            .border_color(move || theme().border)
                                            .bg(move || theme().popover)
                                            .child(
                                                text(name)
                                                    .text_size(px(11.0))
                                                    .line_height(px(15.0))
                                                    .font_weight(FontWeight(650))
                                                    .text_color(tokens::text_2()),
                                            )
                                    },
                                )),
                        ),
                ),
        )
}

fn info_row(
    icon_name: IconName,
    title: impl IntoReactive<SharedString>,
    description: impl IntoReactive<SharedString>,
) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .gap(px(11.0))
        .px(px(20.0))
        .py(px(14.0))
        .border_t_1()
        .border_color(tokens::line_soft())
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
                .child(icon(icon_name, 16.0)),
        )
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    text(title)
                        .text_size(px(13.0))
                        .line_height(px(18.0))
                        .font_weight(FontWeight(650))
                        .text_color(move || theme().foreground),
                )
                .child(
                    text(description)
                        .pt(px(2.0))
                        .text_size(px(12.2))
                        .line_height(px(19.3))
                        .text_color(tokens::text_muted()),
                ),
        )
}

fn runtime_card(app: AppStore, copied: Signal<bool>) -> impl IntoElement {
    let runtime_desc = move || {
        if app.with_data(|data| data.meta.desktop) {
            app.t("about.desktop")
        } else {
            app.t("about.browser")
        }
    };
    let storage_desc = move || {
        let (desktop, dir) = app.with_data(|data| (data.meta.desktop, data.meta.data_dir.clone()));
        if desktop {
            shorten_path(&dir)
        } else {
            app.t("preview.storage")
        }
    };
    let storage_desc_mono = storage_desc;
    let copy_dir = move || {
        let dir = app.with_data(|data| data.meta.data_dir.clone());
        std::mem::drop(set_clipboard_text(dir));
        copied.set(true);
        set_timeout(Duration::from_millis(1400), move || {
            copied.set(false);
        });
    };
    let copy_icon = dynamic(move || {
        if copied.get() {
            icon(IconName::Check, 14.0).into_element()
        } else {
            icon(IconName::Copy, 14.0).into_element()
        }
    });
    let copy_label = move || {
        if copied.get() {
            app.t("common.copied")
        } else {
            app.t("about.copyPath")
        }
    };

    controls::card(
        view()
            .child(s::card_head_desc(
                move || app.t("about.runtimeInfo"),
                move || app.t("about.local"),
            ))
            .child(info_row(
                IconName::Monitor,
                move || app.t("about.runtime"),
                runtime_desc,
            ))
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(11.0))
                    .px(px(20.0))
                    .py(px(14.0))
                    .border_t_1()
                    .border_color(tokens::line_soft())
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
                            .child(icon(IconName::FolderOpen, 16.0)),
                    )
                    .child(
                        view()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(
                                text(move || app.t("about.storage"))
                                    .text_size(px(13.0))
                                    .line_height(px(18.0))
                                    .font_weight(FontWeight(650))
                                    .text_color(move || theme().foreground),
                            )
                            .child(
                                text(storage_desc_mono)
                                    .pt(px(2.0))
                                    .text_size(px(11.5))
                                    .line_height(px(18.2))
                                    .font_family(s::mono_style())
                                    .text_color(tokens::text_muted())
                                    .number_of_lines(2),
                            ),
                    )
                    .child(s::soft_icon_button(
                        copy_icon,
                        copy_label,
                        || false,
                        copy_dir,
                    )),
            )
            .child(info_row(
                IconName::ShieldCheck,
                "Agent Client Protocol",
                "JSON-RPC over stdio · initialize / session/new / session/prompt / session/update / session/request_permission",
            )),
    )
}

fn reset_card(app: AppStore, ui: UiStore) -> impl IntoElement {
    let reset = move || {
        let request = ConfirmRequest {
            title: LocalizedText::key("settings.resetQuestion"),
            message: LocalizedText::key("settings.resetWarning"),
            confirm_label: Some(LocalizedText::key("settings.reset")),
            cancel_label: None,
            tone: ConfirmTone::Danger,
            on_confirm: std::rc::Rc::new(move || {
                app.run_with(
                    move |core| async move { core.reset_demo_shared().await },
                    move |store, result| match result {
                        Ok(data) => {
                            store.apply_shared_snapshot(data);
                            store.notify(
                                store.t("settings.resetDone"),
                                store.t("settings.resetInfo"),
                                NoticeTone::Success,
                            );
                            ui.navigate(Route::Bots);
                        }
                        Err(raw) => store.notify(
                            store.t("settings.resetFailed"),
                            i18n::error_message(store.locale(), &raw),
                            NoticeTone::Error,
                        ),
                    },
                );
            }),
        };
        ui.confirm(request);
    };
    controls::card(
        view()
            .child(s::card_head_desc(
                move || app.t("settings.reset"),
                move || app.t("about.samples"),
            ))
            .child(s::setting_row(
                s::row_copy(
                    move || app.t("about.restart"),
                    move || app.t("about.overwrite"),
                ),
                s::action_icon_button(
                    icon(IconName::Refresh, 15.0),
                    move || app.t("settings.reset"),
                    ButtonVariant::QuietDanger,
                    false,
                    || false,
                    reset,
                ),
            )),
    )
}

fn footer(app: AppStore) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .justify_center()
        .flex_wrap()
        .gap(px(7.0))
        .pt(px(4.0))
        .child(brand_mark(18.0))
        .child(
            text(move || app.t("about.footer"))
                .text_size(px(11.5))
                .line_height(px(16.0))
                .text_color(tokens::text_faint()),
        )
        .child(
            text("·")
                .text_size(px(11.5))
                .line_height(px(16.0))
                .text_color(tokens::text_faint()),
        )
        .child(
            text(move || app.t("about.tagline"))
                .text_size(px(11.5))
                .line_height(px(16.0))
                .text_color(tokens::text_faint()),
        )
}
