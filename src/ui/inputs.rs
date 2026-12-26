//! Shared controlled-text-input plumbing.
//!
//! Native text views defer programmatic `value` updates while an input method
//! composes marked text, and they report the committed text before the
//! composition ends. `TextMirror` keeps the visible input value separate from
//! the app's source signal so:
//! - external writes (clear/reset/preset) during a composition mark an
//!   override and remain authoritative after the composition commits;
//! - the composition is blurred so it cannot stay stuck with stale text;
//! - button actions that read text (send/save/test) run after the composition
//!   commit instead of reading stale pre-composition state.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use nsh_base::Input;
use nsh_core::element::{linked_signal, LinkedSignal};
use nsh_core::prelude::*;

thread_local! {
    static ACTIVE_COMPOSITION: Cell<Option<ElementRef>> = const { Cell::new(None) };
    static DEFERRED_ACTIONS: RefCell<VecDeque<Box<dyn FnOnce()>>> =
        const { RefCell::new(VecDeque::new()) };
}

pub fn composition_started(input: ElementRef) {
    ACTIVE_COMPOSITION.with(|slot| slot.set(Some(input)));
}

pub fn commit_active_composition() {
    if let Some(input) = ACTIVE_COMPOSITION.with(|slot| slot.get()) {
        input.commit_composition();
    }
}

pub fn composition_ended() {
    ACTIVE_COMPOSITION.with(|slot| slot.set(None));
    let actions: Vec<Box<dyn FnOnce()>> = DEFERRED_ACTIONS.with(|queue| {
        let mut queue = queue.borrow_mut();
        queue.drain(..).collect()
    });
    for action in actions {
        action();
    }
}

/// Runs `action` after the active IME composition commits. Returns true when
/// the action was deferred; calls `blur` on the composing input so the native
/// editor commits its marked text.
pub fn defer_until_composition_ends(action: impl FnOnce() + 'static) -> bool {
    let Some(input) = ACTIVE_COMPOSITION.with(|slot| slot.get()) else {
        return false;
    };
    DEFERRED_ACTIONS.with(|queue| queue.borrow_mut().push_back(Box::new(action)));
    input.commit_composition();
    true
}

/// Wraps a button/action callback so it reads the final IME text.
pub fn defer_action(action: impl Fn() + 'static) -> impl Fn() + 'static {
    let action: Rc<dyn Fn()> = Rc::new(action);
    move || {
        let run = Rc::clone(&action);
        if defer_until_composition_ends(move || run()) {
            return;
        }
        action();
    }
}

/// Visible value + composition state for one controlled input. The app keeps
/// owning its source signal; this mirror is what the native input binds to.
#[derive(Clone, Copy)]
pub struct TextMirror {
    display: LinkedSignal<String>,
    composing: Signal<bool>,
    pending_external: Stored<bool>,
    seen: Stored<String>,
}

impl TextMirror {
    /// Follows `source` while idle; during a composition the visible value
    /// stays at the last committed text until the composition ends.
    pub fn bind(source: Rc<dyn Fn() -> String>) -> Self {
        let initial = untracked(|| source());
        let composing = signal(false);
        let pending_external = stored(false);
        let seen = stored(initial.clone());
        let applied = stored(initial);
        let display = linked_signal({
            let source = Rc::clone(&source);
            move || {
                let next = source();
                if composing.get() {
                    applied.get()
                } else {
                    pending_external.replace(false);
                    applied.replace(next.clone());
                    next
                }
            }
        });
        let mirror = Self {
            display,
            composing,
            pending_external,
            seen,
        };
        // External source writes during a composition win over the marked
        // text: commit the composition so the pending value applies promptly.
        effect(move || {
            let next = source();
            if composing.get_untracked() {
                if next != seen.get() {
                    pending_external.replace(true);
                    commit_active_composition();
                }
            } else {
                seen.replace(next);
            }
        });
        mirror
    }

    /// The native input's bound value (reactive read).
    pub fn display(&self) -> String {
        self.display.get()
    }

    pub fn is_composing(&self) -> bool {
        self.composing.get_untracked()
    }

    /// Accepts a native text edit unless an external override is waiting for
    /// the composition to finish. Returns true when the edit was accepted.
    pub fn input_changed(&self, text: &str) -> bool {
        if self.pending_external.get() {
            return false;
        }
        if self.display.get_untracked() != text {
            self.display.set(text.to_owned());
        }
        true
    }

    pub fn begin_composition(&self) {
        self.seen.replace(self.display.get_untracked());
        self.pending_external.replace(false);
        self.composing.set(true);
    }

    pub fn end_composition(&self, _source: String) {
        self.composing.set(false);
        self.pending_external.replace(false);
    }
}

/// Extension for simple controlled inputs: binds the mirror's display value,
/// routes native changes through the source signal, and manages IME
/// composition.
pub trait TextInputExt {
    fn bind_text<S, C>(self, source: S, on_change: C) -> Self
    where
        S: Fn() -> String + 'static,
        C: Fn(&str) + 'static;
}

impl TextInputExt for Input {
    fn bind_text<S, C>(self, source: S, on_change: C) -> Self
    where
        S: Fn() -> String + 'static,
        C: Fn(&str) + 'static,
    {
        let source: Rc<dyn Fn() -> String> = Rc::new(source);
        let mirror = TextMirror::bind(Rc::clone(&source));
        let input_ref = element_ref();
        let change: Rc<dyn Fn(&str)> = Rc::new(on_change);
        let source_for_end = Rc::clone(&source);
        self.element_ref(&input_ref)
            .value(move || mirror.display())
            .on_change(move |text: &str| {
                if mirror.input_changed(text) {
                    change(text);
                }
            })
            .on_composition_change(move |composition: &Composition| {
                if composition.composing {
                    mirror.begin_composition();
                    composition_started(input_ref);
                } else {
                    mirror.end_composition(source_for_end());
                    composition_ended();
                }
            })
    }
}
