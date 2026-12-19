import { Store } from '@tanstack/react-store';
import type { AgentProfile, Bot } from '../types';

export interface ConfirmOptions {
  title: () => string;
  message: () => string;
  confirmLabel?: () => string;
  cancelLabel?: () => string;
  tone?: 'danger' | 'default';
  onConfirm: () => void | Promise<void>;
}

export interface UiState {
  botModal: { open: boolean; bot: Bot | null };
  profileModal: { open: boolean; profile: AgentProfile | null };
  taskDrawerId: string | null;
  confirm: (ConfirmOptions & { open: true }) | null;
}

export const uiStore = new Store<UiState>({
  botModal: { open: false, bot: null },
  profileModal: { open: false, profile: null },
  taskDrawerId: null,
  confirm: null,
});

export const uiActions = {
  openBotModal(bot: Bot | null = null) {
    uiStore.setState((s) => ({ ...s, botModal: { open: true, bot } }));
  },
  closeBotModal() {
    uiStore.setState((s) => ({ ...s, botModal: { open: false, bot: null } }));
  },
  openProfileModal(profile: AgentProfile | null = null) {
    uiStore.setState((s) => ({ ...s, profileModal: { open: true, profile } }));
  },
  closeProfileModal() {
    uiStore.setState((s) => ({ ...s, profileModal: { open: false, profile: null } }));
  },
  openTaskDrawer(taskId: string) {
    uiStore.setState((s) => ({ ...s, taskDrawerId: taskId }));
  },
  closeTaskDrawer() {
    uiStore.setState((s) => ({ ...s, taskDrawerId: null }));
  },
  confirm(options: ConfirmOptions) {
    uiStore.setState((s) => ({ ...s, confirm: { ...options, open: true } }));
  },
  closeConfirm() {
    uiStore.setState((s) => ({ ...s, confirm: null }));
  },
};
