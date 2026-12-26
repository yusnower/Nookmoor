//! Presentation helpers shared by the settings sub-pages. Everything here
//! reads theme tokens only; no raw colors.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::state::AppStore;
use crate::ui::controls::ButtonVariant;
use crate::ui::icons::{icon, IconName};
use crate::ui::inputs::defer_action;
use crate::ui::theme as tokens;

pub(super) fn tok(name: &'static str) -> impl Fn() -> AdaptiveColor {
    move || theme().color(name).unwrap_or(theme().foreground)
}

fn token(name: &'static str) -> impl Fn() -> AdaptiveColor {
    tok(name)
}

/// A named profile accent mapped onto theme token pairs `(background, text)`.
pub(super) const ACCENTS: [&str; 8] = [
    "lime", "sky", "teal", "coral", "violet", "amber", "rose", "ink",
];

pub(super) fn accent_pair(accent: &str) -> (&'static str, &'static str) {
    match accent {
        "lime" => ("accent-lime-bg", "accent-lime-fg"),
        "sky" => ("accent-sky-bg", "accent-sky-fg"),
        "teal" => ("accent-teal-bg", "accent-teal-fg"),
        "coral" => ("accent-coral-bg", "accent-coral-fg"),
        "violet" => ("accent-violet-bg", "accent-violet-fg"),
        "amber" => ("accent-amber-bg", "accent-amber-fg"),
        "rose" => ("accent-rose-bg", "accent-rose-fg"),
        _ => ("accent-ink-bg", "accent-ink-fg"),
    }
}

pub(super) fn mono_style() -> impl Fn() -> SharedString {
    move || {
        theme()
            .font("font-mono")
            .map(SharedString::from)
            .unwrap_or_else(|| SharedString::from("monospace"))
    }
}

/// Small rounded pill/label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PillTone {
    /// Brand lime chip (`pill-lime`).
    Lime,
    /// Dark ink chip (`pill-ink`), used for the default marker.
    Ink,
    /// Neutral paper chip.
    Default,
    /// Moss/green informational chip.
    Moss,
    /// Destructive/error chip.
    Danger,
}

fn pill_tone_tokens(tone: PillTone) -> (&'static str, &'static str) {
    match tone {
        PillTone::Lime => ("lime-400", "ink-950"),
        PillTone::Ink => ("ink-900", "sidebar-foreground"),
        PillTone::Default => ("paper-2", "text-muted"),
        PillTone::Moss => ("moss-100", "moss-700"),
        PillTone::Danger => ("danger-bg", "danger-strong"),
    }
}

pub(super) fn pill(label: impl IntoReactive<SharedString>, tone: PillTone) -> impl IntoElement {
    pill_sized(label, tone, 24.0, 9.0, 11.5)
}

/// Compact pill used in dense model-card titles and metadata rows.
pub(super) fn pill_compact(
    label: impl IntoReactive<SharedString>,
    tone: PillTone,
) -> impl IntoElement {
    pill_sized(label, tone, 22.0, 7.0, 10.5)
}

fn pill_sized(
    label: impl IntoReactive<SharedString>,
    tone: PillTone,
    height: f32,
    pad_x: f32,
    font: f32,
) -> impl IntoElement {
    let (bg, fg) = pill_tone_tokens(tone);
    view()
        .flex_shrink_0()
        .h(px(height))
        .px(px(pad_x))
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(token(bg))
        .child(
            text(label)
                .text_size(px(font))
                .line_height(px(font + 3.0))
                .font_weight(FontWeight(650))
                .text_color(token(fg)),
        )
}

/// Monospace code chip for commands, tool names and file paths.
pub(super) fn code_chip(label: impl IntoReactive<SharedString>) -> impl IntoElement {
    view()
        .flex_shrink_0()
        .items_center()
        .min_h(px(26.0))
        .px(px(8.0))
        .py(px(3.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(tokens::line_soft())
        .bg(tokens::surface_2())
        .font_family(mono_style())
        .child(
            nsh_core::prelude::text(label)
                .text_size(px(11.5))
                .line_height(px(17.0))
                .text_color(tokens::text_2()),
        )
}

/// Green-tinted tool-name chip used in the MCP tools table.
pub(super) fn tool_chip(label: impl IntoReactive<SharedString>) -> impl IntoElement {
    view()
        .flex_shrink_0()
        .items_center()
        .min_h(px(26.0))
        .px(px(8.0))
        .py(px(3.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(tokens::line_soft())
        .bg(tokens::surface_2())
        .font_family(mono_style())
        .child(
            nsh_core::prelude::text(label)
                .text_size(px(11.5))
                .line_height(px(17.0))
                .font_weight(FontWeight(600))
                .text_color(tokens::moss_700()),
        )
}

/// Command chip with the terminal glyph shown on model cards.
pub(super) fn command_chip(command: impl IntoReactive<SharedString>) -> impl IntoElement {
    view()
        .flex_shrink_1()
        .min_w(px(0.0))
        .max_w(px(380.0))
        .flex_row()
        .items_center()
        .overflow_hidden()
        .h(px(26.0))
        .px(px(8.0))
        .gap(px(5.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(tokens::line_soft())
        .bg(tokens::surface_2())
        .font_family(mono_style())
        .child(icon(IconName::Terminal, 13.0).text_color(tokens::text_faint()))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .max_w(px(346.0))
                .overflow_hidden()
                .child(
                    nsh_core::prelude::text(command)
                        .text_size(px(11.5))
                        .line_height(px(17.0))
                        .text_color(tokens::text_2())
                        .number_of_lines(1),
                ),
        )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NoteTone {
    Warning,
    #[allow(dead_code)]
    Neutral,
}

/// Empty-ish note block used for hints, warnings and inline notes.
pub(super) fn note_box(
    tone: NoteTone,
    message: impl IntoReactive<SharedString>,
) -> impl IntoElement {
    let (bg, fg, border) = match tone {
        NoteTone::Warning => ("warning-bg", "warning-strong", "warning-line"),
        NoteTone::Neutral => ("surface-2", "text-muted", "line-strong"),
    };
    view()
        .gap_1()
        .px(px(11.0))
        .py(px(9.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(token(border))
        .bg(token(bg))
        .child(
            text(message)
                .text_size(px(11.8))
                .line_height(px(18.5))
                .text_color(token(fg)),
        )
}

/// Label + description copy block for section headers.
pub(super) fn section_heading(
    title: impl IntoReactive<SharedString>,
    description: Option<impl IntoReactive<SharedString>>,
) -> impl IntoElement {
    let mut copy = view().gap(px(3.0)).min_w_0().child(
        text(title)
            .text_size(px(16.0))
            .line_height(px(22.0))
            .font_weight(FontWeight(750))
            .letter_spacing(px(-0.32))
            .text_color(tokens::heading()),
    );
    if let Some(description) = description {
        copy = copy.child(
            text(description)
                .text_size(px(12.5))
                .line_height(px(19.0))
                .text_color(tokens::text_muted()),
        );
    }
    copy
}

/// Header block of a settings card (`settings-card-head`).
pub(super) fn card_head(title: impl IntoReactive<SharedString>) -> impl IntoElement {
    view().px(px(20.0)).pt(px(18.0)).pb(px(12.0)).child(
        text(title)
            .text_size(px(15.5))
            .line_height(px(21.0))
            .font_weight(FontWeight(750))
            .letter_spacing(px(-0.28))
            .text_color(tokens::heading()),
    )
}

/// Header block of a settings card with a supporting description.
pub(super) fn card_head_desc(
    title: impl IntoReactive<SharedString>,
    description: impl IntoReactive<SharedString>,
) -> impl IntoElement {
    view()
        .px(px(20.0))
        .pt(px(18.0))
        .pb(px(12.0))
        .gap(px(3.0))
        .child(
            text(title)
                .text_size(px(15.5))
                .line_height(px(21.0))
                .font_weight(FontWeight(750))
                .letter_spacing(px(-0.28))
                .text_color(tokens::heading()),
        )
        .child(
            text(description)
                .text_size(px(12.5))
                .line_height(px(20.0))
                .text_color(tokens::text_muted()),
        )
}

/// A single `setting-row`: copy on the left, control on the right.
pub(super) fn setting_row(copy: impl IntoElement, control: impl IntoElement) -> impl IntoElement {
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(20.0))
        .px(px(20.0))
        .py(px(15.0))
        .border_t_1()
        .border_color(tokens::line_soft())
        .child(copy)
        .child(control)
}

/// Left copy column of a setting row with a bold title and optional hint.
pub(super) fn row_copy(
    title: impl IntoReactive<SharedString>,
    description: impl IntoReactive<SharedString>,
) -> impl IntoElement {
    view()
        .flex_1()
        .min_w(px(200.0))
        .gap(px(3.0))
        .child(
            text(title)
                .text_size(px(13.5))
                .line_height(px(19.0))
                .font_weight(FontWeight(650))
                .text_color(move || theme().foreground),
        )
        .child(
            text(description)
                .text_size(px(12.3))
                .line_height(px(19.7))
                .text_color(tokens::text_muted()),
        )
}

/// Left copy column with only a bold title (no supporting hint).
pub(super) fn row_copy_only(title: impl IntoReactive<SharedString>) -> impl IntoElement {
    view().flex_1().min_w(px(200.0)).child(
        text(title)
            .text_size(px(13.5))
            .line_height(px(19.0))
            .font_weight(FontWeight(650))
            .text_color(move || theme().foreground),
    )
}

/// The muted `.settings-tip` box used below sections.
pub(super) fn tip_box(
    icon_name: IconName,
    title: impl IntoReactive<SharedString>,
    message: impl IntoReactive<SharedString>,
) -> impl IntoElement {
    view()
        .flex_row()
        .items_start()
        .gap(px(10.0))
        .px(px(15.0))
        .py(px(13.0))
        .rounded(px(16.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .child(
            view()
                .flex_none()
                .pt(px(2.0))
                .text_color(tokens::moss_600())
                .child(icon(icon_name, 16.0)),
        )
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .gap(px(3.0))
                .child(
                    text(title)
                        .text_size(px(12.5))
                        .line_height(px(17.0))
                        .font_weight(FontWeight(700))
                        .text_color(tokens::text_2()),
                )
                .child(
                    text(message)
                        .text_size(px(12.3))
                        .line_height(px(20.7))
                        .text_color(tokens::text_muted()),
                ),
        )
}

/// A row inside a dropdown-style menu (edit / copy / delete).
pub(super) fn menu_row(
    icon_name: IconName,
    label: impl IntoReactive<SharedString>,
    danger: bool,
    disabled: impl Fn() -> bool + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let on_press = defer_action(on_press);
    nsh_base::button()
        .cursor_pointer()
        .disabled(disabled)
        .on_press(on_press)
        .w_full()
        .h(px(32.0))
        .px(px(10.0))
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .rounded(px(8.0))
        .justify_start()
        .hover(move |s| {
            if danger {
                s.bg(tokens::danger_bg())
            } else {
                s.bg(tokens::hover_bg())
            }
        })
        .disabled_style(|s| s.opacity(0.45))
        .child(icon(icon_name, 15.0).text_color(move || {
            if danger {
                tokens::danger_strong()()
            } else {
                tokens::text_muted()()
            }
        }))
        .child(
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

/// A themed on/off switch matching the legacy Mantine `sm` moss switch.
pub(super) fn switch(
    checked: impl Fn() -> bool + 'static,
    disabled: impl Fn() -> bool + 'static,
    accessibility_label: impl Fn() -> String + 'static,
    on_change: impl Fn(bool) + 'static,
) -> impl IntoElement {
    nsh_base::switch()
        .cursor_pointer()
        .checked(checked)
        .disabled(disabled)
        .accessibility_label(move || Some(SharedString::from(accessibility_label())))
        .flex_none()
        .track_style(|s| {
            s.w(px(36.0))
                .h(px(20.0))
                .p(px(2.0))
                .rounded_full()
                .bg(tokens::paper_3())
                .transition_colors()
                .checked(|s| s.bg(tokens::moss_600()))
        })
        .thumb_style(|s| {
            s.size(px(16.0))
                .rounded_full()
                .bg(tok("sidebar-foreground"))
                .shadow_sm()
                .transition_transform()
                .checked(|s| s.bg(move || theme().card).translate_x(px(16.0)))
        })
        .on_change(move |next: &bool| on_change(*next))
}

/// A checkbox styled as one of the two-column form toggle cards.
pub(super) fn checkbox_card(
    app: AppStore,
    label_key: &'static str,
    desc_key: &'static str,
    checked: Signal<bool>,
) -> impl IntoElement {
    let look = std::rc::Rc::new(checked);
    nsh_base::checkbox()
        .cursor_pointer()
        .checked({
            let look = look.clone();
            move || look.get()
        })
        .on_change(move |next: &bool| checked.set(*next))
        .flex_1()
        .min_w(px(0.0))
        .flex_row()
        .items_start()
        .gap(px(9.0))
        .px(px(12.0))
        .py(px(10.0))
        .rounded(px(13.0))
        .border_1()
        .border_color(tokens::line_soft())
        .bg(tokens::surface_2())
        .indicator_style(|s| {
            s.size(px(16.0))
                .rounded(px(5.0))
                .border_1()
                .border_color(move || theme().border)
                .bg(move || theme().card)
                .items_center()
                .justify_center()
                .checked(|s| s.bg(tokens::lime_400()).border_color(tokens::lime_400()))
        })
        .indicator(
            text("✓")
                .text_size(px(11.0))
                .font_weight(FontWeight(800))
                .text_color(move || theme().primary_foreground)
                .style_when(move || !look.get(), |s| s.opacity(0.0)),
        )
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .gap(px(2.0))
                .child(
                    text(move || app.t(label_key))
                        .text_size(px(12.5))
                        .line_height(px(17.0))
                        .font_weight(FontWeight(650))
                        .text_color(move || theme().foreground),
                )
                .child(
                    text(move || app.t(desc_key))
                        .text_size(px(11.0))
                        .line_height(px(16.0))
                        .text_color(tokens::text_muted()),
                ),
        )
}

/// Full styled button with a leading icon, matching `controls::button` /
/// `controls::button_small` sizing and variant colors.
pub(super) fn action_icon_button(
    icon_element: impl IntoElement + 'static,
    label: impl IntoReactive<SharedString>,
    variant: ButtonVariant,
    small: bool,
    disabled: impl Fn() -> bool + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let on_press = defer_action(on_press);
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
    let fg = move || match variant {
        ButtonVariant::Primary => tokens::button_ink_fg()(),
        ButtonVariant::Lime => tokens::button_lime_fg()(),
        ButtonVariant::Danger => tokens::button_danger_fg()(),
        ButtonVariant::QuietDanger => tokens::danger()(),
        ButtonVariant::Ghost => tokens::text_muted()(),
        ButtonVariant::Secondary | ButtonVariant::Outline => theme().foreground,
    };
    let (height, pad_x, rounded, gap, font, line) = if small {
        (32.0, 11.0, 10.0, 6.0, 12.5, 17.0)
    } else {
        (36.0, 14.0, 12.0, 7.0, 13.0, 18.0)
    };
    nsh_base::button()
        .cursor_pointer()
        .disabled(disabled)
        .on_press(on_press)
        .flex_shrink_0()
        .h(px(height))
        .px(px(pad_x))
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(gap))
        .rounded(px(rounded))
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
            view()
                .flex_none()
                .items_center()
                .justify_center()
                .text_color(fg)
                .child(icon_element),
        )
        .child(
            text(label)
                .text_size(px(font))
                .line_height(px(line))
                .font_weight(FontWeight(650))
                .text_color(fg),
        )
}

/// Soft card button with icon, sharing `controls::button_small` look.
pub(super) fn soft_icon_button(
    icon_element: impl IntoElement + 'static,
    label: impl IntoReactive<SharedString>,
    disabled: impl Fn() -> bool + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    action_icon_button(
        icon_element,
        label,
        ButtonVariant::Secondary,
        true,
        disabled,
        on_press,
    )
}
