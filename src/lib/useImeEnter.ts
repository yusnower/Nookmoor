import { useCallback, type RefObject } from 'react';

// WebKit can finish the composition just *before* dispatching the confirming
// keydown. Keep this fallback short and end it on keyup, pointer input or blur.
const COMMIT_TAIL_MS = 40;

export function createImeGuard() {
  let composing = false;
  let confirming = false;
  let committedAt = -Infinity;
  const justCommitted = (now: number) => now >= committedAt && now - committedAt < COMMIT_TAIL_MS;
  const reset = () => {
    composing = false;
    confirming = false;
    committedAt = -Infinity;
  };
  const start = () => {
    reset();
    composing = true;
  };
  const end = (e: CompositionEvent) => {
    composing = false;
    committedAt = e.data && !confirming ? e.timeStamp : -Infinity;
  };
  const release = () => {
    confirming = false;
    committedAt = -Infinity;
  };

  function isImeEnter(e: KeyboardEvent) {
    const inComposition = composing || e.isComposing;
    const handled = inComposition || e.keyCode === 229 || justCommitted(e.timeStamp);
    committedAt = -Infinity;
    confirming = handled;
    // Do not cancel the native IME while it's accepting its candidate.
    if (handled && !inComposition) e.preventDefault();
    return handled;
  }

  function beforeInput(e: InputEvent) {
    // A WebView may still try to insert a line break. Preserve every text
    // edit from the IME, including the final insertFromComposition.
    if (e.inputType !== 'insertLineBreak' && e.inputType !== 'insertParagraph') return;
    if (composing || e.isComposing || confirming || justCommitted(e.timeStamp)) {
      e.preventDefault();
      release();
    }
  }

  return { start, end, reset, release, isImeEnter, beforeInput };
}

// A callback ref also attaches to textareas mounted later inside modal portals.
export function useImeEnter(ref?: RefObject<HTMLTextAreaElement | null>) {
  return useCallback((input: HTMLTextAreaElement | null) => {
    if (!input) return;
    if (ref) ref.current = input;
    const guard = createImeGuard();
    const controller = new AbortController();
    const options = { signal: controller.signal };
    input.addEventListener('compositionstart', guard.start, options);
    input.addEventListener('compositionend', guard.end, options);
    // Keep the confirming key out of React's delegated Markdown and send handlers.
    input.addEventListener('keydown', (e) => {
      if (e.key === 'Enter' && guard.isImeEnter(e)) e.stopPropagation();
    }, options);
    // React's synthetic beforeinput does not expose native inputType reliably.
    input.addEventListener('beforeinput', guard.beforeInput, options);
    input.addEventListener('keyup', guard.release, options);
    input.addEventListener('pointerdown', guard.release, options);
    input.addEventListener('blur', guard.reset, options);
    return () => {
      controller.abort();
      if (ref) ref.current = null;
    };
  }, [ref]);
}
