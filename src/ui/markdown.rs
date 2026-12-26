//! Shared `TextView` part styling so Markdown in chat, task cards and file
//! previews matches the legacy Manrope typography and paper palette.

use nsh_base::text_view::{TextViewPart, TextViewParts};
use nsh_base::theme;
use nsh_core::prelude::*;

use crate::ui::theme as tokens;

fn tok(name: &'static str) -> impl Fn() -> AdaptiveColor {
    move || theme().color(name).unwrap_or(theme().foreground)
}

/// The application-wide Markdown part styles. Provided once at the root so
/// every `text_view` inherits the same reading typography.
pub fn markdown_parts() -> TextViewParts {
    let sans = tokens::font_sans();
    let mono = tokens::font_mono();
    TextViewParts::new()
        .part(TextViewPart::Root, {
            let sans = sans.clone();
            move |s| {
                s.text_size(px(14.0))
                    .line_height(px(24.5))
                    .font_family(sans.clone())
                    .text_color(tok("foreground"))
            }
        })
        .part(TextViewPart::Heading, |s| {
            s.font_weight(FontWeight(750)).text_color(tokens::heading())
        })
        .part(TextViewPart::Heading1, |s| {
            s.text_size(px(20.0))
                .line_height(px(27.6))
                .letter_spacing(px(-0.36))
        })
        .part(TextViewPart::Heading2, |s| {
            s.text_size(px(17.5))
                .line_height(px(24.2))
                .letter_spacing(px(-0.32))
        })
        .part(TextViewPart::Heading3, |s| {
            s.text_size(px(15.0))
                .line_height(px(20.7))
                .letter_spacing(px(-0.27))
        })
        .part(TextViewPart::Heading4, |s| {
            s.text_size(px(14.0))
                .line_height(px(19.3))
                .letter_spacing(px(-0.25))
        })
        .part(TextViewPart::Strong, |s| {
            s.font_weight(FontWeight(750)).text_color(tokens::heading())
        })
        .part(TextViewPart::Emphasis, |s| s.italic())
        .part(TextViewPart::Link, |s| {
            s.text_color(tokens::moss_600())
                .underline()
                .text_decoration_color(tokens::moss_600())
                .underline_offset(px(3.0))
        })
        .part(TextViewPart::Blockquote, |s| {
            s.bg(tokens::quote_bg())
                .border_s(px(3.0))
                .border_color(tokens::moss_500())
                .rounded_r(px(11.0))
                .py(px(10.0))
                .pe(px(14.0))
                .ps(px(14.0))
                .text_color(tokens::text_2())
        })
        .part(TextViewPart::Code, {
            let mono = mono.clone();
            move |s| {
                s.font_family(mono.clone())
                    .text_size(px(12.0))
                    .bg(tok("inline-code-bg"))
                    .text_color(tokens::moss_700())
                    .px(px(5.0))
                    .py(px(1.0))
                    .rounded(px(5.0))
            }
        })
        .part(TextViewPart::CodeBlock, |s| {
            s.bg(tokens::code_block_bg())
                .border_1()
                .border_color(tokens::code_block_border())
                .rounded(px(14.0))
        })
        .part(TextViewPart::CodeBlockCode, {
            let mono = mono.clone();
            move |s| {
                s.font_family(mono.clone())
                    .text_size(px(12.5))
                    .line_height(px(21.0))
                    .text_color(tokens::code_block_fg())
            }
        })
        .part(TextViewPart::CodeBlockHeader, |s| {
            s.text_color(tokens::code_block_fg())
        })
        .part(TextViewPart::ListMarker, |s| {
            s.text_color(tokens::text_faint())
                .font_weight(FontWeight(600))
        })
        .part(TextViewPart::Keyboard, move |s| {
            s.font_family(mono.clone())
                .text_size(px(11.0))
                .bg(tokens::inline_code_bg())
                .px(px(5.0))
                .py(px(1.0))
                .rounded(px(5.0))
        })
}
