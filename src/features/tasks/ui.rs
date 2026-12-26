//! Task-feature-private presentation helpers, icons, status tones and shared
//! modal pieces. Everything is built from theme tokens and the shared
//! `src/ui` primitives; no raw colors live here.

use nsh_base::theme;
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

use crate::state::AppStore;
use crate::ui::inputs::defer_action;
use crate::ui::theme as tokens;

/// Type erasure for places a match arm or struct field must hold one of the
/// opaque `impl Fn() -> AdaptiveColor` token closures.
pub(crate) type ColorFn = Box<dyn Fn() -> AdaptiveColor>;

pub(crate) fn boxed(f: impl Fn() -> AdaptiveColor + 'static) -> ColorFn {
    Box::new(f)
}

/// Takes the light color from `light` and the dark color from `dark`, for
/// the few legacy rules whose dark-theme override uses a different token.
pub(crate) fn merge(light: AdaptiveColor, dark: AdaptiveColor) -> AdaptiveColor {
    AdaptiveColor {
        light: light.light,
        dark: dark.dark,
    }
}

/// A translucent token, with separate alpha for light and dark appearance.
pub(crate) fn tinted(color: AdaptiveColor, light_alpha: f32, dark_alpha: f32) -> AdaptiveColor {
    AdaptiveColor {
        light: color.light.opacity(light_alpha),
        dark: color.dark.opacity(dark_alpha),
    }
}

/// Uses `light_color` at `light_alpha` in light appearance and
/// `dark_color` at `dark_alpha` in dark appearance.
pub(crate) fn mode_tinted(
    light_color: AdaptiveColor,
    light_alpha: f32,
    dark_color: AdaptiveColor,
    dark_alpha: f32,
) -> AdaptiveColor {
    AdaptiveColor {
        light: light_color.light.opacity(light_alpha),
        dark: dark_color.dark.opacity(dark_alpha),
    }
}

pub(crate) fn success_strong() -> impl Fn() -> AdaptiveColor {
    tokens::success_strong()
}

pub(crate) fn warning_strong() -> impl Fn() -> AdaptiveColor {
    tokens::warning_strong()
}

pub(crate) fn danger_strong() -> impl Fn() -> AdaptiveColor {
    tokens::danger_strong()
}

/* ---------------------------------- icons --------------------------------- */

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TaskIcon {
    Alert,
    ArrowLeft,
    ArrowUp,
    AtSign,
    Check,
    ChevronDown,
    ChevronRight,
    CircleStop,
    Clock,
    Ellipsis,
    Filter,
    Flag,
    Paperclip,
    Plus,
    Refresh,
    ShieldCheck,
    Sparkle,
    Spinner,
    SquareCheck,
    Star,
    StarFill,
    StopFilled,
    Tag,
    Terminal,
    Trash,
    X,
}

const STROKE: &str = "fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"";

fn stroked(body: &str) -> String {
    format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" {STROKE}>{body}</svg>")
}

fn filled(body: &str) -> String {
    format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" fill=\"currentColor\">{body}</svg>")
}

fn icon_markup(name: TaskIcon) -> String {
    match name {
        TaskIcon::Alert => stroked("<path d=\"M10.3 3.9 1.8 18a2 2 0 0 0 1.7 3h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0Z\"/><path d=\"M12 9v4\"/><path d=\"M12 17h.01\"/>"),
        TaskIcon::ArrowLeft => stroked("<path d=\"M19 12H5\"/><path d=\"m12 19-7-7 7-7\"/>"),
        TaskIcon::ArrowUp => stroked("<path d=\"m5 12 7-7 7 7\"/><path d=\"M12 19V5\"/>"),
        TaskIcon::AtSign => stroked("<circle cx=\"12\" cy=\"12\" r=\"4\"/><path d=\"M16 8v5a3 3 0 0 0 6 0v-1a10 10 0 1 0-4 8\"/>"),
        TaskIcon::Check => stroked("<path d=\"M20 6 9 17l-5-5\"/>"),
        TaskIcon::ChevronDown => stroked("<path d=\"m6 9 6 6 6-6\"/>"),
        TaskIcon::ChevronRight => stroked("<path d=\"m9 18 6-6-6-6\"/>"),
        TaskIcon::CircleStop => stroked("<circle cx=\"12\" cy=\"12\" r=\"9\"/><rect x=\"9\" y=\"9\" width=\"6\" height=\"6\" rx=\"1\"/>"),
        TaskIcon::Clock => stroked("<circle cx=\"12\" cy=\"12\" r=\"9\"/><path d=\"M12 7v5l3 2\"/>"),
        TaskIcon::Ellipsis => filled("<circle cx=\"5\" cy=\"12\" r=\"1.7\"/><circle cx=\"12\" cy=\"12\" r=\"1.7\"/><circle cx=\"19\" cy=\"12\" r=\"1.7\"/>"),
        TaskIcon::Filter => stroked("<path d=\"M4 4h16v2.2a2 2 0 0 1-.6 1.4l-4.8 4.8a2 2 0 0 0-.6 1.4V19l-4 2v-7.2a2 2 0 0 0-.6-1.4L4.6 7.6A2 2 0 0 1 4 6.2Z\"/>"),
        TaskIcon::Flag => stroked("<path d=\"M4 22V4c4-2.2 8 2.2 12 0v10c-4 2.2-8-2.2-12 0\"/>"),
        TaskIcon::Paperclip => stroked("<path d=\"m21.4 11-9.2 9.2a6 6 0 0 1-8.5-8.5l8.6-8.6A4 4 0 1 1 18 8.8l-8.6 8.6a2 2 0 0 1-2.8-2.8l8.5-8.5\"/>"),
        TaskIcon::Plus => stroked("<path d=\"M12 5v14\"/><path d=\"M5 12h14\"/>"),
        TaskIcon::Refresh => stroked("<path d=\"M21 12a9 9 0 1 1-2.6-6.4\"/><path d=\"M21 3v6h-6\"/>"),
        TaskIcon::ShieldCheck => stroked("<path d=\"M20 13c0 5-3.5 7.5-8 9-4.5-1.5-8-4-8-9V6l8-3 8 3Z\"/><path d=\"m9 12 2 2 4-4\"/>"),
        TaskIcon::Sparkle => filled("<path d=\"M12 3l1.9 5.1L19 10l-5.1 1.9L12 17l-1.9-5.1L5 10l5.1-1.9Z\"/><path d=\"M18.5 15.5l.8 2.2 2.2.8-2.2.8-.8 2.2-.8-2.2-2.2-.8 2.2-.8Z\"/>"),
        TaskIcon::Spinner => stroked("<path d=\"M21 12a9 9 0 1 1-6.2-8.6\"/>"),
        TaskIcon::SquareCheck => stroked("<rect x=\"3\" y=\"3\" width=\"18\" height=\"18\" rx=\"3\"/><path d=\"m9 12 2 2 4-4\"/>"),
        TaskIcon::Star => stroked("<path d=\"m12 3 2.7 5.6 6.1.8-4.5 4.2 1.1 6-5.4-3-5.4 3 1.1-6L3.2 9.4l6.1-.8Z\"/>"),
        TaskIcon::StarFill => filled("<path d=\"m12 3 2.7 5.6 6.1.8-4.5 4.2 1.1 6-5.4-3-5.4 3 1.1-6L3.2 9.4l6.1-.8Z\"/>"),
        TaskIcon::StopFilled => filled("<rect x=\"5\" y=\"5\" width=\"14\" height=\"14\" rx=\"3\"/>"),
        TaskIcon::Tag => stroked("<path d=\"M12 2H3v9l9.3 9.3a2 2 0 0 0 2.8 0l6.2-6.2a2 2 0 0 0 0-2.8Z\"/><circle cx=\"7.5\" cy=\"7.5\" r=\"1\"/>"),
        TaskIcon::Terminal => stroked("<path d=\"m4 17 6-6-6-6\"/><path d=\"M12 19h8\"/>"),
        TaskIcon::Trash => stroked("<path d=\"M3 6h18\"/><path d=\"M8 6V4h8v2\"/><path d=\"M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6\"/><path d=\"M10 11v6\"/><path d=\"M14 11v6\"/>"),
        TaskIcon::X => stroked("<path d=\"M18 6 6 18\"/><path d=\"M6 6l12 12\"/>"),
    }
}

pub(crate) fn icon(name: TaskIcon, size: f32) -> Svg {
    svg(ImageSrc::svg_markup(&icon_markup(name))).size(px(size))
}

/* ------------------------------- status tone ------------------------------- */

/// (background, foreground, border) tokens for one effective status pill or
/// card header icon.
pub(crate) fn status_tones(status: &str) -> (ColorFn, ColorFn, ColorFn) {
    match status {
        "done" => (
            boxed(tokens::success_bg()),
            boxed(tokens::success_strong()),
            boxed(tokens::success_line()),
        ),
        "review" => (
            boxed(tokens::lime_soft()),
            boxed(tokens::lime_text()),
            boxed(tokens::lime_line()),
        ),
        "running" | "queued" => (
            boxed(tokens::lime_100()),
            boxed(tokens::lime_text()),
            boxed(tokens::lime_line()),
        ),
        "waiting_approval" => (
            boxed(tokens::warning_bg()),
            boxed(tokens::warning_strong()),
            boxed(tokens::warning_line()),
        ),
        "error" => (
            boxed(tokens::danger_bg()),
            boxed(tokens::danger_strong()),
            boxed(tokens::danger_line()),
        ),
        _ => (
            boxed(tokens::paper_2()),
            boxed(tokens::text_muted()),
            boxed(|| AdaptiveColor::TRANSPARENT),
        ),
    }
}

/// (background, foreground) for the passive 22pt status tile in the card
/// header; the legacy tile uses brighter surfaces than the pill.
fn status_icon_tones(status: &str) -> (ColorFn, ColorFn) {
    match status {
        "running" | "review" => (boxed(tokens::lime_100()), boxed(tokens::lime_text())),
        "queued" => (boxed(tokens::info_bg()), boxed(tokens::info_strong())),
        "waiting_approval" => (boxed(tokens::warning_bg()), boxed(tokens::warning_strong())),
        "done" => (boxed(tokens::success_bg()), boxed(tokens::success_strong())),
        "error" => (boxed(tokens::danger_bg()), boxed(tokens::danger_strong())),
        _ => (boxed(tokens::paper_2()), boxed(tokens::text_muted())),
    }
}

pub(crate) fn status_glyph(status: &str, uncertain: bool) -> TaskIcon {
    if uncertain {
        return TaskIcon::Alert;
    }
    match status {
        "queued" => TaskIcon::Clock,
        "running" => TaskIcon::Spinner,
        "waiting_approval" => TaskIcon::ShieldCheck,
        "review" => TaskIcon::SquareCheck,
        "done" => TaskIcon::Check,
        "error" => TaskIcon::Alert,
        "cancelled" => TaskIcon::CircleStop,
        _ => TaskIcon::Alert,
    }
}

/// The passive status icon in the card header (never clickable).
pub(crate) fn status_icon(status: &str, uncertain: bool) -> impl IntoElement {
    let (bg, fg): (ColorFn, ColorFn) = if uncertain {
        (boxed(tokens::warning_bg()), boxed(tokens::warning_strong()))
    } else {
        status_icon_tones(status)
    };
    view()
        .test_id("task-status-icon")
        .flex_none()
        .size(px(22.0))
        .items_center()
        .justify_center()
        .rounded(px(7.0))
        .bg(bg)
        .text_color(fg)
        .on_press(move |_: &PressEvent| {})
        .child(icon(status_glyph(status, uncertain), 14.0))
}

/// The compact status pill used in the drawer header.
pub(crate) fn status_pill(app: AppStore, status: String, uncertain: bool) -> impl IntoElement {
    let label = if uncertain {
        app.t("task.uncertain")
    } else {
        app.t(crate::domain::task_logic::task_status_label_key(&status))
    };
    let tone_status = if uncertain {
        "waiting_approval"
    } else {
        status.as_str()
    };
    let (bg, fg, border) = status_tones(tone_status);
    // Legacy pill glyphs: done shows a check, error a warning triangle,
    // running/queued a spinner; review/approval/neutral show a small dot.
    let glyph: AnyElement = if uncertain {
        view().into_element()
    } else {
        match status.as_str() {
            "done" => icon(TaskIcon::Check, 12.0).into_element(),
            "error" => icon(TaskIcon::Alert, 12.0).into_element(),
            "running" | "queued" => icon(TaskIcon::Spinner, 12.0).into_element(),
            _ => {
                let (_, dot_fg, _) = status_tones(&status);
                view()
                    .flex_none()
                    .size(px(6.0))
                    .rounded_full()
                    .bg(dot_fg)
                    .into_element()
            }
        }
    };
    view()
        .flex_none()
        .h(px(25.0))
        .px(px(9.0))
        .flex_row()
        .items_center()
        .gap(px(5.0))
        .rounded_full()
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_color(fg)
        .child(glyph)
        .child(
            text(label)
                .text_size(px(11.5))
                .line_height(px(15.0))
                .font_weight(FontWeight(650)),
        )
}

/* ------------------------------ small controls ----------------------------- */

/// A 32pt icon-only button (legacy `.icon-btn`) with an accessible label.
pub(crate) fn icon_button(
    icon_name: TaskIcon,
    label: impl Fn() -> String + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let on_press = defer_action(on_press);
    nsh_base::button()
        .cursor_pointer()
        .accessibility_label(move || Some(SharedString::from(label())))
        .on_press(on_press)
        .flex_none()
        .size(px(32.0))
        .items_center()
        .justify_center()
        .rounded(px(10.0))
        .text_color(tokens::text_muted())
        .hover(|s| s.bg(tokens::hover_bg()).text_color(tokens::heading()))
        .active(|s| s.bg(tokens::active_bg()))
        .focus_visible(|s| {
            s.outline(px(2.0))
                .outline_offset(px(2.0))
                .outline_color(move || theme().ring)
        })
        .disabled_style(|s| s.opacity(0.4))
        .child(icon(icon_name, 18.0))
}

/// An icon button whose hover state turns destructive (legacy remove row).
pub(crate) fn danger_icon_button(
    icon_name: TaskIcon,
    label: impl Fn() -> String + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let on_press = defer_action(on_press);
    nsh_base::button()
        .cursor_pointer()
        .accessibility_label(move || Some(SharedString::from(label())))
        .on_press(on_press)
        .flex_none()
        .size(px(32.0))
        .items_center()
        .justify_center()
        .rounded(px(10.0))
        .text_color(tokens::text_muted())
        .hover(|s| {
            s.bg(tokens::danger_bg())
                .text_color(tokens::danger_strong())
        })
        .active(|s| s.bg(tokens::active_bg()))
        .focus_visible(|s| {
            s.outline(px(2.0))
                .outline_offset(px(2.0))
                .outline_color(move || theme().ring)
        })
        .disabled_style(|s| s.opacity(0.4))
        .child(icon(icon_name, 16.0))
}

/// The four "working" bars shown while a task runs.
pub(crate) fn activity_bars() -> impl IntoElement {
    let bars = [12.0f32, 8.0, 11.0, 7.0];
    let mut row = view()
        .flex_none()
        .h(px(14.0))
        .flex_row()
        .items_center()
        .gap(px(2.0));
    for height in bars {
        row = row.child(
            view()
                .w(px(2.5))
                .h(px(height))
                .rounded(px(2.0))
                .bg(tokens::lime_text()),
        );
    }
    row
}

/// The small uppercase eyebrow used by the drawer header and tag modals.
pub(crate) fn eyebrow(label: impl IntoReactive<SharedString>) -> impl IntoElement {
    text(label)
        .text_size(px(10.5))
        .line_height(px(14.0))
        .font_weight(FontWeight(750))
        .letter_spacing(px(1.36))
        .uppercase()
        .text_color(tokens::text_faint())
}

/// A compact soft button (`btn btn-soft btn-sm`) used inside tag modals.
pub(crate) fn soft_button(
    app: AppStore,
    key: &'static str,
    glyph: Option<TaskIcon>,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let on_press = defer_action(on_press);
    let mut button = nsh_base::button()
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
        .border_color(move || theme().border)
        .bg(move || theme().popover)
        .shadow_sm()
        .text_color(move || theme().foreground)
        .hover(|s| {
            s.bg(tokens::panel_hover())
                .border_color(tokens::line_strong())
        })
        .active(|s| s.opacity(0.82))
        .focus_visible(|s| {
            s.outline(px(2.0))
                .outline_offset(px(2.0))
                .outline_color(move || theme().ring)
        })
        .disabled_style(|s| s.opacity(0.5));
    if let Some(glyph) = glyph {
        button = button.child(icon(glyph, 15.0));
    }
    button.child(
        text(move || app.t(key))
            .text_size(px(12.5))
            .line_height(px(17.0))
            .font_weight(FontWeight(650)),
    )
}

/* ------------------------------ dialog sheets ------------------------------ */

/// A dimmed blurring scrim layer; pressing it invokes `on_press`.
pub(crate) fn scrim(on_press: impl Fn() + 'static) -> impl IntoElement {
    view()
        .test_id("modal-scrim")
        .absolute()
        .inset_0()
        .bg(tokens::overlay())
        .on_press(move |_: &PressEvent| on_press())
}

/// The legacy `.form-modal-head` shared by the task tag dialogs.
pub(crate) fn form_modal_head(
    app: AppStore,
    subtitle: impl IntoReactive<SharedString>,
    on_close: impl Fn() + 'static,
) -> impl IntoElement {
    view()
        .flex_none()
        .flex_row()
        .items_start()
        .justify_between()
        .gap(px(12.0))
        .pl(px(24.0))
        .pr(px(20.0))
        .pt(px(20.0))
        .pb(px(16.0))
        .border_b_1()
        .border_color(tokens::line_soft())
        .bg_linear_to_b()
        .gradient_from(move || theme().popover)
        .gradient_to(move || theme().card)
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .min_w(px(0.0))
                .child(
                    view()
                        .flex_none()
                        .size(px(42.0))
                        .items_center()
                        .justify_center()
                        .rounded(px(13.0))
                        .border_1()
                        .border_color(tokens::lime_line())
                        .bg(tokens::lime_100())
                        .text_color(tokens::lime_text())
                        .child(icon(TaskIcon::Tag, 20.0)),
                )
                .child(
                    view()
                        .min_w(px(0.0))
                        .gap(px(2.0))
                        .child(
                            text(move || app.t("task.tags"))
                                .text_size(px(19.0))
                                .line_height(px(25.0))
                                .font_weight(FontWeight(780))
                                .letter_spacing(px(-0.48))
                                .text_color(tokens::heading()),
                        )
                        .child(
                            text(subtitle)
                                .text_size(px(12.5))
                                .line_height(px(19.0))
                                .text_color(tokens::text_muted()),
                        ),
                ),
        )
        .child(icon_button(
            TaskIcon::X,
            move || app.t("common.close"),
            on_close,
        ))
}
