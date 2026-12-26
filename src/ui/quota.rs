//! Shared quota meter rendering used by the sidebar Quota popover and the
//! composer's current-model quota popover.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::domain::usage::{QuotaDisplayGroup, QuotaTone};
use crate::ui::theme as tokens;

pub(crate) fn quota_tone_color(tone: QuotaTone) -> AdaptiveColor {
    match tone {
        QuotaTone::Ok => tokens::moss_500()(),
        QuotaTone::Warning => tokens::warning()(),
        QuotaTone::Exceeded => tokens::danger()(),
    }
}

pub(crate) fn quota_value_color(tone: QuotaTone) -> AdaptiveColor {
    match tone {
        QuotaTone::Ok => tokens::text_2()(),
        QuotaTone::Warning => tokens::warning_strong()(),
        QuotaTone::Exceeded => tokens::danger_strong()(),
    }
}

/// Renders quota pools as compact two-line rows: window + muted reset text on
/// the left, remaining value on the right, and a thin full-width track below.
pub(crate) fn quota_groups_view(groups: &[QuotaDisplayGroup]) -> AnyElement {
    let mut container = view().w_full().flex_col().gap(px(9.0));
    for group in groups {
        let mut block = view().w_full().flex_col().gap(px(6.0));
        if let Some(label) = &group.label {
            block = block.child(
                text(label.clone())
                    .text_size(px(10.0))
                    .line_height(px(13.0))
                    .font_weight(FontWeight(700))
                    .letter_spacing(px(0.25))
                    .text_color(tokens::text_faint()),
            );
        }
        let mut meters = view().w_full().flex_col().gap(px(7.0));
        for meter in &group.meters {
            let tone = meter.tone;
            let reset = meter.reset.clone();
            let fraction = meter.fraction;
            let top = view()
                .w_full()
                .flex_row()
                .items_baseline()
                .justify_between()
                .gap(px(10.0))
                .child(
                    view()
                        .flex_row()
                        .items_baseline()
                        .gap(px(5.0))
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .child(
                            text(meter.window.clone())
                                .text_size(px(11.0))
                                .line_height(px(15.0))
                                .font_weight(FontWeight(600))
                                .number_of_lines(1)
                                .text_color(tokens::text_muted()),
                        )
                        .child(when(!meter.reset.is_empty(), move || {
                            text(format!("· {reset}"))
                                .text_size(px(9.5))
                                .line_height(px(13.0))
                                .font_weight(FontWeight(500))
                                .number_of_lines(1)
                                .text_color(tokens::text_faint())
                                .into_element()
                        })),
                )
                .child(
                    text(meter.remaining.clone())
                        .flex_none()
                        .text_size(px(11.0))
                        .line_height(px(15.0))
                        .font_weight(FontWeight(700))
                        .number_of_lines(1)
                        .text_color(move || quota_value_color(tone)),
                );
            let bar = view()
                .w_full()
                .h(px(3.0))
                .rounded_full()
                .bg(move || theme().foreground.opacity(0.10))
                .overflow_hidden()
                .child(
                    view()
                        .h_full()
                        .w(relative(fraction))
                        .rounded_full()
                        .bg(move || quota_tone_color(tone)),
                );
            meters = meters.child(
                view()
                    .w_full()
                    .flex_col()
                    .gap(px(4.0))
                    .child(top)
                    .child(bar),
            );
        }
        block = block.child(meters);
        container = container.child(block);
    }
    container.into_element()
}

/// Compact multi-meter list for expandable model-picker Agent rows: every
/// meter of the Agent stays readable in the narrow sidebar column, with the
/// same window/remaining hierarchy and full-width thin bar. Reset times stay
/// in the detailed quota popover.
pub(crate) fn quota_compact_groups_view(groups: &[QuotaDisplayGroup]) -> AnyElement {
    let mut container = view().w_full().flex_col().gap(px(6.0));
    for group in groups {
        let mut block = view().w_full().flex_col().gap(px(4.0));
        if let Some(label) = &group.label {
            block = block.child(
                text(label.clone())
                    .text_size(px(9.0))
                    .line_height(px(12.0))
                    .font_weight(FontWeight(700))
                    .number_of_lines(1)
                    .text_color(tokens::text_faint()),
            );
        }
        let mut meters = view().w_full().flex_col().gap(px(5.0));
        for meter in &group.meters {
            let tone = meter.tone;
            let fraction = meter.fraction;
            meters = meters.child(
                view()
                    .w_full()
                    .flex_col()
                    .gap(px(3.0))
                    .child(
                        view()
                            .w_full()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(6.0))
                            .child(
                                text(meter.window.clone())
                                    .text_size(px(9.5))
                                    .line_height(px(12.0))
                                    .font_weight(FontWeight(600))
                                    .number_of_lines(1)
                                    .text_color(tokens::text_muted()),
                            )
                            .child(
                                text(meter.remaining.clone())
                                    .flex_none()
                                    .text_size(px(9.5))
                                    .line_height(px(12.0))
                                    .font_weight(FontWeight(650))
                                    .number_of_lines(1)
                                    .text_color(move || quota_value_color(tone)),
                            ),
                    )
                    .child(
                        view()
                            .w_full()
                            .h(px(3.0))
                            .rounded_full()
                            .bg(move || theme().border)
                            .overflow_hidden()
                            .child(
                                view()
                                    .h_full()
                                    .w(relative(fraction))
                                    .rounded_full()
                                    .bg(move || quota_tone_color(tone)),
                            ),
                    ),
            );
        }
        block = block.child(meters);
        container = container.child(block);
    }
    container.into_element()
}
