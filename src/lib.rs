//! Nookmoor's pure Rust Native Shell application.

pub mod domain;
pub mod features;
pub mod shell;
pub mod state;
pub mod ui;

use nookmoor_core::CoreOptions;
use nsh_core::{
    desktop::WindowAttributes,
    element::desktop::{current_window, on_reopen, window as app_window},
    prelude::*,
};

use crate::state::{AppStore, UiStore};

/// The application's native UI set.
#[native_module("nookmoor/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>().assets(assets!());
}

/// The application root.
#[component]
pub fn App() -> impl IntoElement {
    nsh_base::set_scrollbar_theme(Some(crate::ui::theme::scrollbar_theme()));
    let app = AppStore::boot(CoreOptions::default());
    let ui = UiStore::new();
    provide_context(app);
    provide_context(ui);
    provide_context(crate::ui::markdown::markdown_parts());

    let content = move || {
        let window = current_window();
        let restore_window = window.clone();
        on_reopen(move || {
            restore_window.restore();
            restore_window.focus();
        });
        let close_window = window.clone();
        window.on_close_press(move |_| close_window.minimize());
        shell::shell()
    };

    let mut attributes = WindowAttributes::default();
    attributes.min_size = Some(Some(size(px(1040.0), px(700.0))));
    attributes.close_on_press = Some(false);

    app_window()
        .id("main")
        .title("Nookmoor")
        .default_size(size(px(1320.0), px(860.0)))
        .attributes(attributes)
        .content(content)
}
