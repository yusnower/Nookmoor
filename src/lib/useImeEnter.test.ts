import { describe, expect, it, vi } from 'vitest';
import { createImeGuard } from './useImeEnter';

function enter(timeStamp: number, isComposing = false, keyCode = 13) {
  return { timeStamp, keyCode, isComposing, preventDefault: vi.fn() } as unknown as KeyboardEvent;
}

function input(inputType: string, timeStamp = 100) {
  return { inputType, timeStamp, preventDefault: vi.fn() } as unknown as InputEvent;
}

function commit(timeStamp = 100, data = '好') {
  return { data, timeStamp } as CompositionEvent;
}

describe('IME candidate confirmation', () => {
  it('leaves the native candidate edit alone but blocks the associated line break', () => {
    const ime = createImeGuard();
    ime.start();
    const key = enter(90, true);
    expect(ime.isImeEnter(key)).toBe(true);
    expect(key.preventDefault).not.toHaveBeenCalled();
    ime.end(commit());
    const text = input('insertFromComposition');
    ime.beforeInput(text);
    expect(text.preventDefault).not.toHaveBeenCalled();
    const line = input('insertLineBreak');
    ime.beforeInput(line);
    expect(line.preventDefault).toHaveBeenCalledOnce();
    expect(ime.isImeEnter(enter(101))).toBe(false);
  });

  it('covers the WebKit keydown order and keyCode 229 even without isComposing', () => {
    const ime = createImeGuard();
    ime.start();
    ime.end(commit());
    const key = enter(101);
    expect(ime.isImeEnter(key)).toBe(true);
    expect(key.preventDefault).toHaveBeenCalledOnce();
    ime.release();
    expect(ime.isImeEnter(enter(102))).toBe(false);
    expect(ime.isImeEnter(enter(200, false, 229))).toBe(true);
    expect(ime.isImeEnter(enter(201))).toBe(false);
  });

  it('guards beforeinput without keyboard events and allows intentional breaks', () => {
    const ime = createImeGuard();
    ime.start();
    ime.end(commit());
    const stray = input('insertParagraph', 101);
    ime.beforeInput(stray);
    expect(stray.preventDefault).toHaveBeenCalledOnce();
    const intentional = input('insertLineBreak', 102);
    ime.beforeInput(intentional);
    expect(intentional.preventDefault).not.toHaveBeenCalled();
  });

  it('does not carry an IME commit across cancellation, blur or a later Enter', () => {
    const ime = createImeGuard();
    ime.start();
    ime.end(commit(100, ''));
    expect(ime.isImeEnter(enter(101))).toBe(false);
    ime.start();
    ime.reset();
    expect(ime.isImeEnter(enter(102))).toBe(false);
    ime.start();
    ime.end(commit());
    expect(ime.isImeEnter(enter(201))).toBe(false);
  });
});
