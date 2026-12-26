//! Task board and task detail drawer.
//!
//! Entry points (frozen, see `docs/ARCHITECTURE.md`):
//! - [`task_board`] renders the status filters, the tag filter, the
//!   virtualized task card list and the new-task composer for one bot.
//! - [`task_drawer`] renders the task detail overlay (conversation, ACP
//!   logs, append composer, review/cancel actions) for one task id.
//!
//! The host renders the drawer above the page content, e.g.:
//! `when(move || ui.task_drawer_id().is_some(),
//!       move || tasks::task_drawer(app, ui, ui.task_drawer_id().unwrap()))`.

mod board;
mod card;
mod detail;
mod logic;
mod tags;
mod ui;

pub use board::task_board;
pub use detail::task_drawer;
