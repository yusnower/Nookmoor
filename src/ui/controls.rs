use nsh_base::theme;
use nsh_core::prelude::*;

use crate::ui::inputs::{defer_action, TextInputExt};
use crate::ui::theme as tokens;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonVariant {
    /// The legacy dark ink action (`btn-ink`): dark on light, lime on dark.
    Primary,
    /// Brand lime action (`btn-lime`).
    Lime,
    /// White card button with a hairline border (`btn-soft`).
    Secondary,
    /// Same surface as Secondary, kept for existing call sites.
    Outline,
    /// Transparent quiet action (`btn-ghost`).
    Ghost,
    /// Filled destructive action (`btn-danger`).
    Danger,
    /// Transparent destructive action (`btn-quiet-danger`).
    QuietDanger,
}

pub fn button(
    label: impl IntoReactive<SharedString>,
    variant: ButtonVariant,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button_disabled(label, variant, || false, on_press)
}

pub fn button_disabled(
    label: impl IntoReactive<SharedString>,
    variant: ButtonVariant,
    disabled: impl Fn() -> bool + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let on_press = defer_action(on_press);
    let fg = move || match variant {
        ButtonVariant::Primary => tokens::button_ink_fg()(),
        ButtonVariant::Lime => tokens::button_lime_fg()(),
        ButtonVariant::Danger => tokens::button_danger_fg()(),
        ButtonVariant::QuietDanger => tokens::danger()(),
        ButtonVariant::Ghost => tokens::text_muted()(),
        ButtonVariant::Secondary | ButtonVariant::Outline => theme().foreground,
    };
    let bg = move || match variant {
        ButtonVariant::Primary => tokens::button_ink_bg()(),
        ButtonVariant::Lime => tokens::button_lime_bg()(),
        ButtonVariant::Secondary | ButtonVariant::Outline => theme().card,
        ButtonVariant::Ghost | ButtonVariant::QuietDanger => AdaptiveColor::TRANSPARENT,
        ButtonVariant::Danger => tokens::danger()(),
    };
    let border = move || match variant {
        ButtonVariant::Primary => tokens::button_ink_bg()(),
        ButtonVariant::Lime => tokens::button_lime_bg()(),
        ButtonVariant::Secondary | ButtonVariant::Outline => theme().border,
        ButtonVariant::Ghost | ButtonVariant::Danger | ButtonVariant::QuietDanger => {
            AdaptiveColor::TRANSPARENT
        }
    };
    let hover = move |s: nsh_core::element::StyleRefinement| -> nsh_core::element::StyleRefinement {
        match variant {
            ButtonVariant::Primary => s.bg(tokens::button_ink_hover()),
            ButtonVariant::Lime => s.bg(tokens::button_lime_hover()),
            ButtonVariant::Secondary | ButtonVariant::Outline => s
                .bg(tokens::panel_hover())
                .border_color(tokens::line_strong()),
            ButtonVariant::Ghost => s
                .bg(tokens::hover_bg())
                .text_color(move || theme().foreground),
            ButtonVariant::Danger => s.bg(tokens::danger_strong()),
            ButtonVariant::QuietDanger => s.bg(tokens::danger_bg()),
        }
    };
    nsh_base::button()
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
        .border_color(border)
        .bg(bg)
        .hover(hover)
        .active(|s| s.opacity(0.82))
        .focus_visible(|s| {
            s.outline(px(2.0))
                .outline_offset(px(2.0))
                .outline_color(move || theme().ring)
        })
        .disabled_style(|s| s.opacity(0.5))
        .child(
            text(label)
                .text_size(px(13.0))
                .line_height(px(18.0))
                .font_weight(FontWeight(650))
                .text_color(fg),
        )
}

/// A 32pt compact button matching the legacy `btn btn-sm` sizing.
pub fn button_small(
    label: impl IntoReactive<SharedString>,
    variant: ButtonVariant,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let on_press = defer_action(on_press);
    nsh_base::button()
        .cursor_pointer()
        .on_press(on_press)
        .h(px(32.0))
        .px(px(11.0))
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(move || match variant {
            ButtonVariant::Primary => tokens::button_ink_bg()(),
            ButtonVariant::Lime => tokens::button_lime_bg()(),
            ButtonVariant::Secondary | ButtonVariant::Outline => theme().border,
            ButtonVariant::Ghost | ButtonVariant::Danger | ButtonVariant::QuietDanger => {
                AdaptiveColor::TRANSPARENT
            }
        })
        .bg(move || match variant {
            ButtonVariant::Primary => tokens::button_ink_bg()(),
            ButtonVariant::Lime => tokens::button_lime_bg()(),
            ButtonVariant::Secondary | ButtonVariant::Outline => theme().card,
            ButtonVariant::Ghost | ButtonVariant::QuietDanger => AdaptiveColor::TRANSPARENT,
            ButtonVariant::Danger => tokens::danger()(),
        })
        .hover(|s| match variant {
            ButtonVariant::Primary => s.bg(tokens::button_ink_hover()),
            ButtonVariant::Lime => s.bg(tokens::button_lime_hover()),
            ButtonVariant::Secondary | ButtonVariant::Outline => s
                .bg(tokens::panel_hover())
                .border_color(tokens::line_strong()),
            ButtonVariant::Ghost => s
                .bg(tokens::hover_bg())
                .text_color(move || theme().foreground),
            ButtonVariant::Danger => s.bg(tokens::danger_strong()),
            ButtonVariant::QuietDanger => s.bg(tokens::danger_bg()),
        })
        .active(|s| s.opacity(0.82))
        .focus_visible(|s| {
            s.outline(px(2.0))
                .outline_offset(px(2.0))
                .outline_color(move || theme().ring)
        })
        .child(
            text(label)
                .text_size(px(12.5))
                .line_height(px(17.0))
                .font_weight(FontWeight(650))
                .text_color(move || match variant {
                    ButtonVariant::Primary => tokens::button_ink_fg()(),
                    ButtonVariant::Lime => tokens::button_lime_fg()(),
                    ButtonVariant::Danger => tokens::button_danger_fg()(),
                    ButtonVariant::QuietDanger => tokens::danger()(),
                    ButtonVariant::Ghost => tokens::text_muted()(),
                    ButtonVariant::Secondary | ButtonVariant::Outline => theme().foreground,
                }),
        )
}

pub fn icon_button(
    icon: impl IntoElement,
    label: &'static str,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    icon_button_label(icon, move || label.to_string(), on_press)
}

/// Icon-only button with a reactive accessible label.
pub fn icon_button_label(
    icon: impl IntoElement,
    label: impl Fn() -> String + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let on_press = defer_action(on_press);
    nsh_base::button()
        .cursor_pointer()
        .accessibility_label(move || Some(SharedString::from(label())))
        .on_press(on_press)
        .size(px(32.0))
        .items_center()
        .justify_center()
        .rounded(px(10.0))
        .text_color(tokens::text_muted())
        .hover(|s| {
            s.bg(tokens::hover_bg())
                .text_color(move || theme().foreground)
        })
        .active(|s| s.bg(tokens::active_bg()))
        .focus_visible(|s| {
            s.outline(px(2.0))
                .outline_offset(px(2.0))
                .outline_color(move || theme().ring)
        })
        .disabled_style(|s| s.opacity(0.4))
        .child(icon)
}

/// A circular/rounded emoji avatar tile, matching the legacy `BotAvatar`.
pub fn avatar_tile(avatar: &str, accent: &str, size: f32, radius: f32) -> impl IntoElement {
    let accent = crate::ui::theme::normalize_accent(accent);
    let symbol = if avatar.trim().is_empty() {
        "🤖".to_string()
    } else {
        avatar.to_string()
    };
    view()
        .flex_none()
        .size(px(size))
        .items_center()
        .justify_center()
        .rounded(px(radius))
        .bg(tokens::accent_bg(accent))
        .child(
            text(symbol)
                .text_size(px(size * 0.5))
                .line_height(px(size * 0.62))
                .text_color(tokens::accent_fg(accent)),
        )
}

/// A soft rounded icon tile (sparkles, letter tiles, section marks).
pub fn icon_tile(icon: impl IntoElement, accent: &str, size: f32, radius: f32) -> impl IntoElement {
    let accent = crate::ui::theme::normalize_accent(accent);
    view()
        .flex_none()
        .size(px(size))
        .items_center()
        .justify_center()
        .rounded(px(radius))
        .bg(tokens::accent_bg(accent))
        .text_color(tokens::accent_fg(accent))
        .child(icon)
}

pub fn card(child: impl IntoElement) -> impl IntoElement {
    view()
        .rounded(px(20.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .shadow_sm()
        .child(child)
}

pub fn panel(child: impl IntoElement) -> impl IntoElement {
    view()
        .rounded(tokens::radius_panel())
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .shadow_sm()
        .child(child)
}

pub fn section_title(label: impl IntoReactive<SharedString>) -> impl IntoElement {
    text(label)
        .text_size(px(20.0))
        .line_height(px(26.0))
        .font_weight(FontWeight(750))
        .letter_spacing(px(-0.4))
        .text_color(tokens::heading())
}

pub fn field(
    label: impl IntoReactive<SharedString>,
    placeholder: impl IntoReactive<String>,
    value: Signal<String>,
) -> impl IntoElement {
    view()
        .gap_2()
        .child(
            text(label)
                .text_size(px(12.5))
                .font_weight(FontWeight(650))
                .text_color(tokens::text_2()),
        )
        .child(
            nsh_base::input()
                .bind_text(
                    move || value.get(),
                    move |text: &str| value.set(text.to_owned()),
                )
                .placeholder(placeholder)
                .placeholder_color(move || color(tokens::text_faint()()))
                .caret_color(move || color(tokens::moss_500()()))
                .h(px(40.0))
                .px(px(12.0))
                .text_size(px(13.5))
                .text_color(move || theme().foreground)
                .rounded(px(12.0))
                .border_1()
                .border_color(move || theme().border)
                .bg(move || theme().card)
                .hover(|s| s.border_color(tokens::line_strong()))
                .focus(|s| s.border_color(tokens::moss_500())),
        )
}

pub fn textarea(placeholder: impl IntoReactive<String>, value: Signal<String>) -> impl IntoElement {
    nsh_base::input()
        .multiline(true)
        .bind_text(
            move || value.get(),
            move |text: &str| value.set(text.to_owned()),
        )
        .placeholder(placeholder)
        .placeholder_color(move || color(tokens::text_faint()()))
        .caret_color(move || color(tokens::moss_500()()))
        .min_h(px(112.0))
        .p_3()
        .text_size(px(13.0))
        .line_height(px(22.0))
        .text_color(move || theme().foreground)
        .rounded(px(12.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .focus(|s| s.border_color(tokens::moss_500()))
}

pub fn chip(label: impl IntoReactive<SharedString>) -> impl IntoElement {
    view()
        .h(px(24.0))
        .px(px(9.0))
        .flex_row()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_1()
        .border_color(tokens::lime_line())
        .bg(tokens::lime_100())
        .child(
            text(label)
                .text_size(px(11.5))
                .font_weight(FontWeight(600))
                .text_color(tokens::lime_text()),
        )
}

pub fn divider() -> impl IntoElement {
    view().h(px(1.0)).bg(move || theme().border)
}

pub fn empty_state(
    title: impl IntoReactive<SharedString>,
    body: impl IntoReactive<SharedString>,
) -> impl IntoElement {
    view()
        .flex_1()
        .items_center()
        .justify_center()
        .gap_2()
        .p_8()
        .child(
            text(title)
                .text_size(px(18.0))
                .font_weight(FontWeight(750))
                .text_color(move || theme().foreground),
        )
        .child(
            text(body)
                .text_size(px(13.5))
                .text_center()
                .text_color(tokens::text_muted()),
        )
}

pub fn loading_state(label: impl IntoReactive<SharedString>) -> impl IntoElement {
    view().flex_1().items_center().justify_center().p_8().child(
        text(label)
            .text_size(px(13.0))
            .text_color(tokens::text_muted()),
    )
}

/// A subtle fade-and-rise entrance for route and modal content. Respects
/// the system reduced-motion setting through NSH's `Motion`.
pub fn enter_motion(duration_ms: f32, offset_y: f32) -> Motion {
    use nsh_core::animation::{Easing, KeyframeTiming, MotionChannel, MotionSpec};
    let timing = KeyframeTiming::new(duration_ms).easing(Easing::EaseOut);
    motion().entering(
        MotionSpec::new(timing)
            .values(MotionChannel::Opacity, [0.0, 1.0])
            .values(MotionChannel::TranslateY, [offset_y, 0.0]),
    )
}

/// A styled in-app dropdown surface shared by task and bot action menus.
pub fn dropdown_panel() -> nsh_core::element::View {
    let motion = enter_motion(140.0, 4.0);
    view()
        .p(px(5.0))
        .flex_col()
        .gap(px(2.0))
        .rounded(px(14.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().popover)
        .shadow_lg()
        .bind_motion(&motion)
}

pub fn dropdown_separator() -> impl IntoElement {
    view()
        .my(px(4.0))
        .mx(px(4.0))
        .h(px(1.0))
        .bg(tokens::line_soft())
}

pub fn dropdown_item(
    label: impl IntoReactive<SharedString>,
    danger: bool,
    disabled: impl Fn() -> bool + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    dropdown_item_with_icon(None, label, danger, disabled, on_press)
}

pub fn dropdown_item_with_icon(
    leading: Option<AnyElement>,
    label: impl IntoReactive<SharedString>,
    danger: bool,
    disabled: impl Fn() -> bool + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let on_press = defer_action(on_press);
    let mut item = nsh_base::button()
        .cursor_pointer()
        .disabled(disabled)
        .on_press(on_press)
        .w_full()
        .h(px(36.0))
        .px(px(10.0))
        .flex_row()
        .items_center()
        .justify_start()
        .gap(px(9.0))
        .rounded(px(10.0))
        .bg(AdaptiveColor::TRANSPARENT)
        .focus_visible(|s| {
            s.outline(px(2.0))
                .outline_offset(px(-2.0))
                .outline_color(move || theme().ring)
        })
        .disabled_style(|s| s.opacity(0.42));
    if danger {
        item = item
            .text_color(tokens::danger_strong())
            .hover(|s| s.bg(tokens::danger_bg()));
    } else {
        item = item
            .text_color(move || theme().foreground)
            .hover(|s| s.bg(tokens::hover_bg()));
    }
    if let Some(leading) = leading {
        item = item.child(leading);
    }
    item.child(
        text(label)
            .text_size(px(13.0))
            .line_height(px(18.0))
            .font_weight(FontWeight(550))
            .text_color(move || {
                if danger {
                    tokens::danger_strong()()
                } else {
                    theme().foreground
                }
            }),
    )
}

/// Plays an inverse of the entrance motion and calls `on_done` once the
/// exit has run, so dialogs do not vanish abruptly.
pub fn play_exit(
    motion: &Motion,
    duration_ms: f32,
    offset_y: f32,
    on_done: impl FnOnce() + 'static,
) {
    use nsh_core::animation::{Easing, KeyframeTiming, MotionChannel, MotionSpec};
    if nsh_core::element::reduce_motion() {
        on_done();
        return;
    }
    let timing = KeyframeTiming::new(duration_ms).easing(Easing::EaseIn);
    motion.play(
        MotionSpec::new(timing)
            .values(MotionChannel::Opacity, [1.0, 0.0])
            .values(MotionChannel::TranslateY, [0.0, offset_y]),
    );
    set_timeout(
        std::time::Duration::from_millis((duration_ms * 0.9) as u64),
        on_done,
    );
}

/// An in-app select built on `Popover` + `dropdown_panel`, matching the
/// action menus instead of the platform popup menu.
pub fn select_menu(
    items: Vec<(String, String)>,
    selected: impl Fn() -> Option<String> + 'static,
    on_change: impl Fn(String) + 'static,
    trigger: impl IntoElement + 'static,
    width: f32,
) -> impl IntoElement {
    use std::rc::Rc;
    let open = signal(false);
    let selected = Rc::new(selected);
    let on_change = Rc::new(on_change);
    let mut panel = dropdown_panel().test_id("select-menu").w(px(width));
    for (value, label) in items {
        let selected_bg = selected.clone();
        let value_bg = value.clone();
        let selected_hover = selected.clone();
        let value_hover = value.clone();
        let selected_check = selected.clone();
        let value_check = value.clone();
        let value_for_press = value.clone();
        let on_change_for_press = on_change.clone();
        let label_for_press = label.clone();
        panel = panel.child(
            nsh_base::button()
                .cursor_pointer()
                .test_id("select-option")
                .accessibility_label(label.clone())
                .on_press(move || {
                    open.set(false);
                    (on_change_for_press)(value_for_press.clone());
                })
                .w_full()
                .h(px(36.0))
                .px(px(10.0))
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .rounded(px(10.0))
                .text_color(move || theme().foreground)
                .bg(move || {
                    if selected_bg().as_deref() == Some(value_bg.as_str()) {
                        tokens::lime_soft()()
                    } else {
                        AdaptiveColor::TRANSPARENT
                    }
                })
                .hover(move |s| {
                    if selected_hover().as_deref() == Some(value_hover.as_str()) {
                        s.bg(tokens::lime_hover())
                    } else {
                        s.bg(tokens::hover_bg())
                    }
                })
                .focus_visible(|s| {
                    s.outline(px(2.0))
                        .outline_offset(px(-2.0))
                        .outline_color(move || theme().ring)
                })
                .child(
                    text(label_for_press)
                        .text_size(px(13.0))
                        .line_height(px(18.0))
                        .font_weight(FontWeight(550))
                        .text_color(move || theme().foreground),
                )
                .child(dynamic(move || {
                    if selected_check().as_deref() == Some(value_check.as_str()) {
                        text("✓")
                            .text_size(px(12.5))
                            .line_height(px(16.0))
                            .font_weight(FontWeight(700))
                            .text_color(tokens::lime_text())
                            .into_element()
                    } else {
                        view().into_element()
                    }
                })),
        );
    }
    nsh_base::popover()
        .open(move || open.get())
        .on_open_change(move |event: &nsh_base::PopoverEvent| {
            if let nsh_base::PopoverEvent::OpenChange(next, _) = event {
                open.set(*next);
            }
        })
        .placement(Placement::Bottom)
        .align(Align::Start)
        .offset(px(6.0))
        .margin(px(12.0))
        .trigger(trigger)
        .child(panel)
        .into_element()
}
