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

export type ConfigOverrides = Record<string, string | boolean>;

export interface CreateTaskInput {
  botId: string;
  prompt: string;
  modelId?: string;
  attachments?: Attachment[];
  configOverrides?: ConfigOverrides;
}

export interface Bridge {
  isDesktop: boolean;

  subscribe(listener: (event: AcpEvent) => void): () => void;

  loadApp(): Promise<AppData>;
  resetDemo(): Promise<AppData>;

  saveBot(bot: Bot): Promise<AppData>;
  deleteBot(id: string): Promise<AppData>;
  clearBotChat(botId: string): Promise<AppData>;

  saveProfile(profile: AgentProfile): Promise<AppData>;
  deleteProfile(id: string): Promise<AppData>;
  testProfile(profile: AgentProfile): Promise<AgentTestResult>;
  /** Starts a throwaway ACP session to discover model choices before a chat has started. */
  prepareProfile(profileId: string): Promise<AppData>;
  /** Queries ACP quota/status for this agent (5-hour / weekly limits, credits, etc.). */
  refreshProfileQuota(profileId: string): Promise<AppData>;

  saveSettings(settings: Settings): Promise<AppData>;

  createConversation(profileId: string): Promise<{ data: AppData; id: string }>;
  updateConversation(id: string, patch: { title?: string; modelId?: string; cwd?: string | null }): Promise<AppData>;
  deleteConversation(id: string): Promise<AppData>;
  sendMessage(
    conversationId: string,
    profileId: string,
    text: string,
    attachments: Attachment[],
    configOverrides?: ConfigOverrides,
  ): Promise<AppData>;
  sendBotMessage(
    botId: string,
    text: string,
    attachments: Attachment[],
    profileId?: string,
    configOverrides?: ConfigOverrides,
  ): Promise<AppData>;

  createTask(input: CreateTaskInput): Promise<AppData>;
  sendTaskMessage(
    taskId: string,
    text: string,
    attachments: Attachment[],
    profileId?: string,
    configOverrides?: ConfigOverrides,
  ): Promise<AppData>;
  retryTask(taskId: string): Promise<AppData>;
  completeTask(taskId: string): Promise<AppData>;
  deleteTask(taskId: string): Promise<AppData>;

  cancelTarget(target: AcpTarget): Promise<void>;
  answerPermission(target: AcpTarget, requestId: string, optionId: string | null): Promise<void>;
  setConfigOption(target: AcpTarget, configId: string, value: string | boolean): Promise<void>;
  setSessionModel(target: AcpTarget, modelId: string): Promise<void>;
  setSessionMode(target: AcpTarget, modeId: string): Promise<void>;

  pickFolder(): Promise<string | null>;
  pickAttachments(): Promise<Attachment[]>;
  prepareFile(file: File): Promise<Attachment>;
  inspectProject(path: string): Promise<ProjectInfo>;
  openPath(path: string): Promise<void>;
  openUrl(url: string): Promise<void>;
  readLocalImage(path: string): Promise<string>;
}
