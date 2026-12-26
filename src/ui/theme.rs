use nsh_base::theme;
use nsh_core::prelude::*;

fn token(name: &'static str) -> impl Fn() -> AdaptiveColor {
    move || theme().color(name).unwrap_or(theme().foreground)
}

pub fn lime_500() -> impl Fn() -> AdaptiveColor {
    token("lime-500")
}

pub fn sidebar_foreground_strong() -> impl Fn() -> AdaptiveColor {
    token("sidebar-foreground-strong")
}

pub fn sidebar_active_foreground() -> impl Fn() -> AdaptiveColor {
    token("sidebar-active-foreground")
}

pub fn sidebar_selected_overlay() -> impl Fn() -> AdaptiveColor {
    token("sidebar-selected-overlay")
}

pub fn paper_2() -> impl Fn() -> AdaptiveColor {
    token("paper-2")
}

pub fn paper_3() -> impl Fn() -> AdaptiveColor {
    token("paper-3")
}

pub fn surface_2() -> impl Fn() -> AdaptiveColor {
    token("surface-2")
}

pub fn background() -> impl Fn() -> AdaptiveColor {
    token("background")
}

pub fn foreground() -> impl Fn() -> AdaptiveColor {
    token("foreground")
}

pub fn popover() -> impl Fn() -> AdaptiveColor {
    token("popover")
}

pub fn popover_foreground() -> impl Fn() -> AdaptiveColor {
    token("popover-foreground")
}

pub fn primary() -> impl Fn() -> AdaptiveColor {
    token("primary")
}

pub fn primary_foreground() -> impl Fn() -> AdaptiveColor {
    token("primary-foreground")
}

pub fn secondary() -> impl Fn() -> AdaptiveColor {
    token("secondary")
}

pub fn secondary_foreground() -> impl Fn() -> AdaptiveColor {
    token("secondary-foreground")
}

pub fn muted() -> impl Fn() -> AdaptiveColor {
    token("muted")
}

pub fn muted_foreground() -> impl Fn() -> AdaptiveColor {
    token("muted-foreground")
}

pub fn accent() -> impl Fn() -> AdaptiveColor {
    token("accent")
}

pub fn accent_foreground() -> impl Fn() -> AdaptiveColor {
    token("accent-foreground")
}

pub fn destructive() -> impl Fn() -> AdaptiveColor {
    token("destructive")
}

pub fn ring() -> impl Fn() -> AdaptiveColor {
    token("ring")
}

pub fn sidebar() -> impl Fn() -> AdaptiveColor {
    token("sidebar")
}

pub fn sidebar_foreground() -> impl Fn() -> AdaptiveColor {
    token("sidebar-foreground")
}

pub fn sidebar_primary() -> impl Fn() -> AdaptiveColor {
    token("sidebar-primary")
}

pub fn sidebar_primary_foreground() -> impl Fn() -> AdaptiveColor {
    token("sidebar-primary-foreground")
}

pub fn sidebar_accent() -> impl Fn() -> AdaptiveColor {
    token("sidebar-accent")
}

pub fn sidebar_accent_foreground() -> impl Fn() -> AdaptiveColor {
    token("sidebar-accent-foreground")
}

pub fn sidebar_border() -> impl Fn() -> AdaptiveColor {
    token("sidebar-border")
}

pub fn sidebar_ring() -> impl Fn() -> AdaptiveColor {
    token("sidebar-ring")
}

pub fn card() -> impl Fn() -> AdaptiveColor {
    token("card")
}

pub fn panel_hover() -> impl Fn() -> AdaptiveColor {
    token("panel-hover")
}

pub fn heading() -> impl Fn() -> AdaptiveColor {
    token("heading")
}

pub fn line() -> impl Fn() -> AdaptiveColor {
    token("border")
}

pub fn line_strong() -> impl Fn() -> AdaptiveColor {
    token("line-strong")
}

pub fn line_soft() -> impl Fn() -> AdaptiveColor {
    token("line-soft")
}

pub fn text_2() -> impl Fn() -> AdaptiveColor {
    token("text-2")
}

pub fn text_muted() -> impl Fn() -> AdaptiveColor {
    token("text-muted")
}

pub fn text_faint() -> impl Fn() -> AdaptiveColor {
    token("text-faint")
}

pub fn lime_soft() -> impl Fn() -> AdaptiveColor {
    token("lime-soft")
}

pub fn lime_hover() -> impl Fn() -> AdaptiveColor {
    token("lime-hover")
}

pub fn lime_line() -> impl Fn() -> AdaptiveColor {
    token("lime-line")
}

pub fn lime_strong_line() -> impl Fn() -> AdaptiveColor {
    token("lime-strong-line")
}

pub fn lime_text() -> impl Fn() -> AdaptiveColor {
    token("lime-text")
}

pub fn lime_400() -> impl Fn() -> AdaptiveColor {
    token("lime-400")
}

pub fn lime_300() -> impl Fn() -> AdaptiveColor {
    token("lime-300")
}

pub fn lime_100() -> impl Fn() -> AdaptiveColor {
    token("lime-100")
}

pub fn lime_400_hover() -> impl Fn() -> AdaptiveColor {
    token("lime-400-hover")
}

pub fn ink_900() -> impl Fn() -> AdaptiveColor {
    token("ink-900")
}

pub fn ink_800() -> impl Fn() -> AdaptiveColor {
    token("ink-800")
}

pub fn ink_950() -> impl Fn() -> AdaptiveColor {
    token("ink-950")
}

pub fn moss_700() -> impl Fn() -> AdaptiveColor {
    token("moss-700")
}

pub fn moss_600() -> impl Fn() -> AdaptiveColor {
    token("moss-600")
}

pub fn moss_500() -> impl Fn() -> AdaptiveColor {
    token("moss-500")
}

pub fn moss_100() -> impl Fn() -> AdaptiveColor {
    token("moss-100")
}

pub fn quote_bg() -> impl Fn() -> AdaptiveColor {
    token("quote-bg")
}

pub fn segmented() -> impl Fn() -> AdaptiveColor {
    token("segmented")
}

pub fn focus_line() -> impl Fn() -> AdaptiveColor {
    token("focus-line")
}

pub fn app_glow() -> impl Fn() -> AdaptiveColor {
    token("app-glow")
}

pub fn app_glow_warm() -> impl Fn() -> AdaptiveColor {
    token("app-glow-warm")
}

pub fn sidebar_top() -> impl Fn() -> AdaptiveColor {
    token("sidebar-top")
}

pub fn sidebar_mid() -> impl Fn() -> AdaptiveColor {
    token("sidebar-mid")
}

pub fn sidebar_bottom() -> impl Fn() -> AdaptiveColor {
    token("sidebar-bottom")
}

pub fn sidebar_glow() -> impl Fn() -> AdaptiveColor {
    token("sidebar-glow")
}

pub fn sidebar_warm() -> impl Fn() -> AdaptiveColor {
    token("sidebar-warm")
}

pub fn code_block_bg() -> impl Fn() -> AdaptiveColor {
    token("code-block-bg")
}

pub fn code_block_fg() -> impl Fn() -> AdaptiveColor {
    token("code-block-fg")
}

pub fn code_block_border() -> impl Fn() -> AdaptiveColor {
    token("code-block-border")
}

pub fn user_bubble_from() -> impl Fn() -> AdaptiveColor {
    token("user-bubble-from")
}

pub fn user_bubble_to() -> impl Fn() -> AdaptiveColor {
    token("user-bubble-to")
}

pub fn user_bubble_fg() -> impl Fn() -> AdaptiveColor {
    token("user-bubble-fg")
}

pub fn brand_mark_bg() -> impl Fn() -> AdaptiveColor {
    token("brand-mark-bg")
}

pub fn brand_mark_fg() -> impl Fn() -> AdaptiveColor {
    token("brand-mark-fg")
}

pub fn inline_code_bg() -> impl Fn() -> AdaptiveColor {
    token("inline-code-bg")
}

pub fn send_bg() -> impl Fn() -> AdaptiveColor {
    token("send-bg")
}

pub fn send_fg() -> impl Fn() -> AdaptiveColor {
    token("send-fg")
}

pub fn send_hover() -> impl Fn() -> AdaptiveColor {
    token("send-hover")
}

pub fn send_disabled_bg() -> impl Fn() -> AdaptiveColor {
    token("send-disabled-bg")
}

pub fn send_disabled_fg() -> impl Fn() -> AdaptiveColor {
    token("send-disabled-fg")
}

pub fn button_ink_bg() -> impl Fn() -> AdaptiveColor {
    token("button-ink-bg")
}

pub fn button_ink_fg() -> impl Fn() -> AdaptiveColor {
    token("button-ink-fg")
}

pub fn button_ink_hover() -> impl Fn() -> AdaptiveColor {
    token("button-ink-hover")
}

pub fn button_lime_bg() -> impl Fn() -> AdaptiveColor {
    token("button-lime-bg")
}

pub fn button_lime_fg() -> impl Fn() -> AdaptiveColor {
    token("button-lime-fg")
}

pub fn button_lime_hover() -> impl Fn() -> AdaptiveColor {
    token("button-lime-hover")
}

pub fn button_danger_fg() -> impl Fn() -> AdaptiveColor {
    token("button-danger-fg")
}

pub fn hover_bg() -> impl Fn() -> AdaptiveColor {
    token("hover-bg")
}

pub fn active_bg() -> impl Fn() -> AdaptiveColor {
    token("active-bg")
}

pub fn focus_ring() -> impl Fn() -> AdaptiveColor {
    token("focus-ring")
}

pub fn sidebar_footer_bg() -> impl Fn() -> AdaptiveColor {
    token("sidebar-footer-bg")
}

pub fn input_bg() -> impl Fn() -> AdaptiveColor {
    token("input-bg")
}

pub fn success() -> impl Fn() -> AdaptiveColor {
    token("success")
}

pub fn success_strong() -> impl Fn() -> AdaptiveColor {
    token("success-strong")
}

pub fn success_bg() -> impl Fn() -> AdaptiveColor {
    token("success-bg")
}

pub fn success_line() -> impl Fn() -> AdaptiveColor {
    token("success-line")
}

pub fn warning() -> impl Fn() -> AdaptiveColor {
    token("warning")
}

pub fn warning_strong() -> impl Fn() -> AdaptiveColor {
    token("warning-strong")
}

pub fn warning_bg() -> impl Fn() -> AdaptiveColor {
    token("warning-bg")
}

pub fn warning_line() -> impl Fn() -> AdaptiveColor {
    token("warning-line")
}

pub fn danger() -> impl Fn() -> AdaptiveColor {
    token("danger")
}

pub fn danger_strong() -> impl Fn() -> AdaptiveColor {
    token("danger-strong")
}

pub fn danger_bg() -> impl Fn() -> AdaptiveColor {
    token("danger-bg")
}

pub fn danger_line() -> impl Fn() -> AdaptiveColor {
    token("danger-line")
}

pub fn info() -> impl Fn() -> AdaptiveColor {
    token("info")
}

pub fn info_strong() -> impl Fn() -> AdaptiveColor {
    token("info-strong")
}

pub fn info_bg() -> impl Fn() -> AdaptiveColor {
    token("info-bg")
}

pub fn info_line() -> impl Fn() -> AdaptiveColor {
    token("info-line")
}

pub fn code_bg() -> impl Fn() -> AdaptiveColor {
    token("code-bg")
}

pub fn permission_bg() -> impl Fn() -> AdaptiveColor {
    token("permission-bg")
}

pub fn overlay() -> impl Fn() -> AdaptiveColor {
    token("overlay")
}

pub fn on_fill() -> impl Fn() -> AdaptiveColor {
    token("on-fill")
}

pub fn sidebar_muted() -> impl Fn() -> AdaptiveColor {
    token("sidebar-muted")
}

pub fn sidebar_faint() -> impl Fn() -> AdaptiveColor {
    token("sidebar-faint")
}

pub fn sidebar_active_bg() -> impl Fn() -> AdaptiveColor {
    token("sidebar-active-bg")
}

pub fn sidebar_active_line() -> impl Fn() -> AdaptiveColor {
    token("sidebar-active-line")
}

pub fn sidebar_hover_bg() -> impl Fn() -> AdaptiveColor {
    token("sidebar-hover-bg")
}

pub fn sidebar_lime_text() -> impl Fn() -> AdaptiveColor {
    token("sidebar-lime-text")
}

pub fn sidebar_chat_active() -> impl Fn() -> AdaptiveColor {
    token("sidebar-chat-active")
}

/// Accent names understood by the tile palette; anything unknown falls back
/// to the lime brand accent.
pub fn normalize_accent(accent: &str) -> &'static str {
    match accent {
        "lime" => "lime",
        "coral" => "coral",
        "sky" => "sky",
        "violet" => "violet",
        "amber" => "amber",
        "rose" => "rose",
        "teal" => "teal",
        "ink" => "ink",
        _ => "lime",
    }
}

/// Accent tile helpers shared by bot avatars, assistant avatars and model
/// tiles. Unknown accents fall back to `lime`.
fn accent_token(accent: &str, suffix: &str) -> &'static str {
    match (accent, suffix) {
        ("lime", "bg") => "accent-lime-bg",
        ("lime", "fg") => "accent-lime-fg",
        ("lime", _) => "accent-lime-solid",
        ("coral", "bg") => "accent-coral-bg",
        ("coral", "fg") => "accent-coral-fg",
        ("coral", _) => "accent-coral-solid",
        ("sky", "bg") => "accent-sky-bg",
        ("sky", "fg") => "accent-sky-fg",
        ("sky", _) => "accent-sky-solid",
        ("violet", "bg") => "accent-violet-bg",
        ("violet", "fg") => "accent-violet-fg",
        ("violet", _) => "accent-violet-solid",
        ("amber", "bg") => "accent-amber-bg",
        ("amber", "fg") => "accent-amber-fg",
        ("amber", _) => "accent-amber-solid",
        ("rose", "bg") => "accent-rose-bg",
        ("rose", "fg") => "accent-rose-fg",
        ("rose", _) => "accent-rose-solid",
        ("teal", "bg") => "accent-teal-bg",
        ("teal", "fg") => "accent-teal-fg",
        ("teal", _) => "accent-teal-solid",
        ("ink", "bg") => "accent-ink-bg",
        ("ink", "fg") => "accent-ink-fg",
        ("ink", _) => "accent-ink-solid",
        (_, "bg") => "accent-lime-bg",
        (_, "fg") => "accent-lime-fg",
        (_, _) => "accent-lime-solid",
    }
}

pub fn accent_bg(accent: &str) -> impl Fn() -> AdaptiveColor {
    token(accent_token(accent, "bg"))
}

pub fn accent_fg(accent: &str) -> impl Fn() -> AdaptiveColor {
    token(accent_token(accent, "fg"))
}

pub fn accent_solid(accent: &str) -> impl Fn() -> AdaptiveColor {
    token(accent_token(accent, "solid"))
}

pub fn radius_card() -> impl Fn() -> Points {
    move || px(theme().number("radius-card").unwrap_or(14.0))
}

pub fn radius_panel() -> impl Fn() -> Points {
    move || px(theme().number("radius-panel").unwrap_or(18.0))
}

pub fn radius_dialog() -> impl Fn() -> Points {
    move || px(theme().number("radius-dialog").unwrap_or(22.0))
}

pub fn sidebar_width() -> impl Fn() -> Points {
    move || px(theme().number("sidebar-width").unwrap_or(274.0))
}

pub fn font_sans() -> SharedString {
    theme()
        .font("font-sans")
        .map(SharedString::from)
        .unwrap_or_else(|| SharedString::from("Manrope, sans-serif"))
}

pub fn font_mono() -> SharedString {
    theme()
        .font("font-mono")
        .map(SharedString::from)
        .unwrap_or_else(|| SharedString::from("monospace"))
}

pub fn font_serif() -> impl Fn() -> SharedString {
    move || {
        theme()
            .font("font-serif")
            .map(SharedString::from)
            .unwrap_or_else(|| SharedString::from("Instrument Serif, Georgia, serif"))
    }
}

/// Floating, auto-hiding scrollbars shared by every scroll view and list in
/// the app: a thin translucent thumb over the viewport that only appears
/// while the user scrolls or drags it.
pub fn scrollbar_theme() -> nsh_base::ScrollbarTheme {
    let mut vertical = nsh_base::ScrollbarLook::default();
    vertical.class = Some("absolute top-0 right-0 bottom-0 w-[14px] p-[4px]".into());
    vertical.thumb_class =
        Some("w-full rounded-full bg-foreground/20 hover:bg-foreground/35".into());
    let mut horizontal = nsh_base::ScrollbarLook::default();
    horizontal.class = Some("absolute left-0 right-0 bottom-0 h-[14px] p-[4px]".into());
    horizontal.thumb_class =
        Some("h-full rounded-full bg-foreground/20 hover:bg-foreground/35".into());
    let mut motion = nsh_base::ScrollbarMotion::default();
    motion.idle = 1400.0;
    motion.enter = 120.0;
    motion.exit = 180.0;
    let mut theme = nsh_base::ScrollbarTheme::default();
    theme.mode = nsh_base::ScrollbarMode::Scrolling;
    theme.motion = motion;
    theme.min_thumb_length = px(36.0);
    theme.vertical = Some(vertical);
    theme.horizontal = Some(horizontal);
    theme
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrollbar_theme_is_floating_and_auto_hiding() {
        let theme = scrollbar_theme();
        assert_eq!(theme.mode, nsh_base::ScrollbarMode::Scrolling);
        assert_eq!(theme.motion.idle, 1400.0);
        assert!(theme.motion.enter > 0.0);
        assert!(theme.motion.exit > 0.0);
        let vertical = theme.vertical.expect("vertical look");
        assert!(vertical
            .class
            .as_deref()
            .is_some_and(|class| class.contains("absolute")));
        assert!(vertical
            .thumb_class
            .as_deref()
            .is_some_and(|class| class.contains("rounded-full")));
        let horizontal = theme.horizontal.expect("horizontal look");
        assert!(horizontal
            .class
            .as_deref()
            .is_some_and(|class| class.contains("absolute")));
    }
}
