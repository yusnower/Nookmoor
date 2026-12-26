use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

use crate::ui::theme as tokens;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconName {
    Close,
    Add,
    Settings,
    Bot,
    Chat,
    Tasks,
    Back,
    ChevronRight,
    ChevronUp,
    Expand,
    Check,
    Flag,
    Stop,
    Retry,
    Delete,
    Edit,
    Folder,
    FolderOpen,
    Attachment,
    Send,
    More,
    File,
    FileText,
    Image,
    Info,
    Warning,
    Copy,
    ExternalLink,
    Sparkles,
    Kanban,
    ArrowUpRight,
    ArrowDown,
    AtSign,
    Terminal,
    Search,
    ShieldCheck,
    Wrench,
    Clock,
    Refresh,
    Palette,
    Sliders,
    Moon,
    Sun,
    Monitor,
    Circle,
    CircleCheck,
    CircleX,
    Tag,
    Star,
    StarFill,
    Link,
    Bolt,
    ChartBar,
}

const CLOSE: ImageAsset = asset!("icons/x.svg");
const ADD: ImageAsset = asset!("icons/plus.svg");
const SETTINGS: ImageAsset = asset!("icons/settings.svg");
const BOT: ImageAsset = asset!("icons/bot.svg");
const CHAT: ImageAsset = asset!("icons/message-circle.svg");
const TASKS: ImageAsset = asset!("icons/list-todo.svg");
const BACK: ImageAsset = asset!("icons/chevron-left.svg");
const CHEVRON_RIGHT: ImageAsset = asset!("icons/chevron-right.svg");
const EXPAND: ImageAsset = asset!("icons/chevron-down.svg");
const CHECK: ImageAsset = asset!("icons/check.svg");
const FLAG: ImageAsset = asset!("icons/flag.svg");
const STOP: ImageAsset = asset!("icons/square.svg");
const RETRY: ImageAsset = asset!("icons/rotate-ccw.svg");
const DELETE: ImageAsset = asset!("icons/trash.svg");
const EDIT: ImageAsset = asset!("icons/pencil.svg");
const FOLDER: ImageAsset = asset!("icons/folder.svg");
const ATTACHMENT: ImageAsset = asset!("icons/paperclip.svg");
const SEND: ImageAsset = asset!("icons/send.svg");
const MORE: ImageAsset = asset!("icons/ellipsis.svg");
const FILE: ImageAsset = asset!("icons/file.svg");
const IMAGE: ImageAsset = asset!("icons/image.svg");
const INFO: ImageAsset = asset!("icons/info.svg");
const WARNING: ImageAsset = asset!("icons/triangle-alert.svg");
const COPY: ImageAsset = asset!("icons/copy.svg");
const EXTERNAL_LINK: ImageAsset = asset!("icons/external-link.svg");

const STROKE: &str =
    "fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"";

fn markup(body: &str) -> String {
    format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" {STROKE}>{body}</svg>")
}

fn inline_body(name: IconName) -> Option<&'static str> {
    Some(match name {
        IconName::Sparkles => {
            "<path d=\"M12 3l1.9 5.1L19 10l-5.1 1.9L12 17l-1.9-5.1L5 10l5.1-1.9Z\"/><path d=\"M19 15l.75 2.25L22 18l-2.25.75L19 21l-.75-2.25L16 18l2.25-.75Z\"/>"
        }
        IconName::Kanban => {
            "<rect x=\"3\" y=\"4\" width=\"18\" height=\"16\" rx=\"2\"/><path d=\"M8 4v16\"/><path d=\"M16 4v16\"/><path d=\"M11 9h2\"/><path d=\"M11 13h2\"/><path d=\"M13 9v4\"/>"
        }
        IconName::FolderOpen => {
            "<path d=\"m6 14 1.45-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.55 6a2 2 0 0 1-1.94 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.93a2 2 0 0 1 1.66.9l.82 1.2a2 2 0 0 0 1.66.9H18a2 2 0 0 1 2 2v2\"/>"
        }
        IconName::ArrowUpRight => "<path d=\"M7 7h10v10\"/><path d=\"M7 17 17 7\"/>",
        IconName::ArrowDown => "<path d=\"M12 5v14\"/><path d=\"m19 12-7 7-7-7\"/>",
        IconName::AtSign => {
            "<circle cx=\"12\" cy=\"12\" r=\"4\"/><path d=\"M16 8v5a3 3 0 0 0 6 0v-1a10 10 0 1 0-3.5 7.7\"/>"
        }
        IconName::Terminal => "<path d=\"m4 17 6-6-6-6\"/><path d=\"M12 19h8\"/>",
        IconName::Search => "<circle cx=\"11\" cy=\"11\" r=\"7\"/><path d=\"m21 21-4.3-4.3\"/>",
        IconName::ShieldCheck => {
            "<path d=\"M20 13c0 5-3.5 7.5-8 9-4.5-1.5-8-4-8-9V6l8-3 8 3Z\"/><path d=\"m9 12 2 2 4-4\"/>"
        }
        IconName::Wrench => {
            "<path d=\"M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.77-3.77a6 6 0 0 1-7.94 7.94l-6.91 6.91a2.12 2.12 0 0 1-3-3l6.91-6.91a6 6 0 0 1 7.94-7.94l-3.76 3.76z\"/>"
        }
        IconName::Clock => "<circle cx=\"12\" cy=\"12\" r=\"9\"/><path d=\"M12 7v5l3 2\"/>",
        IconName::Refresh => {
            "<path d=\"M21 12a9 9 0 1 1-2.6-6.4\"/><path d=\"M21 3v6h-6\"/>"
        }
        IconName::Palette => {
            "<circle cx=\"13.5\" cy=\"6.5\" r=\"1\"/><circle cx=\"17.5\" cy=\"10.5\" r=\"1\"/><circle cx=\"8.5\" cy=\"7.5\" r=\"1\"/><circle cx=\"6.5\" cy=\"12.5\" r=\"1\"/><path d=\"M12 2a10 10 0 0 0 0 20 2.5 2.5 0 0 0 2.5-2.5c0-.6-.2-1.1-.6-1.56a1.6 1.6 0 0 1 1.2-2.66H17a5 5 0 0 0 5-5c0-4.42-4.48-8-10-8Z\"/>"
        }
        IconName::Sliders => {
            "<path d=\"M4 6h10\"/><path d=\"M18 6h2\"/><path d=\"M4 12h2\"/><path d=\"M10 12h10\"/><path d=\"M4 18h8\"/><path d=\"M16 18h4\"/><circle cx=\"16\" cy=\"6\" r=\"2\"/><circle cx=\"8\" cy=\"12\" r=\"2\"/><circle cx=\"14\" cy=\"18\" r=\"2\"/>"
        }
        IconName::Moon => {
            "<path d=\"M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z\"/>"
        }
        IconName::Sun => {
            "<circle cx=\"12\" cy=\"12\" r=\"4\"/><path d=\"M12 2v2\"/><path d=\"M12 20v2\"/><path d=\"m4.9 4.9 1.4 1.4\"/><path d=\"m17.7 17.7 1.4 1.4\"/><path d=\"M2 12h2\"/><path d=\"M20 12h2\"/><path d=\"m4.9 19.1 1.4-1.4\"/><path d=\"m17.7 6.3 1.4-1.4\"/>"
        }
        IconName::Monitor => {
            "<rect x=\"2\" y=\"3\" width=\"20\" height=\"14\" rx=\"2\"/><path d=\"M8 21h8\"/><path d=\"M12 17v4\"/>"
        }
        IconName::Circle => "<circle cx=\"12\" cy=\"12\" r=\"9\"/>",
        IconName::CircleCheck => {
            "<circle cx=\"12\" cy=\"12\" r=\"9\"/><path d=\"m9 12 2 2 4-4\"/>"
        }
        IconName::CircleX => {
            "<circle cx=\"12\" cy=\"12\" r=\"9\"/><path d=\"m15 9-6 6\"/><path d=\"m9 9 6 6\"/>"
        }
        IconName::Tag => {
            "<path d=\"M12 2H3v9l9.3 9.3a2 2 0 0 0 2.8 0l6.2-6.2a2 2 0 0 0 0-2.8Z\"/><circle cx=\"7.5\" cy=\"7.5\" r=\"1\"/>"
        }
        IconName::Star => {
            "<path d=\"m12 3 2.7 5.6 6.1.8-4.5 4.2 1.1 6-5.4-3-5.4 3 1.1-6L3.2 9.4l6.1-.8Z\"/>"
        }
        IconName::StarFill => {
            "<path fill=\"currentColor\" stroke=\"none\" d=\"m12 3 2.7 5.6 6.1.8-4.5 4.2 1.1 6-5.4-3-5.4 3 1.1-6L3.2 9.4l6.1-.8Z\"/>"
        }
        IconName::Link => {
            "<path d=\"M10 13a5 5 0 0 0 7.07 0l2.83-2.83a5 5 0 0 0-7.07-7.07L11 4.93\"/><path d=\"M14 11a5 5 0 0 0-7.07 0L4.1 13.83a5 5 0 0 0 7.07 7.07L13 19.07\"/>"
        }
        IconName::Bolt => "<path d=\"M13 2 3 14h7l-1 8 10-12h-7l1-8Z\"/>",
        IconName::ChartBar => "<path d=\"M3 3v18h18\"/><path d=\"M7 16v-5\"/><path d=\"M12 16V7\"/><path d=\"M17 16v-8\"/>",
        _ => return None,
    })
}

pub fn icon(name: IconName, size: f32) -> Svg {
    if let Some(body) = inline_body(name) {
        return svg(ImageSrc::svg_markup(&markup(body)))
            .size(px(size))
            .flex_none();
    }
    let asset = match name {
        IconName::Close => CLOSE,
        IconName::Add => ADD,
        IconName::Settings => SETTINGS,
        IconName::Bot => BOT,
        IconName::Chat => CHAT,
        IconName::Tasks => TASKS,
        IconName::Back => BACK,
        IconName::ChevronRight => CHEVRON_RIGHT,
        IconName::ChevronUp => {
            return svg(ImageSrc::svg_markup(&markup("<path d=\"m18 15-6-6-6 6\"/>")))
                .size(px(size))
                .flex_none()
        }
        IconName::Expand => EXPAND,
        IconName::Check => CHECK,
        IconName::Flag => FLAG,
        IconName::Stop => STOP,
        IconName::Retry => RETRY,
        IconName::Delete => DELETE,
        IconName::Edit => EDIT,
        IconName::Folder => FOLDER,
        IconName::Attachment => ATTACHMENT,
        IconName::Send => SEND,
        IconName::More => MORE,
        IconName::File => FILE,
        IconName::FileText => {
            return svg(ImageSrc::svg_markup(&markup(
                "<path d=\"M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z\"/><path d=\"M15 2v5h5\"/><path d=\"M9 13h6\"/><path d=\"M9 17h6\"/>",
            )))
            .size(px(size))
            .flex_none()
        }
        IconName::Image => IMAGE,
        IconName::Info => INFO,
        IconName::Warning => WARNING,
        IconName::Copy => COPY,
        IconName::ExternalLink => EXTERNAL_LINK,
        IconName::Sparkles
        | IconName::Kanban
        | IconName::FolderOpen
        | IconName::ArrowUpRight
        | IconName::ArrowDown
        | IconName::AtSign
        | IconName::Terminal
        | IconName::Search
        | IconName::ShieldCheck
        | IconName::Wrench
        | IconName::Clock
        | IconName::Refresh
        | IconName::Palette
        | IconName::Sliders
        | IconName::Moon
        | IconName::Sun
        | IconName::Monitor
        | IconName::Circle
        | IconName::CircleCheck
        | IconName::CircleX
        | IconName::Tag
        | IconName::Star
        | IconName::StarFill
        | IconName::Link
        | IconName::Bolt
        | IconName::ChartBar => unreachable!(),
    };
    svg(asset).size(px(size)).flex_none()
}

/// The Nookmoor gate mark: lime rounded tile with the arch + dot glyph.
pub fn brand_mark(size: f32) -> impl IntoElement {
    let glyph = "<path d=\"M13.44 28.13V19.06a6.56 6.56 0 0 1 13.12 0v9.07M7.19 28.13h25.62\"/><circle cx=\"20\" cy=\"20.5\" r=\"2.38\" fill=\"currentColor\" stroke=\"none\"/>";
    let svg_view = svg(ImageSrc::svg_markup(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 40 40\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2.35\" stroke-linecap=\"round\" stroke-linejoin=\"round\">{glyph}</svg>"
    )))
        .size(px(size))
        .text_color(tokens::brand_mark_fg());
    view()
        .flex_none()
        .size(px(size))
        .items_center()
        .justify_center()
        .rounded(px(size * 0.3))
        .bg(tokens::brand_mark_bg())
        .shadow_sm()
        .child(svg_view)
}
