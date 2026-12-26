//! The virtualized message thread: history plus the live streaming draft,
//! with at-bottom tracking and a jump-to-bottom button.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::features::chat::logic::{self, ThreadRowKey};
use crate::features::chat::message::{self, AssistantContent};
use crate::features::chat::state::ChatController;
use crate::features::chat::ui::{self, ChatIcon};
use crate::state::AppStore;
use crate::ui::theme as tokens;

/// The scrolling thread. `empty` fills the viewport when there is nothing
/// to show (per-mode landing content lives in the caller).
pub(crate) fn thread_list(
    app: AppStore,
    controller: ChatController,
    empty: impl IntoElement,
) -> AnyElement {
    let mode = controller.mode();
    let target_id = controller.target().id;
    let pending_target_id = target_id.clone();
    let pending_messages = computed(move || {
        if mode != crate::features::chat::ChatMode::BotChat {
            return Vec::new();
        }
        app.with_data(|data| {
            data.bot_chats
                .get(&pending_target_id)
                .map(|thread| logic::pending_bot_messages(&thread.messages))
                .unwrap_or_default()
        })
    });
    let rows_target_id = target_id.clone();
    // History keys only depend on the persisted snapshot, never on streaming
    // deltas. Draft presence is its own boolean memo so text deltas do not
    // re-hash every message id in a long thread.
    let message_ids = computed(move || {
        app.with_data(|data| match mode {
            crate::features::chat::ChatMode::Conversation => data
                .conversations
                .iter()
                .find(|conversation| conversation.id == rows_target_id)
                .map(|conversation| {
                    conversation
                        .messages
                        .iter()
                        .map(|message| message.id.clone())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default(),
            crate::features::chat::ChatMode::BotChat => data
                .bot_chats
                .get(&rows_target_id)
                .map(|thread| {
                    thread
                        .messages
                        .iter()
                        .map(|message| message.id.clone())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default(),
            crate::features::chat::ChatMode::Task => data
                .tasks
                .iter()
                .find(|task| task.id == rows_target_id)
                .map(|task| {
                    task.messages
                        .iter()
                        .map(|message| message.id.clone())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default(),
        })
    });
    let draft_present = computed(move || {
        controller.has_draft()
            || (mode == crate::features::chat::ChatMode::BotChat
                && !pending_messages.get().is_empty())
    });
    let rows = computed(move || logic::thread_row_keys(&message_ids.get(), draft_present.get()));

    let (pad_x, pad_y, list_top, list_bottom) = match mode {
        crate::features::chat::ChatMode::Conversation => (30.0, 13.0, 5.0, 15.0),
        crate::features::chat::ChatMode::BotChat => (30.0, 13.0, 15.0, 5.0),
        crate::features::chat::ChatMode::Task => (24.0, 13.0, 11.0, 11.0),
    };

    let base_path = controller.base_path();
    let list = list(
        move || rows.get().len(),
        move |at| {
            let row_key = move || rows.get().get(at.index()).cloned();
            let base = base_path.clone();
            let row_target_id = target_id.clone();
            let row = dynamic(move || match row_key() {
                Some(ThreadRowKey::Message(id)) => {
                    let base = base.clone();
                    let message_target_id = row_target_id.clone();
                    let message = move || {
                        app.with_data(|data| match mode {
                            crate::features::chat::ChatMode::Conversation => data
                                .conversations
                                .iter()
                                .find(|conversation| conversation.id == message_target_id)
                                .and_then(|conversation| {
                                    conversation
                                        .messages
                                        .iter()
                                        .find(|message| message.id == id)
                                        .cloned()
                                }),
                            crate::features::chat::ChatMode::BotChat => {
                                data.bot_chats.get(&message_target_id).and_then(|thread| {
                                    thread
                                        .messages
                                        .iter()
                                        .find(|message| message.id == id)
                                        .cloned()
                                })
                            }
                            crate::features::chat::ChatMode::Task => data
                                .tasks
                                .iter()
                                .find(|task| task.id == message_target_id)
                                .and_then(|task| {
                                    task.messages
                                        .iter()
                                        .find(|message| message.id == id)
                                        .cloned()
                                }),
                        })
                    };
                    dynamic(move || match message() {
                        Some(message) if message.role == "user" => {
                            let pending = mode == crate::features::chat::ChatMode::BotChat
                                && pending_messages
                                    .get()
                                    .iter()
                                    .any(|item| item.id == message.id);
                            message::user_message_row(app, controller, message, pending)
                                .into_element()
                        }
                        Some(message) => {
                            let key = format!("msg:{}", message.id);
                            message::assistant_row(
                                app,
                                controller,
                                key,
                                AssistantContent::from_message(message),
                                base.clone(),
                            )
                            .into_element()
                        }
                        None => view().into_element(),
                    })
                    .into_element()
                }
                Some(ThreadRowKey::Draft) => {
                    let base = base.clone();
                    if mode == crate::features::chat::ChatMode::BotChat {
                        dynamic(move || {
                            let pending = pending_messages.get();
                            let has_draft = controller.has_draft();
                            let permission = controller.draft_permission();
                            if pending.is_empty() && !has_draft && permission.is_none() {
                                return view().into_element();
                            }
                            message::bot_pending_row(app, controller, pending, permission)
                                .into_element()
                        })
                        .into_element()
                    } else {
                        let target = controller.target();
                        dynamic(move || {
                            let content = controller
                                .app
                                .with_draft(&target, AssistantContent::from_draft);
                            match content {
                                Some(content) => message::assistant_row(
                                    app,
                                    controller,
                                    "draft".to_string(),
                                    content,
                                    base.clone(),
                                )
                                .into_element(),
                                None => view().into_element(),
                            }
                        })
                        .into_element()
                    }
                }
                None => view().into_element(),
            });
            view()
                .w_full()
                .px(px(pad_x))
                .py(px(pad_y))
                .child(view().w_full().max_w(px(820.0)).self_center().child(row))
        },
    )
    .keys(move || rows.get())
    .estimated_item_size(px(140.0))
    .initial_scroll_at_end()
    // Keep the newest row anchored while content grows or the viewport
    // shrinks (composer auto-height), without an effect scrolling on every
    // streamed chunk or key press.
    .follow_end(Some(px(96.0)))
    .pt(px(list_top))
    .pb(px(list_bottom))
    .wheel_line_height(px(38.0))
    .empty(empty)
    .element_ref(&controller.list_ref)
    .on_scroll(move |event: &ScrollEvent| {
        controller.on_thread_scroll(
            event.offset.y.0,
            event.content_size.height.0,
            event.size.height.0,
        );
    })
    .flex_1()
    .min_h(px(0.0));

    let show_jump = move || !controller.at_bottom.get() && !rows.get().is_empty();
    view()
        .relative()
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .child(list)
        .child(dynamic(move || {
            message::mention_info_overlay(app, controller)
        }))
        .child(when(show_jump, move || {
            view()
                .absolute()
                .bottom(px(14.0))
                .left_0()
                .right_0()
                .items_center()
                .justify_center()
                .child(
                    nsh_base::button()
                        .cursor_pointer()
                        .test_id("chat-jump-bottom")
                        .items_center()
                        .justify_center()
                        .size(px(34.0))
                        .rounded_full()
                        .bg(move || theme().card)
                        .border_1()
                        .border_color(move || theme().border)
                        .text_color(tokens::text_2())
                        .shadow_sm()
                        .accessibility_label(move || {
                            Some(SharedString::from(app.t("chat.toBottom")))
                        })
                        .hover(|s| {
                            s.border_color(tokens::line())
                                .text_color(move || theme().foreground)
                        })
                        .on_press(move || controller.scroll_to_bottom())
                        .child(ui::icon(ChatIcon::ArrowDown, 16.0)),
                )
                .into_element()
        }))
        .into_element()
}
