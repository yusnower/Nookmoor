import { useCallback, type SetStateAction } from 'react';
import { Store, useSelector } from '@tanstack/react-store';
import type { Attachment } from '../types';

// Settings is a separate route. Keep unsent input in this window while the
// composer is unmounted, without ever copying it to localStorage or ACP data.
export type ComposerKey = 'new-chat' | `bot:${string}` | `new-task:${string}` | `chat:${string}` | `task:${string}`;
interface ComposerInput {
  text: string;
  attachments: Attachment[];
}

const empty: ComposerInput = { text: '', attachments: [] };
const inputs = new Store<Partial<Record<ComposerKey, ComposerInput>>>({});

function update(key: ComposerKey, change: (previous: ComposerInput) => ComposerInput) {
  inputs.setState((all) => {
    const next = change(all[key] ?? empty);
    const result = { ...all };
    if (!next.text && next.attachments.length === 0) delete result[key];
    else result[key] = next;
    return result;
  });
}

export function discardInput(key: ComposerKey) {
  update(key, () => empty);
}

export function resetInputs() {
  inputs.setState(() => ({}));
}

export function useComposerInput(key: ComposerKey) {
  const input = useSelector(inputs, (all) => all[key] ?? empty);
  const setText = useCallback((text: string) => {
    update(key, (previous) => ({ ...previous, text }));
  }, [key]);
  const setAttachments = useCallback((action: SetStateAction<Attachment[]>) => {
    update(key, (previous) => ({
      ...previous,
      attachments: typeof action === 'function' ? action(previous.attachments) : action,
    }));
  }, [key]);
  return { ...input, setText, setAttachments };
}
