import { t } from './i18n';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open } from '@tauri-apps/plugin-dialog';
import type {
  AcpEvent,
  AcpTarget,
  AgentProfile,
  AgentTestResult,
  AppData,
  Attachment,
  Bot,
  ProjectInfo,
  Settings,
} from '../types';
import type { Bridge, CreateTaskInput } from './bridgeTypes';

export class TauriBridge implements Bridge {
  isDesktop = true;

  subscribe(listener: (event: AcpEvent) => void): () => void {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    void listen<AcpEvent>('acp-event', (event) => listener(event.payload)).then((fn) => {
      if (disposed) fn();
      else unlisten = fn;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }

  loadApp(): Promise<AppData> {
    return invoke<AppData>('load_app');
  }

  resetDemo(): Promise<AppData> {
    return invoke<AppData>('reset_demo');
  }

  saveBot(bot: Bot): Promise<AppData> {
    return invoke<AppData>('save_bot', { bot });
  }

  deleteBot(id: string): Promise<AppData> {
    return invoke<AppData>('delete_bot', { id });
  }

  clearBotChat(botId: string): Promise<AppData> {
    return invoke<AppData>('clear_bot_chat', { botId });
  }

  saveProfile(profile: AgentProfile): Promise<AppData> {
    return invoke<AppData>('save_profile', { profile });
  }

  deleteProfile(id: string): Promise<AppData> {
    return invoke<AppData>('delete_profile', { id });
  }

  testProfile(profile: AgentProfile): Promise<AgentTestResult> {
    return invoke<AgentTestResult>('test_profile', { profile });
  }

  prepareProfile(profileId: string): Promise<AppData> {
    return invoke<AppData>('prepare_profile', { profileId });
  }

  refreshProfileQuota(profileId: string): Promise<AppData> {
    return invoke<AppData>('refresh_profile_quota', { profileId });
  }

  saveSettings(settings: Settings): Promise<AppData> {
    return invoke<AppData>('save_settings', { settings });
  }

  createConversation(profileId: string): Promise<{ data: AppData; id: string }> {
    return invoke<{ data: AppData; id: string }>('create_conversation', { profileId });
  }

  updateConversation(
    id: string,
    patch: { title?: string; modelId?: string; cwd?: string | null },
  ): Promise<AppData> {
    return invoke<AppData>('update_conversation', { id, patch });
  }

  deleteConversation(id: string): Promise<AppData> {
    return invoke<AppData>('delete_conversation', { id });
  }

  sendMessage(
    conversationId: string,
    profileId: string,
    text: string,
    attachments: Attachment[],
    configOverrides?: Record<string, string | boolean>,
  ): Promise<AppData> {
    return invoke<AppData>('send_message', {
      conversationId,
      profileId,
      text,
      attachments,
      configOverrides: configOverrides ?? null,
    });
  }

  sendBotMessage(
    botId: string,
    text: string,
    attachments: Attachment[],
    profileId?: string,
    configOverrides?: Record<string, string | boolean>,
  ): Promise<AppData> {
    return invoke<AppData>('send_bot_message', {
      botId,
      text,
      attachments,
      profileId: profileId ?? null,
      configOverrides: configOverrides ?? null,
    });
  }

  createTask(input: CreateTaskInput): Promise<AppData> {
    return invoke<AppData>('create_task', {
      botId: input.botId,
      prompt: input.prompt,
      modelId: input.modelId ?? null,
      attachments: input.attachments ?? [],
      configOverrides: input.configOverrides ?? null,
    });
  }

  sendTaskMessage(
    taskId: string,
    text: string,
    attachments: Attachment[],
    profileId?: string,
    configOverrides?: Record<string, string | boolean>,
  ): Promise<AppData> {
    return invoke<AppData>('send_task_message', {
      taskId,
      text,
      attachments,
      profileId: profileId ?? null,
      configOverrides: configOverrides ?? null,
    });
  }

  retryTask(taskId: string): Promise<AppData> {
    return invoke<AppData>('retry_task', { taskId });
  }

  completeTask(taskId: string): Promise<AppData> {
    return invoke<AppData>('complete_task', { taskId });
  }

  deleteTask(taskId: string): Promise<AppData> {
    return invoke<AppData>('delete_task', { taskId });
  }

  cancelTarget(target: AcpTarget): Promise<void> {
    return invoke<void>('cancel_target', { target });
  }

  answerPermission(target: AcpTarget, requestId: string, optionId: string | null): Promise<void> {
    return invoke<void>('answer_permission', { target, requestId, optionId });
  }

  setConfigOption(target: AcpTarget, configId: string, value: string | boolean): Promise<void> {
    return invoke<void>('set_config_option', { target, configId, value });
  }

  setSessionModel(target: AcpTarget, modelId: string): Promise<void> {
    return invoke<void>('set_session_model', { target, modelId });
  }

  setSessionMode(target: AcpTarget, modeId: string): Promise<void> {
    return invoke<void>('set_session_mode', { target, modeId });
  }

  async pickFolder(): Promise<string | null> {
    const picked = await open({ directory: true, multiple: false, title: t('bot.selectProject') });
    if (!picked) return null;
    return Array.isArray(picked) ? (picked[0] ?? null) : picked;
  }

  async pickAttachments(): Promise<Attachment[]> {
    const picked = await open({ directory: false, multiple: true, title: t('attachment.add') });
    if (!picked) return [];
    const paths = Array.isArray(picked) ? picked : [picked];
    if (paths.length === 0) return [];
    return invoke<Attachment[]>('prepare_attachments', { paths });
  }

  async prepareFile(_file: File): Promise<Attachment> {
    // Desktop drag-and-drop of raw File objects is not supported; use pickAttachments.
    throw new Error(t('attachment.select'));
  }

  inspectProject(path: string): Promise<ProjectInfo> {
    return invoke<ProjectInfo>('inspect_project', { path });
  }

  openPath(path: string): Promise<void> {
    return invoke<void>('open_path', { path });
  }

  openUrl(url: string): Promise<void> {
    return invoke<void>('open_url', { url });
  }

  readLocalImage(path: string): Promise<string> {
    return invoke<string>('read_local_image', { path });
  }
}
