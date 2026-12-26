//! The composer: native multiline input with Enter/Shift+Enter semantics,
//! Markdown list continuation, @ mentions, image attachments (picker,
//! paste, drop) and the send/stop controls with the model selector.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::features::chat::state::ChatController;
use crate::features::chat::ui::{self, ChatIcon};
use crate::features::chat::ChatMode;
use crate::features::mention::{mention_panel, MentionItem};
use crate::state::AppStore;
use crate::ui::theme as tokens;

/// Static build-time settings for one composer instance. The running and
/// cancelling states are read reactively from the store draft, so they stay
/// correct as turns start and finish.
pub(crate) struct ComposerArgs {
    pub placeholder: String,
    pub hero: bool,
    pub auto_focus: bool,
    pub disabled: bool,
    pub weight_only_when_running: bool,
}

pub(crate) fn composer_bar(
    app: AppStore,
    controller: ChatController,
    args: ComposerArgs,
) -> AnyElement {
    let drag_hover = signal(false);
    let hero = args.hero;
    let radius = if hero { px(24.0) } else { px(20.0) };
    let running = computed(move || controller.draft_running());
    let cancelling = computed(move || controller.draft_cancelling());
    let disabled = move || args.disabled || controller.sending_new.get();
    let profile_memo = computed(move || controller.picker.profile_id.get());

    let input = nsh_base::input()
        .test_id("chat-input")
        .element_ref(&controller.mention.anchor_ref)
        .multiline(true)
        .submit_behavior(SubmitBehavior::Submit)
        .value(move || controller.input_value())
        .selected_range(move || controller.program_selection.get())
        .placeholder(move || args.placeholder.clone())
        .placeholder_color(move || color(tokens::text_faint()()))
        .caret_color(move || color(tokens::moss_500()()))
        .auto_focus(args.auto_focus)
        .disabled(disabled)
        .w_full()
        .min_h(px(if hero { 62.0 } else { 30.0 }))
        .max_h(px(if hero { 240.0 } else { 200.0 }))
        .pl(px(2.0))
        .pr(px(if hero { 5.0 } else { 4.0 }))
        .pt(px(if hero { 3.0 } else { 2.0 }))
        .pb(px(if hero { 15.0 } else { 10.0 }))
        .text_size(px(if hero { 16.0 } else { 14.5 }))
        .line_height(px(if hero { 26.0 } else { 24.0 }))
        .text_color(move || theme().foreground)
        .on_change(move |text: &str| {
            let (start, end) = controller.selection.get_untracked();
            controller.on_composer_change(text, start as usize, end as usize);
        })
        .on_selection_change(move |selection: &Selection| {
            controller.on_selection_change(selection.start, selection.end);
        })
        .on_caret_move(move |event: &CaretEvent| {
            controller.mention.set_anchor(event.page_bounds);
        })
        .on_submit(move |_text: &str| {
            controller.on_composer_submit();
        })
        .on_key_press(move |key: &str| {
            controller.on_composer_key(key);
        })
        .on_composition_change(move |composition: &Composition| {
            controller.on_composition_change(composition.composing);
        })
        .on_paste(move |event: &PasteEvent| {
            let files = event
                .files
                .iter()
                .map(|file| (file.name.clone(), file.mime.clone(), file.data.clone()))
                .collect();
            controller.on_composer_paste(&event.text, files, event.uris.clone());
        });

    let mut bar = view()
        .relative()
        .w_full()
        .flex_col()
        .rounded(radius)
        .border_1()
        .border_color(move || tokens::line()())
        .bg(move || theme().card)
        .shadow_sm()
        .when(hero, |b| {
            b.pl(px(17.0)).pr(px(15.0)).pt(px(16.0)).pb(px(11.0))
        })
        .when(!hero, |b| {
            b.pl(px(13.0)).pr(px(11.0)).pt(px(11.0)).pb(px(9.0))
        })
        .on_file_drag_enter({
            move |_event: &FileDragEvent| {
                drag_hover.set(true);
            }
        })
        .on_file_drag_leave({
            move || {
                drag_hover.set(false);
            }
        })
        .on_file_drop({
            move |event: &FileDropEvent| {
                drag_hover.set(false);
                let paths: Vec<String> = event
                    .uris
                    .iter()
                    .map(|uri| crate::domain::links::resolve_local_path(uri, None))
                    .collect();
                if !paths.is_empty() {
                    controller.add_attachments_from_paths(paths);
                }
                let images: Vec<(String, Vec<u8>)> = event
                    .files
                    .iter()
                    .filter(|file| logic_is_image(&file.name, &file.mime))
                    .map(|file| (file.mime.clone(), file.data.as_ref().to_vec()))
                    .collect();
                if !images.is_empty() {
                    controller.add_pasted_images(images);
                }
            }
        })
        .on_key_down(move |event: &KeyEvent| {
            // Cmd/Ctrl+Enter also sends (plain Enter goes through
            // `on_submit`; Shift+Enter breaks the line natively).
            let secondary = if cfg!(target_os = "macos") {
                event.modifiers.cmd
            } else {
                event.modifiers.ctrl
            };
            if event.key == "Enter" && secondary && !event.is_composing {
                controller.send();
            }
        });

    // Mention tokens, attachment chips and preparing cue.
    bar = bar.child(when(
        move || {
            !controller.attachments.get().is_empty()
                || controller.preparing.get() > 0
                || !controller.composer_bot_mentions().is_empty()
        },
        move || {
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(6.0))
                .mb(px(8.0))
                .px(px(2.0))
                .child(dynamic(move || {
                    let mentions = controller.composer_bot_mentions();
                    if mentions.is_empty() {
                        return view().into_element();
                    }
                    let mut row = view().flex_row().flex_wrap().items_center().gap(px(6.0));
                    for (start, end, item) in mentions {
                        if let MentionItem::Bot {
                            name,
                            avatar,
                            accent,
                            ..
                        } = item
                        {
                            let accent_key = tokens::normalize_accent(&accent);
                            let aria = app.t_with("mention.change", &[("name", &name)]);
                            row = row.child(
                                nsh_base::button()
                                    .cursor_pointer()
                                    .test_id("composer-mention-token")
                                    .accessibility_label(aria)
                                    .on_press(move || controller.begin_retarget_mention(start, end))
                                    .h(px(28.0))
                                    .pl(px(3.0))
                                    .pr(px(8.0))
                                    .flex_row()
                                    .items_center()
                                    .gap(px(5.0))
                                    .rounded_full()
                                    .border_1()
                                    .border_color(move || {
                                        tokens::accent_solid(accent_key)().opacity(0.28)
                                    })
                                    .bg(tokens::accent_bg(accent_key))
                                    .hover(|s| s.shadow_sm())
                                    .focus_visible(|s| {
                                        s.outline(px(2.0)).outline_color(move || theme().ring)
                                    })
                                    .child(
                                        view()
                                            .size(px(20.0))
                                            .flex_none()
                                            .items_center()
                                            .justify_center()
                                            .rounded(px(7.0))
                                            .bg(move || theme().card.opacity(0.75))
                                            .child(
                                                text(avatar)
                                                    .text_size(px(11.0))
                                                    .line_height(px(14.0))
                                                    .text_color(tokens::accent_fg(accent_key)),
                                            ),
                                    )
                                    .child(
                                        text(format!("@{name}"))
                                            .text_size(px(11.5))
                                            .line_height(px(15.0))
                                            .font_weight(FontWeight(650))
                                            .text_color(tokens::accent_fg(accent_key)),
                                    ),
                            );
                        }
                    }
                    row.into_element()
                }))
                .child(each(
                    move || controller.attachments.get(),
                    |attachment: &nookmoor_core::models::Attachment| attachment.id.clone(),
                    move |attachment, _| {
                        ui::attachment_chip(
                            app,
                            controller,
                            attachment.get_untracked(),
                            true,
                            false,
                        )
                    },
                ))
                .child(when(
                    move || controller.preparing.get() > 0,
                    move || {
                        view()
                            .h(px(36.0))
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .px(px(10.0))
                            .rounded(px(11.0))
                            .border_1()
                            .border_dashed()
                            .border_color(move || theme().border)
                            .bg(tokens::surface_2())
                            .child(spinner())
                            .child(
                                text(move || app.t("attachment.preparing"))
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight(600))
                                    .text_color(tokens::text_muted()),
                            )
                            .into_element()
                    },
                ))
                .into_element()
        },
    ));

    bar = bar.child(input);

    // Tool row: attach + mention on the left; model/usage, stop and send on the right.
    let attach = nsh_base::button()
        .cursor_pointer()
        .test_id("composer-attach")
        .size(px(32.0))
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(10.0))
        .text_color(tokens::text_muted())
        .accessibility_label(move || Some(SharedString::from(app.t("attachment.add"))))
        .disabled(disabled)
        .hover(|s| {
            s.bg(tokens::hover_bg())
                .text_color(move || theme().foreground)
        })
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .disabled_style(|s| s.opacity(0.4))
        .on_press(move || controller.add_attachments_from_picker())
        .child(ui::icon(ChatIcon::Paperclip, 17.0));
    let mention = nsh_base::button()
        .cursor_pointer()
        .test_id("composer-mention")
        .size(px(32.0))
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(10.0))
        .text_color(tokens::text_muted())
        .accessibility_label(move || Some(SharedString::from(app.t("attachment.mention"))))
        .disabled(disabled)
        .hover(|s| {
            s.bg(tokens::hover_bg())
                .text_color(move || theme().foreground)
        })
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .disabled_style(|s| s.opacity(0.4))
        .on_press(move || controller.trigger_mention())
        .child(ui::icon(ChatIcon::AtSign, 17.0));

    let selector = ui::model_selector(
        app,
        controller.picker,
        running,
        args.weight_only_when_running,
        hero,
        Some(profile_memo),
        match controller.mode() {
            ChatMode::Task => ui::TASK_CHAT_MODEL_IDS,
            _ => ui::CHAT_MODEL_IDS,
        },
    );

    let stop = when(running, move || {
        let label = if cancelling.get() {
            app.t("chat.stopping")
        } else {
            app.t("chat.stop")
        };
        nsh_base::button()
            .cursor_pointer()
            .test_id("chat-stop")
            .size(px(36.0))
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(12.0))
            .border_1()
            .border_color(tokens::danger_line())
            .bg(tokens::danger_bg())
            .text_color(tokens::danger())
            .opacity(if cancelling.get() { 0.65 } else { 1.0 })
            .accessibility_label(label)
            .disabled(cancelling)
            .hover(|s| s.bg(tokens::danger_line()))
            .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
            .on_press(move || controller.stop())
            .child(if cancelling.get() {
                text("…")
                    .text_size(px(18.0))
                    .font_weight(FontWeight::BOLD)
                    .into_element()
            } else {
                view()
                    .test_id("chat-stop-glyph")
                    .size(px(20.0))
                    .rounded(px(5.0))
                    .bg(tokens::danger())
                    .into_element()
            })
            .into_element()
    });

    let send_active = move || controller.can_send();
    let running_label = running;
    let send = nsh_base::button()
        .cursor_pointer()
        .test_id("chat-send")
        .size(px(36.0))
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(12.0))
        .shadow_sm()
        .accessibility_label(move || {
            Some(SharedString::from(app.t(if running_label.get() {
                "chat.followUp"
            } else {
                "chat.send"
            })))
        })
        .bg(move || {
            if send_active() {
                tokens::send_bg()()
            } else {
                tokens::send_disabled_bg()()
            }
        })
        .text_color(move || {
            if send_active() {
                tokens::send_fg()()
            } else {
                tokens::send_disabled_fg()()
            }
        })
        .hover(|s| s.bg(tokens::send_hover()))
        .active(|s| s.opacity(0.85))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .disabled(move || !send_active())
        .on_press(move || controller.send())
        .child(ui::icon(ChatIcon::ArrowUp, 18.0));

    bar = bar.child(
        view()
            .w_full()
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(4.0))
                    .min_w(px(0.0))
                    .flex_1()
                    .child(attach)
                    .child(mention),
            )
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(7.0))
                    .flex_none()
                    .child(selector)
                    .child(stop)
                    .child(send),
            ),
    );

    // The @ mention suggestion panel floats near the caret.
    let bar = bar.child(when(
        move || controller.mention_open(),
        move || {
            mention_panel(app, controller.mention, move |item| {
                controller.select_mention(item);
            })
        },
    ));

    // Drop affordance.
    let bar = bar.child(when(
        move || drag_hover.get(),
        move || {
            view()
                .absolute()
                .inset(px(-1.0))
                .items_center()
                .justify_center()
                .gap(px(8.0))
                .rounded(radius)
                .bg(tokens::lime_soft())
                .border_2()
                .border_dashed()
                .border_color(tokens::moss_500())
                .text_color(tokens::moss_700())
                .child(ui::icon(ChatIcon::Paperclip, 18.0))
                .child(
                    text(move || app.t("attachment.drop"))
                        .text_size(px(13.5))
                        .font_weight(FontWeight(700)),
                )
                .into_element()
        },
    ));

    bar.into_element()
}

fn spinner() -> AnyElement {
    text("…")
        .text_size(px(14.0))
        .text_color(tokens::moss_600())
        .into_element()
}

fn logic_is_image(name: &str, mime: &str) -> bool {
    crate::features::chat::logic::is_image_candidate(name, Some(mime))
}
