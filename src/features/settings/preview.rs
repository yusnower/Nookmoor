//! File preview host: renders the top of `UiStore::preview_stack` as a
//! modal dialog — Markdown through `text_view` (with in-app link routing to
//! other previewable files) and images through the native `image` element.

use std::time::Duration;

use nsh_base::text_view::TextViewLinkPressEvent;
use nsh_base::theme;
use nsh_core::prelude::*;

use crate::domain::links::{
    image_mime_from_path, preview_kind_for_path, resolve_href_target, resolve_local_path,
    LinkTarget, PreviewKind,
};
use crate::state::ui::PreviewEntry;
use crate::state::{AppStore, UiStore};
use crate::ui::controls;
use crate::ui::icons::{icon, IconName};
use crate::ui::theme as tokens;

/// How the host gets an entry's content.
#[derive(Debug, PartialEq, Eq)]
enum PreviewLoadPlan {
    /// Markdown content is already in hand (pushed with the entry).
    Content(String),
    /// Image source is already in hand (a data URL or remote URL).
    ImageSource(String),
    /// Markdown must be read from a local path.
    ReadMarkdown(String),
    /// Image bytes must be read from a local path.
    ReadImage(String),
    /// The entry cannot be shown (a localized error key).
    Error(&'static str),
}

fn preview_load_plan(entry: &PreviewEntry) -> PreviewLoadPlan {
    match entry.kind {
        PreviewKind::Markdown => {
            if let Some(content) = &entry.content {
                PreviewLoadPlan::Content(content.clone())
            } else if let Some(path) = &entry.path {
                PreviewLoadPlan::ReadMarkdown(path.clone())
            } else {
                PreviewLoadPlan::Error("error.file")
            }
        }
        PreviewKind::Image => {
            if let Some(src) = &entry.src {
                PreviewLoadPlan::ImageSource(src.clone())
            } else if let Some(path) = &entry.path {
                PreviewLoadPlan::ReadImage(path.clone())
            } else {
                PreviewLoadPlan::Error("preview.noImage")
            }
        }
    }
}

/// What "Open with system app" targets.
#[derive(Clone, Debug, PartialEq, Eq)]
enum SystemTarget {
    Path(String),
    Url(String),
}

fn system_target_for(entry: &PreviewEntry) -> Option<SystemTarget> {
    if let Some(path) = &entry.path {
        return Some(SystemTarget::Path(path.clone()));
    }
    if let Some(src) = &entry.src {
        if src.starts_with("http://") || src.starts_with("https://") {
            return Some(SystemTarget::Url(src.clone()));
        }
    }
    None
}

/// Where a Markdown link goes: another in-app preview, the system opener, or
/// nowhere (`#` anchors, unresolvable targets).
#[derive(Clone, Debug, PartialEq, Eq)]
enum LinkRoute {
    Preview(String),
    SystemPath(String),
    SystemUrl(String),
    Task(String),
}

fn route_href(href: &str, base_path: Option<&str>) -> Option<LinkRoute> {
    match resolve_href_target(href, base_path)? {
        LinkTarget::Url(url) => Some(LinkRoute::SystemUrl(url)),
        LinkTarget::Task(task_id) => Some(LinkRoute::Task(task_id)),
        LinkTarget::Path(path) => {
            if preview_kind_for_path(&path).is_some() {
                Some(LinkRoute::Preview(path))
            } else {
                Some(LinkRoute::SystemPath(path))
            }
        }
    }
}

/// Rewrites relative Markdown image sources onto `base_path` so the native
/// image element can load them. External URLs, data URIs and anchors stay.
fn rewrite_image_sources(markdown: &str, base_path: Option<&str>) -> String {
    let Some(base) = base_path.filter(|base| !base.trim().is_empty()) else {
        return markdown.to_string();
    };
    let mut out = String::with_capacity(markdown.len());
    let mut rest = markdown;
    while let Some(bang) = rest.find("![") {
        out.push_str(&rest[..bang]);
        let after_bang = &rest[bang + 2..];
        let Some(close) = after_bang.find("](") else {
            out.push_str(&rest[bang..]);
            return out;
        };
        let alt = &after_bang[..close];
        let src_start = bang + 2 + close + 2;
        let after_src = &rest[src_start..];
        let Some(end) = after_src.find(')') else {
            out.push_str(&rest[bang..]);
            return out;
        };
        let src = after_src[..end].trim();
        let rewritten = rewrite_image_source(src, base);
        out.push_str("![");
        out.push_str(alt);
        out.push_str("](");
        out.push_str(&rewritten);
        out.push(')');
        rest = &after_src[end + 1..];
    }
    out.push_str(rest);
    out
}

fn rewrite_image_source(src: &str, base: &str) -> String {
    if src.starts_with("http://")
        || src.starts_with("https://")
        || src.starts_with("data:")
        || src.starts_with("asset:")
        || src.starts_with('#')
    {
        return src.to_string();
    }
    // Keep a title suffix (`![a](path "title")`) intact.
    let (path_part, title) = match src.find('"') {
        Some(index) => (&src[..index], &src[index..]),
        None => (src, ""),
    };
    let resolved = resolve_local_path(path_part.trim(), Some(base));
    if image_mime_from_path(&resolved).is_some() || path_part.trim() == resolved.as_str() {
        format!("{resolved}{title}")
    } else {
        src.to_string()
    }
}

#[derive(Clone, Copy)]
struct PreviewState {
    current_id: Signal<Option<String>>,
    loading: Signal<bool>,
    content: Signal<String>,
    image_src: Signal<String>,
    error: Signal<Option<String>>,
    generation: Signal<u64>,
}

/// Global host for the `UiStore` preview stack; mount next to the other
/// overlay hosts in the shell.
pub fn file_preview_host(app: AppStore, ui: UiStore) -> impl IntoElement {
    let state = PreviewState {
        current_id: signal(None),
        loading: signal(false),
        content: signal(String::new()),
        image_src: signal(String::new()),
        error: signal(None),
        generation: signal(0),
    };

    effect(move || {
        let entry = ui.preview_stack().last().cloned();
        set_timeout(Duration::ZERO, move || {
            apply_preview_entry(app, state, entry);
        });
    });

    dynamic(move || match ui.preview_stack().last().cloned() {
        Some(entry) => preview_dialog(app, ui, entry, state).into_element(),
        None => view().into_element(),
    })
}

fn apply_preview_entry(app: AppStore, state: PreviewState, entry: Option<PreviewEntry>) {
    let Some(entry) = entry else {
        if state.current_id.with(|id| id.is_some()) {
            state.current_id.set(None);
            state.loading.set(false);
            state.error.set(None);
            // Do not keep a closed preview's file/image payload alive.
            state.content.set(String::new());
            state.image_src.set(String::new());
        }
        return;
    };
    if state
        .current_id
        .with(|id| id.as_deref() == Some(entry.id.as_str()))
    {
        return;
    }
    state.generation.update(|generation| *generation += 1);
    let generation = state.generation.get_untracked();
    state.current_id.set(Some(entry.id.clone()));
    state.error.set(None);
    match preview_load_plan(&entry) {
        PreviewLoadPlan::Content(content) => {
            state.loading.set(false);
            state.image_src.set(String::new());
            state.content.set(content);
        }
        PreviewLoadPlan::ImageSource(src) => {
            state.loading.set(false);
            state.content.set(String::new());
            state.image_src.set(src);
        }
        PreviewLoadPlan::Error(key) => {
            state.loading.set(false);
            state.content.set(String::new());
            state.image_src.set(String::new());
            state.error.set(Some(key.to_string()));
        }
        PreviewLoadPlan::ReadMarkdown(path) => {
            state.loading.set(true);
            state.content.set(String::new());
            state.image_src.set(String::new());
            spawn_preview_load(app, &state, generation, entry.id.clone(), path, true);
        }
        PreviewLoadPlan::ReadImage(path) => {
            state.loading.set(true);
            state.content.set(String::new());
            state.image_src.set(String::new());
            spawn_preview_load(app, &state, generation, entry.id.clone(), path, false);
        }
    }
}

fn spawn_preview_load(
    app: AppStore,
    state: &PreviewState,
    generation: u64,
    entry_id: String,
    path: String,
    is_markdown: bool,
) {
    let Some(core) = app.core() else {
        return;
    };
    let state = *state;
    spawn(async move {
        let result = if is_markdown {
            core.read_local_markdown(path).await
        } else {
            core.read_local_image(path).await
        };
        // Stale responses (a newer entry or retry) are dropped.
        if state.generation.get_untracked() != generation
            || state.current_id.get_untracked().as_deref() != Some(entry_id.as_str())
        {
            return;
        }
        state.loading.set(false);
        match result {
            Ok(value) if is_markdown => {
                state.image_src.set(String::new());
                state.content.set(value);
            }
            Ok(value) => {
                state.content.set(String::new());
                state.image_src.set(value);
            }
            Err(raw) => {
                state.content.set(String::new());
                state.image_src.set(String::new());
                state.error.set(Some(raw));
            }
        }
    });
}

fn retry(app: AppStore, entry: PreviewEntry, state: PreviewState) {
    state.generation.update(|generation| *generation += 1);
    let generation = state.generation.get_untracked();
    state.error.set(None);
    match preview_load_plan(&entry) {
        PreviewLoadPlan::Content(content) => {
            state.loading.set(false);
            state.image_src.set(String::new());
            state.content.set(content);
        }
        PreviewLoadPlan::ImageSource(src) => {
            state.loading.set(false);
            state.content.set(String::new());
            state.image_src.set(src);
        }
        PreviewLoadPlan::Error(key) => {
            state.loading.set(false);
            state.content.set(String::new());
            state.image_src.set(String::new());
            state.error.set(Some(key.to_string()));
        }
        PreviewLoadPlan::ReadMarkdown(path) => {
            state.loading.set(true);
            state.content.set(String::new());
            state.image_src.set(String::new());
            spawn_preview_load(app, &state, generation, entry.id.clone(), path, true);
        }
        PreviewLoadPlan::ReadImage(path) => {
            state.loading.set(true);
            state.content.set(String::new());
            state.image_src.set(String::new());
            spawn_preview_load(app, &state, generation, entry.id.clone(), path, false);
        }
    }
}

fn preview_dialog(
    app: AppStore,
    ui: UiStore,
    entry: PreviewEntry,
    state: PreviewState,
) -> impl IntoElement {
    let close = move || ui.close_preview(None);
    let width = if entry.kind == PreviewKind::Image {
        960.0
    } else {
        860.0
    };
    nsh_base::dialog()
        .animation(ModalAnimation::Fade)
        .on_cancel(close)
        .flex_1()
        .items_center()
        .justify_center()
        .bg(tokens::overlay())
        .child(
            view()
                .w(px(width))
                .max_w(relative(0.92))
                .max_h(relative(0.9))
                .min_h(px(260.0))
                .flex_col()
                .rounded(px(18.0))
                .bg(move || theme().card)
                .border_1()
                .border_color(move || theme().border)
                .shadow_lg()
                .overflow_hidden()
                .child(header(app, ui, entry.clone()))
                .child(body(app, ui, entry, state)),
        )
}

fn preview_action_button(
    icon_element: impl IntoElement + 'static,
    label: String,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let accessible = label.clone();
    nsh_base::button()
        .cursor_pointer()
        .accessibility_label(move || Some(SharedString::from(accessible.clone())))
        .on_press(on_press)
        .flex_shrink_0()
        .h(px(30.0))
        .px(px(10.0))
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .rounded(px(9.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(tokens::surface_2())
        .hover(|s| {
            s.border_color(tokens::moss_500())
                .bg(tokens::moss_100())
                .text_color(tokens::moss_700())
        })
        .focus_visible(|s| {
            s.outline(px(2.0))
                .outline_offset(px(2.0))
                .outline_color(tokens::moss_500())
        })
        .child(icon_element)
        .child(
            text(label)
                .text_size(px(12.0))
                .line_height(px(16.0))
                .font_weight(FontWeight(650))
                .text_color(tokens::text_2()),
        )
}

fn header(app: AppStore, ui: UiStore, entry: PreviewEntry) -> impl IntoElement {
    let system_target = system_target_for(&entry);
    let name = entry.name.clone();
    let kind = entry.kind;
    let system_button = match system_target {
        Some(SystemTarget::Path(path)) => {
            let open_path = path.clone();
            preview_action_button(
                icon(IconName::ExternalLink, 14.0),
                app.t("preview.openSystem"),
                move || {
                    let open_path = open_path.clone();
                    app.run_void(move |core| async move { core.open_path(open_path).await })
                },
            )
            .into_element()
        }
        Some(SystemTarget::Url(url)) => {
            let open_url = url.clone();
            preview_action_button(
                icon(IconName::ExternalLink, 14.0),
                app.t("preview.openSystem"),
                move || {
                    let open_url = open_url.clone();
                    app.run_void(move |core| async move { core.open_url(open_url).await })
                },
            )
            .into_element()
        }
        None => view().into_element(),
    };
    view()
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .min_h(px(48.0))
        .pl(px(16.0))
        .pr(px(12.0))
        .py(px(10.0))
        .border_b_1()
        .border_color(tokens::line_soft())
        .bg(move || theme().card)
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .min_w(px(0.0))
                .flex_1()
                .text_color(tokens::moss_600())
                .child(icon(
                    if kind == PreviewKind::Markdown {
                        IconName::FileText
                    } else {
                        IconName::Image
                    },
                    16.0,
                ))
                .child(
                    text(name)
                        .text_size(px(13.0))
                        .line_height(px(18.0))
                        .font_weight(FontWeight(700))
                        .text_color(move || theme().foreground)
                        .number_of_lines(1),
                ),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .flex_shrink_0()
                .gap(px(6.0))
                .child(system_button)
                .child(controls::icon_button_label(
                    icon(IconName::Close, 16.0),
                    move || app.t("common.close"),
                    move || ui.close_preview(None),
                )),
        )
}

fn body(app: AppStore, ui: UiStore, entry: PreviewEntry, state: PreviewState) -> impl IntoElement {
    let error_entry = entry.clone();
    let ready_entry = entry.clone();
    view()
        .flex_1()
        .min_h(px(0.0))
        .child(when(
            move || state.loading.get(),
            move || {
                view()
                    .min_h(px(220.0))
                    .child(controls::loading_state(move || app.t("common.loading")))
            },
        ))
        .child(when(
            move || !state.loading.get() && state.error.with(|error| error.is_some()),
            move || {
                let error_entry = error_entry.clone();
                view()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(10.0))
                    .px(px(24.0))
                    .py(px(36.0))
                    .min_h(px(240.0))
                    .child(
                        view()
                            .flex_none()
                            .text_color(tokens::danger())
                            .child(icon(IconName::Warning, 22.0)),
                    )
                    .child(
                        text(move || {
                            let error = state.error.get().unwrap_or_default();
                            if error.starts_with("error.") || error.starts_with("preview.") {
                                app.t(&error)
                            } else {
                                crate::state::i18n::error_message(app.locale(), &error)
                            }
                        })
                        .text_size(px(13.0))
                        .line_height(px(19.5))
                        .text_center()
                        .text_color(tokens::text_muted()),
                    )
                    .child(controls::button_small(
                        move || app.t("preview.retry"),
                        controls::ButtonVariant::Secondary,
                        move || retry(app, error_entry.clone(), state),
                    ))
            },
        ))
        .child(when(
            move || !state.loading.get() && state.error.with(|error| error.is_none()),
            move || match ready_entry.kind {
                PreviewKind::Markdown => {
                    markdown_body(app, ui, ready_entry.clone(), state).into_element()
                }
                PreviewKind::Image => image_body(state).into_element(),
            },
        ))
}

fn markdown_body(
    app: AppStore,
    ui: UiStore,
    entry: PreviewEntry,
    state: PreviewState,
) -> impl IntoElement {
    let base_path = entry.base_path.clone();
    let link_base_path = base_path.clone();
    scroll()
        .wheel_line_height(px(36.0))
        .flex_1()
        .min_h(px(0.0))
        .child(
            view()
                .px(px(22.0))
                .pt(px(18.0))
                .pb(px(24.0))
                .bg(move || theme().card)
                .child(
                    nsh_base::text_view()
                        .markdown(move || {
                            let content = state.content.get();
                            let rewritten = rewrite_image_sources(&content, base_path.as_deref());
                            Some(SharedString::from(rewritten))
                        })
                        .on_link_press(move |event: &TextViewLinkPressEvent| {
                            let url = event.url.to_string();
                            match route_href(&url, link_base_path.as_deref()) {
                                Some(LinkRoute::Preview(path)) => {
                                    ui.open_path_preview(
                                        &path,
                                        crate::state::ui::OpenPreviewOptions::default(),
                                    );
                                }
                                Some(LinkRoute::SystemPath(path)) => {
                                    app.run_void(move |core| async move {
                                        core.open_path(path.clone()).await
                                    });
                                }
                                Some(LinkRoute::SystemUrl(url)) => {
                                    app.run_void(move |core| async move {
                                        core.open_url(url.clone()).await
                                    });
                                }
                                Some(LinkRoute::Task(task_id)) => {
                                    ui.clear_previews();
                                    ui.open_task_drawer(task_id);
                                }
                                None => {}
                            }
                        }),
                ),
        )
}

fn image_body(state: PreviewState) -> impl IntoElement {
    scroll()
        .wheel_line_height(px(36.0))
        .flex_1()
        .min_h(px(0.0))
        .child(
            view()
                .flex_1()
                .items_center()
                .justify_center()
                .p(px(0.0))
                .min_h(px(260.0))
                .bg(tokens::surface_2())
                .child(
                    image(move || state.image_src.get())
                        .w_full()
                        .max_h(px(600.0))
                        .object_fit(ResizeMode::Contain),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::ui::OpenPreviewOptions;

    fn entry(
        kind: PreviewKind,
        path: Option<&str>,
        src: Option<&str>,
        content: Option<&str>,
    ) -> PreviewEntry {
        PreviewEntry {
            id: "preview_1".to_string(),
            kind,
            name: "demo".to_string(),
            path: path.map(str::to_string),
            src: src.map(str::to_string),
            content: content.map(str::to_string),
            base_path: None,
        }
    }

    #[test]
    fn load_plan_reads_local_files_and_marks_missing_paths_as_errors() {
        let markdown = entry(PreviewKind::Markdown, Some("/tmp/README.md"), None, None);
        assert_eq!(
            preview_load_plan(&markdown),
            PreviewLoadPlan::ReadMarkdown("/tmp/README.md".to_string())
        );

        let snapshot = entry(
            PreviewKind::Markdown,
            Some("/tmp/README.md"),
            None,
            Some("# hi"),
        );
        assert_eq!(
            preview_load_plan(&snapshot),
            PreviewLoadPlan::Content("# hi".to_string())
        );

        let image = entry(PreviewKind::Image, Some("/tmp/pic.png"), None, None);
        assert_eq!(
            preview_load_plan(&image),
            PreviewLoadPlan::ReadImage("/tmp/pic.png".to_string())
        );

        let remote = entry(
            PreviewKind::Image,
            None,
            Some("https://example.com/a.png"),
            None,
        );
        assert_eq!(
            preview_load_plan(&remote),
            PreviewLoadPlan::ImageSource("https://example.com/a.png".to_string())
        );

        let missing_md = entry(PreviewKind::Markdown, None, None, None);
        assert_eq!(
            preview_load_plan(&missing_md),
            PreviewLoadPlan::Error("error.file")
        );

        let missing_image = entry(PreviewKind::Image, None, None, None);
        assert_eq!(
            preview_load_plan(&missing_image),
            PreviewLoadPlan::Error("preview.noImage")
        );
    }

    #[test]
    fn system_target_prefers_paths_and_keeps_data_urls_in_app() {
        let image = entry(PreviewKind::Image, Some("/tmp/pic.png"), None, None);
        assert_eq!(
            system_target_for(&image),
            Some(SystemTarget::Path("/tmp/pic.png".to_string()))
        );

        let remote = entry(
            PreviewKind::Image,
            None,
            Some("https://example.com/a.png"),
            None,
        );
        assert_eq!(
            system_target_for(&remote),
            Some(SystemTarget::Url("https://example.com/a.png".to_string()))
        );

        let local_data = entry(
            PreviewKind::Image,
            None,
            Some("data:image/png;base64,AAAA"),
            None,
        );
        assert_eq!(system_target_for(&local_data), None);
    }

    #[test]
    fn link_routing_prefers_in_app_preview_and_sends_others_to_system() {
        assert_eq!(
            route_href("docs/README.md#intro", Some("/tmp/project")),
            Some(LinkRoute::Preview(
                "/tmp/project/docs/README.md".to_string()
            ))
        );
        assert_eq!(
            route_href("./shot.PNG", Some("/tmp/project")),
            Some(LinkRoute::Preview("/tmp/project/shot.PNG".to_string()))
        );
        assert_eq!(
            route_href("index.html", Some("/tmp/project")),
            Some(LinkRoute::SystemPath("/tmp/project/index.html".to_string()))
        );
        assert_eq!(
            route_href("https://example.com/docs", None),
            Some(LinkRoute::SystemUrl("https://example.com/docs".to_string()))
        );
        assert_eq!(
            route_href("mailto:hi@example.com", None),
            Some(LinkRoute::SystemUrl("mailto:hi@example.com".to_string()))
        );
        assert_eq!(route_href("#section", Some("/tmp/project")), None);
    }

    #[test]
    fn image_sources_are_rewritten_onto_the_base_path() {
        let markdown = "![alt](docs/shot.png)\n[x](README.md)\n![b](https://e.com/i.png)";
        let rewritten = rewrite_image_sources(markdown, Some("/tmp/project"));
        assert_eq!(
            rewritten,
            "![alt](/tmp/project/docs/shot.png)\n[x](README.md)\n![b](https://e.com/i.png)"
        );
        // No base path: untouched.
        assert_eq!(rewrite_image_sources(markdown, None), markdown.to_string());
        // Data URIs and anchors stay.
        let data = "![a](data:image/png;base64,AAAA) ![b](#anchor)";
        assert_eq!(rewrite_image_sources(data, Some("/tmp/project")), data);
    }

    #[test]
    fn open_path_preview_accepts_markdown_and_images_only() {
        // Routes through the same classification the host relies on.
        assert_eq!(preview_kind_for_path("a.md"), Some(PreviewKind::Markdown));
        assert_eq!(preview_kind_for_path("a.PNG"), Some(PreviewKind::Image));
        assert_eq!(preview_kind_for_path("a.rs"), None);
        let _ = OpenPreviewOptions::default();
    }
}
