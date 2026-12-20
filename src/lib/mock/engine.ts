import { t } from '../i18n';
import type {
  AcpEvent,
  AcpTarget,
  AgentProfile,
  AgentTestResult,
  AppData,
  Attachment,
  Bot,
  ChatMessage,
  Conversation,
  PermissionDecision,
  PermissionOption,
  PermissionRequestInfo,
  ProjectInfo,
  SessionMeta,
  Settings,
  Task,
  ToolCallPreview,
} from '../../types';
import { makeTitle, newId, nowIso, projectNameFromPath } from '../format';
import { profileMaxConcurrent } from '../concurrency';
import { createSeedData, demoQuotaFor, PROFILES_REVISION, synthesizeTaskMessages } from './seed';
import { effectiveDemoMeta, runMockTurn, type MockMode, type MockTurnHooks } from './mockAgent';
import { applyOverridesToMeta, metaHasModelChoices } from '../sessionMeta';
import type { Bridge, ConfigOverrides, CreateTaskInput } from '../bridgeTypes';

const STORAGE_KEY = 'nookmoor.preview.v1';
const LEGACY_STORAGE_KEY = 'hive.preview.v1';
const wait = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

const LEGACY_ADAPTER_UPGRADES: Array<[string, string]> = [
  ['@zed-industries/claude-code-acp', '@agentclientprotocol/claude-agent-acp'],
];

function isLegacyTestProfile(profile: AgentProfile): boolean {
  return (
    !!profile.isDemo ||
    profile.id === 'profile_demo' ||
    profile.name.includes('Hive Demo') ||
    profile.args.some((arg) => arg.includes('acp-demo-agent.mjs'))
  );
}

function sanitizeLegacyMeta(meta: SessionMeta | null | undefined): boolean {
  if (!meta) return false;
  return meta.agentName === 'Hive Demo Agent';
}

function sanitizeLegacyMessage(message: { agentName?: string; agentId?: string; modelName?: string }): boolean {
  let changed = false;
  if (message.agentName === 'Hive Demo Agent') {
    delete message.agentName;
    changed = true;
  }
  if (message.agentId === 'profile_demo') {
    delete message.agentId;
    changed = true;
  }
  if (message.modelName?.includes('Hive Demo')) {
    delete message.modelName;
    changed = true;
  }
  return changed;
}

/** Removes the old preview/test model from saved browser data and repairs references. */
export function migratePreviewData(data: AppData): boolean {
  let changed = false;
  if (!data.profileQuotas) {
    data.profileQuotas = {};
    changed = true;
  }
  const before = data.profiles.length;
  data.profiles = data.profiles.filter((profile) => !isLegacyTestProfile(profile));
  if (data.profiles.length !== before) changed = true;

  for (const profile of data.profiles) {
    const upgraded = profile.args.map((arg) => {
      let next = arg;
      for (const [legacy, official] of LEGACY_ADAPTER_UPGRADES) next = next.replaceAll(legacy, official);
      return next;
    });
    if (upgraded.some((arg, index) => arg !== profile.args[index])) {
      profile.args = upgraded;
      changed = true;
    }
    const usesNpxCodex =
      profile.command === 'npx' &&
      profile.args.some((arg) => arg.includes('@zed-industries/codex-acp') || arg.includes('@agentclientprotocol/codex-acp'));
    if (usesNpxCodex) {
      profile.command = 'codex-acp';
      profile.args = [];
      if (profile.description.includes('npx') || !profile.description.trim()) {
        profile.description = '使用内置 Codex ACP 适配器驱动本机 Codex CLI（需已安装并登录 codex）。';
      }
      changed = true;
    }
    if (sanitizeLegacyMeta(profile.cachedMeta)) {
      profile.cachedMeta = null;
      profile.cachedMetaUpdatedAt = null;
      changed = true;
    }
    const maxConcurrent = profileMaxConcurrent(profile);
    if (profile.maxConcurrent !== maxConcurrent) {
      profile.maxConcurrent = maxConcurrent;
      changed = true;
    }
  }

  if (data.profiles.length === 0) {
    data.profiles = createSeedData().profiles;
    changed = true;
  }

  if ((data.settings.profilesRevision ?? 0) < PROFILES_REVISION) {
    const defaults = createSeedData().profiles;
    for (const id of ['profile_kimi', 'profile_minimax', 'profile_antigravity']) {
      const preset = defaults.find((p) => p.id === id);
      if (!preset) continue;
      const exists = data.profiles.some(
        (p) =>
          p.id === preset.id ||
          (p.command === preset.command && p.args.join('\n') === preset.args.join('\n')),
      );
      if (!exists) data.profiles.push(preset);
    }
    data.settings.profilesRevision = PROFILES_REVISION;
    changed = true;
  }

  const validIds = new Set(data.profiles.map((p) => p.id));
  const fallbackId =
    data.settings.defaultModelId && validIds.has(data.settings.defaultModelId)
      ? data.settings.defaultModelId
      : (data.profiles.find((p) => p.enabled) ?? data.profiles[0]).id;
  if (data.settings.defaultModelId !== fallbackId) {
    data.settings.defaultModelId = fallbackId;
    changed = true;
  }
  for (const bot of data.bots) {
    if (!validIds.has(bot.modelId)) {
      bot.modelId = fallbackId;
      changed = true;
    }
    const nextProtocol = bot.protocol
      .replaceAll(
        '3. 执行任务时直接推进，遇到写入或高风险操作先请求授权；',
        '3. 执行任务时直接推进，必要时说明关键假设与取舍；',
      )
      .replaceAll(
        '2. 涉及写入文件或运行命令前，先说明目的并等待授权；',
        '2. 涉及写入文件或运行命令时，直接推进并记录关键改动；',
      );
    if (nextProtocol !== bot.protocol) {
      bot.protocol = nextProtocol;
      changed = true;
    }
  }
  for (const conversation of data.conversations) {
    if (!validIds.has(conversation.modelId)) {
      conversation.modelId = fallbackId;
      changed = true;
    }
  }
  for (const task of data.tasks) {
    if (!validIds.has(task.modelId)) {
      task.modelId = fallbackId;
      changed = true;
    }
    if (sanitizeLegacyMeta(task.meta)) {
      task.meta = null;
      changed = true;
    }
    if (task.agentName === 'Hive Demo Agent') {
      delete task.agentName;
      changed = true;
    }
    if (!Array.isArray(task.messages) || task.messages.length === 0) {
      task.messages = synthesizeTaskMessages(task);
      changed = true;
    }
  }
  for (const conversation of data.conversations) {
    if (sanitizeLegacyMeta(conversation.meta)) {
      conversation.meta = null;
      changed = true;
    }
    for (const message of conversation.messages) {
      if (sanitizeLegacyMessage(message)) changed = true;
    }
  }
  for (const thread of Object.values(data.botChats)) {
    if (sanitizeLegacyMeta(thread.meta)) {
      thread.meta = null;
      changed = true;
    }
    for (const message of thread.messages) {
      if (sanitizeLegacyMessage(message)) changed = true;
    }
  }
  return changed;
}

type QueuedFollowup =
  | { kind: 'conversation'; text: string; attachments: Attachment[]; modelId: string; cwd?: string }
  | { kind: 'bot_chat'; botId: string; text: string; attachments: Attachment[]; modelId: string }
  | { kind: 'task'; text: string; attachments: Attachment[] };

interface ActiveRun {
  key: string;
  target: AcpTarget;
  messageId: string;
  cancelled: boolean;
  waiters: Set<() => void>;
  followups: QueuedFollowup[];
  pendingPermission: {
    request: PermissionRequestInfo;
    resolve: (decision: PermissionDecision) => void;
  } | null;
}

type Listener = (event: AcpEvent) => void;

class MockEngine implements Bridge {
  isDesktop = false;
  private data: AppData;
  private listeners = new Set<Listener>();
  private active = new Map<string, ActiveRun>();
  /** Tasks scheduled or waiting for a concurrency slot before their first live turn exists. */
  private pendingTasks = new Set<string>();
  private profileRunning = new Map<string, number>();
  private profileWaiters = new Map<string, Array<() => void>>();
  private pendingQueuedCancel = new Set<string>();

  constructor() {
    this.data = this.loadFromStorage();
  }

  private seed(): AppData {
    return createSeedData('浏览器预览 · localStorage');
  }

  private loadFromStorage(): AppData {
    try {
      const current = localStorage.getItem(STORAGE_KEY);
      const raw = current ?? localStorage.getItem(LEGACY_STORAGE_KEY);
      if (raw) {
        const parsed = JSON.parse(raw) as AppData;
        if (parsed && parsed.schemaVersion === 1 && Array.isArray(parsed.bots)) {
          const migrated = migratePreviewData(parsed);
          if (migrated || !current) {
            localStorage.removeItem(LEGACY_STORAGE_KEY);
            this.writeStorage(parsed);
          }
          return parsed;
        }
      }
    } catch {
      // corrupted storage — reseed
    }
    const seeded = this.seed();
    this.writeStorage(seeded);
    return seeded;
  }

  private writeStorage(data = this.data): void {
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(data));
    } catch {
      // Storage quota exceeded (e.g. large inline attachment) — keep in-memory data usable.
    }
  }

  private persist(): void {
    this.writeStorage();
  }

  private snapshot(): AppData {
    return structuredClone(this.data);
  }

  private emit(event: AcpEvent): void {
    for (const listener of this.listeners) {
      try {
        listener(event);
      } catch (error) {
        console.error('[mock-engine] listener failed', error);
      }
    }
  }

  subscribe(listener: Listener): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  private keyOf(target: AcpTarget): string {
    return `${target.kind}:${target.id}`;
  }

  private profileFor(id: string | undefined | null): AgentProfile {
    const found = this.data.profiles.find((p) => p.id === id && p.enabled);
    return (
      found ??
      this.data.profiles.find((p) => p.id === this.data.settings.defaultModelId && p.enabled) ??
      this.data.profiles.find((p) => p.enabled) ??
      this.data.profiles[0]
    );
  }

  private metaProfileId(target: AcpTarget): string | null {
    if (target.kind === 'conversation') {
      return this.data.conversations.find((c) => c.id === target.id)?.modelId ?? null;
    }
    if (target.kind === 'task') {
      return this.data.tasks.find((t) => t.id === target.id)?.modelId ?? null;
    }
    return null;
  }

  private metaFor(target: AcpTarget): SessionMeta | null {
    if (target.kind === 'conversation') {
      return this.data.conversations.find((c) => c.id === target.id)?.meta ?? null;
    }
    if (target.kind === 'bot_chat') {
      return this.data.botChats[target.id]?.meta ?? null;
    }
    return this.data.tasks.find((t) => t.id === target.id)?.meta ?? null;
  }

  private setMetaFor(target: AcpTarget, meta: SessionMeta): void {
    if (target.kind === 'conversation') {
      const conv = this.data.conversations.find((c) => c.id === target.id);
      if (conv) conv.meta = meta;
    } else if (target.kind === 'bot_chat') {
      const thread = this.ensureBotChat(target.id);
      thread.meta = meta;
      thread.updatedAt = nowIso();
    } else {
      const task = this.data.tasks.find((t) => t.id === target.id);
      if (task) task.meta = meta;
    }
  }

  private ensureBotChat(botId: string) {
    if (!this.data.botChats[botId]) {
      this.data.botChats[botId] = { messages: [], meta: null, updatedAt: nowIso() };
    }
    return this.data.botChats[botId];
  }

  /* ------------------------------- bootstrap ------------------------------- */

  async loadApp(): Promise<AppData> {
    const now = nowIso();
    let changed = false;
    for (const task of this.data.tasks) {
      const active = this.active.has(`task:${task.id}`) || this.pendingTasks.has(task.id);
      if (!active && (task.status === 'queued' || task.status === 'running' || task.status === 'waiting_approval')) {
        task.status = 'error';
        task.error = '执行被中断：应用在任务完成前被关闭。项目文件可能未发生改动，可以直接重新执行。';
        task.stopReason = 'error';
        task.pendingPermission = null;
        task.finishedAt = now;
        task.updatedAt = now;
        changed = true;
      }
    }
    if (changed) this.persist();
    return this.snapshot();
  }

  async resetDemo(): Promise<AppData> {
    for (const run of this.active.values()) this.cancelRun(run);
    this.active.clear();
    this.data = this.seed();
    this.persist();
    return this.snapshot();
  }

  /* --------------------------------- bots ---------------------------------- */

  async saveBot(bot: Bot): Promise<AppData> {
    const now = nowIso();
    if (!bot.name.trim()) throw new Error(t('error.botName'));
    if (!bot.projectPath.trim()) throw new Error(t('error.botProject'));
    const existing = this.data.bots.find((b) => b.id === bot.id);
    const next: Bot = {
      ...bot,
      name: bot.name.trim(),
      role: bot.role.trim(),
      projectPath: bot.projectPath.trim(),
      modelId: this.profileFor(bot.modelId).id,
      createdAt: existing?.createdAt ?? bot.createdAt ?? now,
      updatedAt: now,
    };
    if (existing) {
      this.data.bots = this.data.bots.map((b) => (b.id === next.id ? next : b));
    } else {
      this.data.bots.push(next);
    }
    this.ensureBotChat(next.id);
    this.persist();
    return this.snapshot();
  }

  async deleteBot(id: string): Promise<AppData> {
    for (const task of this.data.tasks.filter((t) => t.botId === id)) {
      this.cancelTarget({ kind: 'task', id: task.id });
    }
    this.cancelTarget({ kind: 'bot_chat', id });
    this.data.bots = this.data.bots.filter((b) => b.id !== id);
    this.data.tasks = this.data.tasks.filter((t) => t.botId !== id);
    delete this.data.botChats[id];
    this.persist();
    return this.snapshot();
  }

  async clearBotChat(botId: string): Promise<AppData> {
    this.cancelTarget({ kind: 'bot_chat', id: botId });
    await wait(20);
    this.data.botChats[botId] = { messages: [], meta: null, updatedAt: nowIso() };
    this.persist();
    return this.snapshot();
  }

  /* -------------------------------- profiles ------------------------------- */

  async saveProfile(profile: AgentProfile): Promise<AppData> {
    const now = nowIso();
    if (!profile.name.trim()) throw new Error(t('error.modelName'));
    if (!profile.command.trim()) throw new Error(t('error.agentCommand'));
    const existing = this.data.profiles.find((p) => p.id === profile.id);
    const command = profile.command.trim();
    const args = profile.args.map((a) => a.trim()).filter(Boolean);
    const actionChanged = !!existing && (existing.command !== command || existing.args.join('\n') !== args.join('\n'));
    const next: AgentProfile = {
      ...profile,
      name: profile.name.trim(),
      command,
      args,
      env: profile.env.filter((e) => e.key.trim()),
      proxy: profile.proxy?.trim() ?? '',
      maxConcurrent: profileMaxConcurrent(profile),
      cachedMeta: actionChanged ? null : (profile.cachedMeta ?? existing?.cachedMeta ?? null),
      cachedMetaUpdatedAt: actionChanged
        ? null
        : (profile.cachedMetaUpdatedAt ?? existing?.cachedMetaUpdatedAt ?? null),
      createdAt: existing?.createdAt ?? profile.createdAt ?? now,
      updatedAt: now,
    };
    if (existing) {
      this.data.profiles = this.data.profiles.map((p) => (p.id === next.id ? next : p));
      if (actionChanged) delete this.data.profileQuotas[next.id];
    } else {
      this.data.profiles.push(next);
    }
    this.persist();
    this.drainProfileQueue(next.id);
    return this.snapshot();
  }

  private async acquireProfileSlot(profileId: string): Promise<void> {
    const limit = profileMaxConcurrent(this.data.profiles.find((p) => p.id === profileId));
    const running = this.profileRunning.get(profileId) ?? 0;
    if (running < limit) {
      this.profileRunning.set(profileId, running + 1);
      return;
    }
    await new Promise<void>((resolve) => {
      const waiters = this.profileWaiters.get(profileId) ?? [];
      waiters.push(resolve);
      this.profileWaiters.set(profileId, waiters);
    });
  }

  private releaseProfileSlot(profileId: string): void {
    const running = Math.max(0, (this.profileRunning.get(profileId) ?? 1) - 1);
    this.profileRunning.set(profileId, running);
    this.drainProfileQueue(profileId);
  }

  private drainProfileQueue(profileId: string): void {
    const limit = profileMaxConcurrent(this.data.profiles.find((p) => p.id === profileId));
    let running = this.profileRunning.get(profileId) ?? 0;
    const waiters = this.profileWaiters.get(profileId) ?? [];
    while (running < limit && waiters.length > 0) {
      const wake = waiters.shift();
      if (!wake) break;
      running += 1;
      this.profileRunning.set(profileId, running);
      wake();
    }
    if (waiters.length > 0) this.profileWaiters.set(profileId, waiters);
    else this.profileWaiters.delete(profileId);
  }

  async deleteProfile(id: string): Promise<AppData> {
    if (this.data.profiles.length <= 1) throw new Error(t('error.lastModel'));
    this.data.profiles = this.data.profiles.filter((p) => p.id !== id);
    delete this.data.profileQuotas[id];
    const fallback = this.profileFor(this.data.settings.defaultModelId);
    this.data.bots = this.data.bots.map((b) => (b.modelId === id ? { ...b, modelId: fallback.id } : b));
    this.data.conversations = this.data.conversations.map((c) =>
      c.modelId === id ? { ...c, modelId: fallback.id } : c,
    );
    if (this.data.settings.defaultModelId === id) this.data.settings.defaultModelId = fallback.id;
    this.persist();
    return this.snapshot();
  }

  async testProfile(profile: AgentProfile): Promise<AgentTestResult> {
    await wait(650);
    if (!profile.command.trim()) {
      return {
        ok: false,
        durationMs: 12,
        error: t('error.emptyCommand'),
        stderrTail: null,
      };
    }
    return {
      ok: true,
      durationMs: 640,
      agentInfo: {
        name: profile.name,
        version: 'preview',
        title: profile.name,
      },
      protocolVersion: 1,
      capabilities: {
        loadSession: false,
        promptCapabilities: { image: true, embeddedContext: true },
        sessionCapabilities: {},
      },
      authMethods: [],
      error: null,
      stderrTail: null,
    };
  }

  async prepareProfile(profileId: string): Promise<AppData> {
    const profile = this.data.profiles.find((p) => p.id === profileId);
    if (!profile) throw new Error(t('error.noModel'));
    await wait(120);
    if (!metaHasModelChoices(profile.cachedMeta)) {
      profile.cachedMeta = {
        ...effectiveDemoMeta(profile.cachedMeta),
        agentName: profile.name,
        profileId: profile.id,
      };
    }
    profile.cachedMetaUpdatedAt = nowIso();
    this.persist();
    return this.snapshot();
  }

  async refreshProfileQuota(profileId: string): Promise<AppData> {
    const profile = this.data.profiles.find((p) => p.id === profileId);
    if (!profile) throw new Error(t('error.noModel'));
    await wait(180);
    const quota = demoQuotaFor(profileId);
    if (!quota) throw new Error(t('error.noQuota'));
    this.data.profileQuotas = { ...this.data.profileQuotas, [profileId]: quota };
    this.persist();
    return this.snapshot();
  }

  private metaForProfile(
    base: SessionMeta | null | undefined,
    profile: AgentProfile,
    overrides?: ConfigOverrides,
  ): SessionMeta {
    const baseMeta = base ?? profile.cachedMeta ?? effectiveDemoMeta(null);
    return {
      ...applyOverridesToMeta(baseMeta, overrides),
      agentName: profile.name,
      profileId: profile.id,
    };
  }

  /* -------------------------------- settings ------------------------------- */

  async saveSettings(settings: Settings): Promise<AppData> {
    this.data.settings = { ...this.data.settings, ...settings };
    this.persist();
    return this.snapshot();
  }

  /* ---------------------------------- chats -------------------------------- */

  async createConversation(profileId: string): Promise<{ data: AppData; id: string }> {
    const now = nowIso();
    const id = newId('conv');
    const conversation: Conversation = {
      id,
      title: '新对话',
      modelId: this.profileFor(profileId).id,
      cwd: null,
      messages: [],
      meta: null,
      createdAt: now,
      updatedAt: now,
    };
    this.data.conversations.unshift(conversation);
    this.persist();
    return { data: this.snapshot(), id };
  }

  async updateConversation(
    id: string,
    patch: { title?: string; modelId?: string; cwd?: string | null },
  ): Promise<AppData> {
    const conv = this.data.conversations.find((c) => c.id === id);
    if (conv) {
      if (patch.title !== undefined) conv.title = patch.title.trim() || '新对话';
      if (patch.modelId !== undefined) conv.modelId = this.profileFor(patch.modelId).id;
      if (patch.cwd !== undefined) conv.cwd = patch.cwd;
      conv.updatedAt = nowIso();
      this.persist();
    }
    return this.snapshot();
  }

  async deleteConversation(id: string): Promise<AppData> {
    this.cancelTarget({ kind: 'conversation', id });
    await wait(20);
    this.data.conversations = this.data.conversations.filter((c) => c.id !== id);
    this.persist();
    return this.snapshot();
  }

  async sendMessage(
    conversationId: string,
    profileId: string,
    text: string,
    attachments: Attachment[],
    configOverrides?: ConfigOverrides,
  ): Promise<AppData> {
    const conv = this.data.conversations.find((c) => c.id === conversationId);
    if (!conv) throw new Error(t('error.noChat'));
    if (!text.trim() && attachments.length === 0) throw new Error(t('error.noMessage'));
    const profile = this.profileFor(profileId);
    const now = nowIso();
    const userMessage: ChatMessage = {
      id: newId('msg'),
      role: 'user',
      content: text,
      attachments,
      createdAt: now,
    };
    conv.messages.push(userMessage);
    const baseMeta = (conv.modelId === profile.id ? conv.meta : null) ?? profile.cachedMeta;
    conv.modelId = profile.id;
    conv.meta = this.metaForProfile(baseMeta, profile, configOverrides);
    conv.updatedAt = now;
    if (!conv.title || conv.title === t('nav.newChat')) conv.title = makeTitle(text, t('chat.attachmentsTitle'));
    this.persist();
    const data = this.snapshot();
    const target: AcpTarget = { kind: 'conversation', id: conversationId };
    if (
      this.queueFollowupIfActive(target, {
        kind: 'conversation',
        text,
        attachments,
        modelId: profile.id,
        cwd: conv.cwd ?? undefined,
      })
    ) {
      return data;
    }
    setTimeout(() => {
      void this.runChatTurn(target, text, attachments, profile.id, conv.cwd ?? undefined);
    }, 15);
    return data;
  }

  async sendBotMessage(
    botId: string,
    text: string,
    attachments: Attachment[],
    profileId?: string,
    configOverrides?: ConfigOverrides,
  ): Promise<AppData> {
    const bot = this.data.bots.find((b) => b.id === botId);
    if (!bot) throw new Error(t('error.noBot'));
    if (!text.trim() && attachments.length === 0) throw new Error(t('error.noMessage'));
    const thread = this.ensureBotChat(botId);
    const now = nowIso();
    thread.messages.push({
      id: newId('msg'),
      role: 'user',
      content: text,
      attachments,
      createdAt: now,
    });
    const profile = this.profileFor(profileId ?? bot.modelId);
    const sameProfile = thread.meta?.profileId
      ? thread.meta.profileId === profile.id
      : thread.meta?.agentName === profile.name;
    const baseMeta = (sameProfile ? thread.meta : null) ?? profile.cachedMeta;
    thread.meta = this.metaForProfile(baseMeta, profile, configOverrides);
    thread.updatedAt = now;
    bot.updatedAt = now;
    this.persist();
    const data = this.snapshot();
    const target: AcpTarget = { kind: 'bot_chat', id: botId };
    if (
      this.queueFollowupIfActive(target, {
        kind: 'bot_chat',
        botId,
        text,
        attachments,
        modelId: profile.id,
      })
    ) {
      return data;
    }
    setTimeout(() => {
      void this.runBotChatTurn(target, botId, text, attachments, profile.id);
    }, 15);
    return data;
  }

  /* ---------------------------------- tasks -------------------------------- */

  private seededTaskMeta(
    profile: AgentProfile,
    overrides?: ConfigOverrides,
    base?: SessionMeta | null,
  ): SessionMeta {
    return this.metaForProfile(base ?? profile.cachedMeta, profile, overrides);
  }

  async createTask(input: CreateTaskInput): Promise<AppData> {
    const bot = this.data.bots.find((b) => b.id === input.botId);
    if (!bot) throw new Error(t('error.noBot'));
    if (!input.prompt.trim()) throw new Error(t('error.noTaskPrompt'));
    const profile = this.profileFor(input.modelId ?? bot.modelId);
    const now = nowIso();
    const prompt = input.prompt.trim();
    const attachments = input.attachments ?? [];
    const task: Task = {
      id: newId('task'),
      botId: bot.id,
      title: makeTitle(prompt, t('task.untitled')),
      prompt,
      messages: [{ id: newId('msg'), role: 'user', content: prompt, attachments, createdAt: now }],
      modelId: profile.id,
      status: 'queued',
      createdAt: now,
      updatedAt: now,
      startedAt: null,
      finishedAt: null,
      result: '',
      error: null,
      stopReason: null,
      durationMs: null,
      usage: null,
      steps: [],
      plan: [],
      pendingPermission: null,
      permissionHistory: [],
      subagents: [],
      attachments,
      meta: this.seededTaskMeta(profile, input.configOverrides),
      sessionId: null,
      agentName: null,
    };
    this.data.tasks.unshift(task);
    bot.updatedAt = now;
    this.persist();
    const data = this.snapshot();
    const taskId = task.id;
    const initialTitle = task.title;
    this.pendingTasks.add(taskId);
    setTimeout(() => void this.runTask(taskId), 15);
    // Simulate AI-generated task titles in the browser preview.
    setTimeout(() => {
      const live = this.data.tasks.find((t) => t.id === taskId);
      if (!live || live.title !== initialTitle) return;
      const title = mockGeneratedTitle(prompt);
      if (!title || title === initialTitle) return;
      live.title = title;
      live.updatedAt = nowIso();
      this.persist();
      const target: AcpTarget = { kind: 'task', id: taskId };
      this.emit({ target, type: 'task_title_updated', title });
    }, 650);
    return data;
  }

  async sendTaskMessage(
    taskId: string,
    text: string,
    attachments: Attachment[],
    profileId?: string,
    configOverrides?: ConfigOverrides,
  ): Promise<AppData> {
    const task = this.data.tasks.find((t) => t.id === taskId);
    if (!task) throw new Error(t('error.noTask'));
    if (!text.trim() && attachments.length === 0) throw new Error(t('error.noMessage'));
    const profile = this.profileFor(profileId ?? task.modelId);
    const baseMeta = (task.modelId === profile.id ? task.meta : null) ?? profile.cachedMeta;
    const now = nowIso();
    const target: AcpTarget = { kind: 'task', id: taskId };
    const activeRun = this.active.get(this.keyOf(target));
    const active = !!activeRun && !activeRun.cancelled;
    if (!active) {
      task.status = 'queued';
      task.result = '';
      task.error = null;
      task.stopReason = null;
      task.durationMs = null;
      task.usage = null;
      task.steps = [];
      task.plan = [];
      task.subagents = [];
      task.pendingPermission = null;
      task.permissionHistory = [];
      task.finishedAt = null;
      task.startedAt = null;
      task.agentName = null;
    }
    task.modelId = profile.id;
    task.meta = this.seededTaskMeta(profile, configOverrides, baseMeta);
    task.updatedAt = now;
    task.messages.push({
      id: newId('msg'),
      role: 'user',
      content: text,
      attachments,
      createdAt: now,
    });
    this.persist();
    const data = this.snapshot();
    if (active) {
      activeRun.followups.push({ kind: 'task', text, attachments });
      return data;
    }
    this.pendingTasks.add(taskId);
    setTimeout(() => void this.runTask(taskId), 15);
    return data;
  }

  async retryTask(taskId: string): Promise<AppData> {
    const task = this.data.tasks.find((t) => t.id === taskId);
    if (!task) throw new Error(t('error.noTask'));
    return this.sendTaskMessage(taskId, task.prompt, task.attachments ?? [], task.modelId);
  }

  async completeTask(taskId: string): Promise<AppData> {
    const task = this.data.tasks.find((t) => t.id === taskId);
    if (!task) throw new Error(t('error.noTask'));
    if (task.status === 'done') return this.snapshot();
    const wasReview = task.status === 'review';
    const now = nowIso();
    if (!task.result?.trim()) task.result = '已直接完成。';
    task.status = 'done';
    task.error = null;
    task.stopReason = 'manual';
    task.pendingPermission = null;
    task.finishedAt = now;
    task.updatedAt = now;
    for (const child of task.subagents ?? []) {
      if (child.status === 'running') {
        child.status = 'cancelled';
        child.updatedAt = now;
        const logs = child.logs ?? (child.logs = []);
        if (logs[logs.length - 1] !== '状态：已取消') logs.push('状态：已取消');
      }
    }
    // When the agent already produced a result, confirming review only marks the task done;
    // it must not duplicate the assistant deliverables in the conversation.
    if (!wasReview) {
      task.messages.push({
        id: newId('msg'),
        role: 'assistant',
        content: task.result,
        createdAt: now,
        status: 'done',
        stopReason: 'manual',
        subagents: task.subagents?.length ? task.subagents : undefined,
        agentName: task.agentName ?? undefined,
      });
    }
    const target: AcpTarget = { kind: 'task', id: taskId };
    const run = this.active.get(this.keyOf(target));
    if (run) {
      this.cancelRun(run);
      this.active.delete(run.key);
    }
    this.persist();
    return this.snapshot();
  }

  async deleteTask(taskId: string): Promise<AppData> {
    this.cancelTarget({ kind: 'task', id: taskId });
    await wait(15);
    this.data.tasks = this.data.tasks.filter((t) => t.id !== taskId);
    this.persist();
    return this.snapshot();
  }

  /* ------------------------------ session control --------------------------- */

  private cancelRun(run: ActiveRun): void {
    if (run.cancelled) return;
    run.cancelled = true;
    run.followups.length = 0;
    for (const wake of run.waiters) wake();
    run.waiters.clear();
    if (run.pendingPermission) {
      const pending = run.pendingPermission;
      run.pendingPermission = null;
      const decision: PermissionDecision = {
        requestId: pending.request.requestId,
        optionId: null,
        optionName: null,
        cancelled: true,
        decidedAt: nowIso(),
      };
      this.emit({
        target: run.target,
        type: 'permission_resolved',
        requestId: pending.request.requestId,
        cancelled: true,
      });
      pending.resolve(decision);
    }
  }

  async cancelTarget(target: AcpTarget): Promise<void> {
    const key = this.keyOf(target);
    const run = this.active.get(key);
    if (run) {
      this.cancelRun(run);
      return;
    }
    if (target.kind === 'task') {
      const task = this.data.tasks.find((t) => t.id === target.id);
      if (task) this.settleQueuedTaskCancel(task, target);
      return;
    }
    this.settleQueuedChatCancel(target);
  }

  private settleQueuedTaskCancel(task: Task, target: AcpTarget): void {
    if (task.status !== 'queued' || task.stopReason === 'manual' || task.stopReason === 'cancelled') return;
    const now = nowIso();
    task.status = 'cancelled';
    task.result = '';
    task.error = null;
    task.stopReason = 'cancelled';
    task.pendingPermission = null;
    task.finishedAt = now;
    task.updatedAt = now;
    for (const child of task.subagents ?? []) {
      if (child.status === 'running') {
        child.status = 'cancelled';
        child.updatedAt = now;
        const logs = child.logs ?? (child.logs = []);
        if (logs[logs.length - 1] !== '状态：已取消') logs.push('状态：已取消');
      }
    }
    task.messages.push({
      id: newId('msg'),
      role: 'assistant',
      content: '',
      createdAt: now,
      status: 'cancelled',
      stopReason: 'cancelled',
      subagents: task.subagents?.length ? task.subagents : undefined,
      agentName: task.agentName ?? undefined,
    });
    this.persist();
    this.emit({
      target,
      type: 'turn_finished',
      messageId: null,
      stopReason: 'cancelled',
      durationMs: 0,
      usage: null,
      error: null,
      cancelled: true,
    });
  }

  private settleQueuedChatCancel(target: AcpTarget): void {
    const key = this.keyOf(target);
    if (this.pendingQueuedCancel.has(key)) return;
    const now = nowIso();
    let queued = false;
    if (target.kind === 'conversation') {
      const conv = this.data.conversations.find((c) => c.id === target.id);
      const last = conv?.messages[conv.messages.length - 1];
      if (conv && last?.role === 'user') {
        const profile = this.profileFor(conv.modelId);
        conv.messages.push({
          id: newId('msg'),
          role: 'assistant',
          content: '',
          createdAt: now,
          status: 'cancelled',
          stopReason: 'cancelled',
          agentName: profile.name,
          agentId: profile.id,
        });
        conv.updatedAt = now;
        queued = true;
      }
    } else if (target.kind === 'bot_chat') {
      const thread = this.data.botChats[target.id];
      const last = thread?.messages[thread.messages.length - 1];
      if (thread && last?.role === 'user') {
        const bot = this.data.bots.find((b) => b.id === target.id);
        const profile = this.profileFor(bot?.modelId);
        thread.messages.push({
          id: newId('msg'),
          role: 'assistant',
          content: '',
          createdAt: now,
          status: 'cancelled',
          stopReason: 'cancelled',
          agentName: profile.name,
          agentId: profile.id,
        });
        thread.updatedAt = now;
        if (bot) bot.updatedAt = now;
        queued = true;
      }
    }
    if (!queued) return;
    this.pendingQueuedCancel.add(key);
    this.persist();
    this.emit({
      target,
      type: 'turn_finished',
      messageId: null,
      stopReason: 'cancelled',
      durationMs: 0,
      usage: null,
      error: null,
      cancelled: true,
    });
  }

  async answerPermission(target: AcpTarget, requestId: string, optionId: string | null): Promise<void> {
    const run = this.active.get(this.keyOf(target));
    if (!run?.pendingPermission || run.pendingPermission.request.requestId !== requestId) return;
    const pending = run.pendingPermission;
    run.pendingPermission = null;
    const option = pending.request.options.find((o) => o.optionId === optionId);
    const decision: PermissionDecision = optionId
      ? {
          requestId,
          optionId,
          optionName: option?.name ?? optionId,
          cancelled: false,
          decidedAt: nowIso(),
        }
      : {
          requestId,
          optionId: null,
          optionName: null,
          cancelled: true,
          decidedAt: nowIso(),
        };
    if (target.kind === 'task') {
      const task = this.data.tasks.find((t) => t.id === target.id);
      if (task) {
        task.pendingPermission = null;
        task.status = decision.cancelled ? task.status : 'running';
        task.updatedAt = nowIso();
        this.persist();
      }
    }
    this.emit({
      target,
      type: 'permission_resolved',
      requestId,
      optionId: decision.optionId,
      optionName: decision.optionName,
      cancelled: decision.cancelled,
    });
    pending.resolve(decision);
  }

  async setConfigOption(target: AcpTarget, configId: string, value: string | boolean): Promise<void> {
    const current = this.metaFor(target);
    const meta = effectiveDemoMeta(current);
    const targetProfileId = this.metaProfileId(target);
    if (targetProfileId) meta.profileId = targetProfileId;
    const options = (meta.configOptions ?? []).map((opt) =>
      opt.id === configId ? { ...opt, currentValue: value } : opt,
    );
    const configValues = { ...(meta.configValues ?? {}), [configId]: value };
    const next: SessionMeta = { ...meta, configOptions: options, configValues };
    this.setMetaFor(target, next);
    this.persist();
    this.emit({ target, type: 'config_update', meta: next });
  }

  async setSessionModel(target: AcpTarget, modelId: string): Promise<void> {
    await this.setConfigOption(target, 'model', modelId);
  }

  async setSessionMode(target: AcpTarget, modeId: string): Promise<void> {
    await this.setConfigOption(target, 'mode', modeId);
  }

  /* -------------------------------- run turns ------------------------------- */

  private makeHooks(run: ActiveRun, target: AcpTarget): MockTurnHooks {
    const sleep = (ms: number) =>
      new Promise<void>((resolve) => {
        if (run.cancelled) {
          resolve();
          return;
        }
        const timer = setTimeout(() => {
          run.waiters.delete(wake);
          resolve();
        }, ms);
        const wake = () => {
          clearTimeout(timer);
          resolve();
        };
        run.waiters.add(wake);
      });

    return {
      emit: (event) => {
        // Manual completion may end this run before its final response arrives.
        // Preserve the current child snapshot just as the desktop runtime does.
        if (event.type === 'subagents' && target.kind === 'task') {
          if (this.active.get(run.key) !== run) return;
          const task = this.data.tasks.find((t) => t.id === target.id);
          if (task) task.subagents = structuredClone(event.subagents);
        }
        this.emit(event);
      },
      isCancelled: () => run.cancelled,
      sleep,
      requestPermission: (toolCall: ToolCallPreview, options: PermissionOption[]) => {
        if (run.cancelled) {
          return Promise.resolve({
            requestId: newId('perm'),
            optionId: null,
            cancelled: true,
            decidedAt: nowIso(),
          });
        }
        // Tasks are execution-first: auto-approve writes/commands and record the decision in the
        // task conversation instead of interrupting the card with a confirmation prompt.
        if (target.kind === 'task') {
          const option =
            options.find(
              (o) =>
                o.kind === 'allow_always' ||
                ['allow_always', 'allow_session', 'acceptForSession'].includes(o.optionId),
            ) ??
            options.find((o) => o.kind === 'allow_once' || ['allow_once', 'accept'].includes(o.optionId)) ??
            options.find((o) => o.kind.startsWith('allow') || /allow|approve|accept/i.test(o.optionId));
          return Promise.resolve({
            requestId: newId('perm'),
            optionId: option?.optionId ?? null,
            optionName: option?.name ?? null,
            cancelled: !option,
            decidedAt: nowIso(),
          });
        }
        const request: PermissionRequestInfo = {
          requestId: newId('perm'),
          toolCall,
          options,
          createdAt: nowIso(),
        };
        this.emit({ target, type: 'permission_request', request });
        return new Promise<PermissionDecision>((resolve) => {
          run.pendingPermission = { request, resolve };
        });
      },
    };
  }

  private queueFollowupIfActive(target: AcpTarget, followup: QueuedFollowup): boolean {
    const run = this.active.get(this.keyOf(target));
    if (!run || run.cancelled) return false;
    run.followups.push(followup);
    return true;
  }

  private continueQueuedFollowup(run: ActiveRun): void {
    const next = run.followups.shift();
    if (!next) return;
    const target = run.target;
    setTimeout(() => {
      if (next.kind === 'conversation') {
        void this.runChatTurn(target, next.text, next.attachments, next.modelId, next.cwd);
      } else if (next.kind === 'bot_chat') {
        void this.runBotChatTurn(target, next.botId, next.text, next.attachments, next.modelId);
      } else {
        this.pendingTasks.add(target.id);
        void this.runTask(target.id, { text: next.text, attachments: next.attachments });
      }
    }, 25);
  }

  private beginRun(target: AcpTarget, profileName: string, meta: SessionMeta): ActiveRun {
    const key = this.keyOf(target);
    const messageId = newId('assistant');
    const run: ActiveRun = {
      key,
      target,
      messageId,
      cancelled: false,
      waiters: new Set(),
      followups: [],
      pendingPermission: null,
    };
    this.active.set(key, run);
    this.emit({
      target,
      type: 'turn_started',
      messageId,
      startedAt: nowIso(),
      agentName: profileName,
    });
    this.emit({ target, type: 'session_ready', meta });
    return run;
  }

  private async runTask(
    taskId: string,
    followup?: { text: string; attachments: Attachment[] },
  ): Promise<void> {
    const task = this.data.tasks.find((t) => t.id === taskId);
    if (!task || task.stopReason === 'manual') {
      this.pendingTasks.delete(taskId);
      return;
    }
    const bot = this.data.bots.find((b) => b.id === task.botId);
    const profile = this.profileFor(task.modelId);
    const target: AcpTarget = { kind: 'task', id: taskId };
    const lastUser = [...task.messages].reverse().find((m) => m.role === 'user');
    const turnPrompt = followup?.text ?? lastUser?.content ?? task.prompt;
    const turnAttachments = followup?.attachments ?? lastUser?.attachments ?? task.attachments ?? [];

    await this.acquireProfileSlot(profile.id);
    let run: ActiveRun | null = null;
    try {
      const liveTask = this.data.tasks.find((t) => t.id === taskId);
      if (!liveTask || liveTask.stopReason === 'manual' || liveTask.stopReason === 'cancelled') return;
      const meta = { ...effectiveDemoMeta(liveTask.meta), agentName: profile.name, profileId: profile.id };
      run = this.beginRun(target, profile.name, meta);
      liveTask.status = 'running';
      liveTask.result = '';
      liveTask.error = null;
      liveTask.stopReason = null;
      liveTask.durationMs = null;
      liveTask.usage = null;
      liveTask.steps = [];
      liveTask.plan = [];
      liveTask.subagents = [];
      liveTask.pendingPermission = null;
      liveTask.permissionHistory = [];
      liveTask.finishedAt = null;
      liveTask.startedAt = nowIso();
      liveTask.modelId = profile.id;
      liveTask.meta = meta;
      liveTask.agentName = profile.name;
      liveTask.updatedAt = liveTask.startedAt;
      this.persist();
      const result = await runMockTurn(
        {
          target,
          mode: 'task' as MockMode,
          profileName: profile.name,
          prompt: turnPrompt,
          projectPath: bot?.projectPath,
          botName: bot?.name,
          botRole: bot?.role,
          meta,
          attachmentNames: turnAttachments.map((a) => a.name),
        },
        this.makeHooks(run, target),
      );
      // The task may have been manually completed (and its active run detached) while this turn ran.
      if (this.active.get(run.key) !== run) return;
      const live = this.data.tasks.find((t) => t.id === taskId);
      if (live) {
        const latestMeta = { ...effectiveDemoMeta(live.meta), agentName: profile.name, profileId: profile.id };
        const cancelled = result.stopReason === 'cancelled';
        // Successful runs wait for the user to review the result before becoming done.
        live.status = cancelled ? 'cancelled' : 'review';
        live.result = result.text;
        live.error = null;
        live.stopReason = cancelled ? 'cancelled' : 'end_turn';
        live.durationMs = result.durationMs;
        live.usage = result.usage;
        live.steps = result.steps;
        live.plan = result.plan;
        live.subagents = result.subagents ?? [];
        live.permissionHistory = result.permissionHistory;
        live.pendingPermission = null;
        live.meta = latestMeta;
        live.finishedAt = nowIso();
        live.updatedAt = live.finishedAt;
        live.agentName = profile.name;
        live.sessionId ??= newId('preview');
        live.messages.push({
          id: newId('msg'),
          role: 'assistant',
          content: result.text,
          createdAt: live.finishedAt,
          reasoning: result.reasoning || undefined,
          steps: result.steps.length ? result.steps : undefined,
          plan: result.plan.length ? result.plan : undefined,
          permissionHistory: result.permissionHistory.length ? result.permissionHistory : undefined,
          subagents: result.subagents?.length ? result.subagents : undefined,
          status: cancelled ? 'cancelled' : 'done',
          stopReason: cancelled ? 'cancelled' : 'end_turn',
          durationMs: result.durationMs,
          usage: result.usage,
          agentName: profile.name,
          agentId: profile.id,
          modelName: result.modelName,
        });
        this.updateProfileCache(profile.id, latestMeta);
        this.persist();
        this.active.delete(run.key);
        this.emit({
          target,
          type: 'turn_finished',
          messageId: run.messageId,
          stopReason: live.stopReason ?? 'end_turn',
          durationMs: result.durationMs,
          usage: result.usage,
          error: null,
          cancelled,
        });
        this.continueQueuedFollowup(run);
      } else {
        this.active.delete(run.key);
      }
    } catch (error) {
      if (!run || this.active.get(run.key) !== run) return;
      const meta = { ...effectiveDemoMeta(profile.cachedMeta), agentName: profile.name, profileId: profile.id };
      await this.failTaskRun(taskId, target, run, meta, error);
    } finally {
      this.pendingTasks.delete(taskId);
      this.releaseProfileSlot(profile.id);
    }
  }

  private updateProfileCache(profileId: string, meta: SessionMeta): void {
    const profile = this.data.profiles.find((p) => p.id === profileId);
    if (profile) {
      profile.cachedMeta = { ...meta, agentName: profile.name, profileId: profile.id };
      profile.cachedMetaUpdatedAt = nowIso();
    }
  }

  private async failTaskRun(
    taskId: string,
    target: AcpTarget,
    run: ActiveRun,
    meta: SessionMeta,
    error: unknown,
  ): Promise<void> {
    const live = this.data.tasks.find((t) => t.id === taskId);
    const message = error instanceof Error ? error.message : String(error);
    const durationMs = 800;
    if (live && live.stopReason !== 'manual') {
      live.status = 'error';
      live.result = '';
      live.error = message;
      live.stopReason = 'error';
      live.pendingPermission = null;
      live.meta = meta;
      live.finishedAt = nowIso();
      live.updatedAt = live.finishedAt;
      live.durationMs = durationMs;
      for (const child of live.subagents ?? []) {
        if (child.status === 'running') {
          child.status = 'error';
          child.updatedAt = live.finishedAt;
          const logs = child.logs ?? (child.logs = []);
          if (logs[logs.length - 1] !== '状态：出错') logs.push('状态：出错');
        }
      }
      live.messages.push({
        id: newId('msg'),
        role: 'assistant',
        content: '',
        createdAt: live.finishedAt,
        status: 'error',
        error: message,
        stopReason: 'error',
        durationMs,
        subagents: live.subagents?.length ? live.subagents : undefined,
        agentName: live.agentName ?? undefined,
      });
      this.persist();
    }
    this.active.delete(run.key);
    this.emit({
      target,
      type: 'turn_finished',
      messageId: run.messageId,
      stopReason: 'error',
      durationMs,
      usage: null,
      error: message,
      cancelled: false,
    });
    this.continueQueuedFollowup(run);
  }

  private async runChatTurn(
    target: AcpTarget,
    text: string,
    attachments: Attachment[],
    modelId: string,
    cwd?: string,
  ): Promise<void> {
    const conv = this.data.conversations.find((c) => c.id === target.id);
    if (!conv) return;
    const profile = this.profileFor(modelId);
    await this.acquireProfileSlot(profile.id);
    const meta = { ...effectiveDemoMeta(conv.meta), agentName: profile.name, profileId: profile.id };
    const started = Date.now();
    let run: ActiveRun | null = null;
    try {
      if (this.pendingQueuedCancel.delete(this.keyOf(target))) return;
      if (!this.data.conversations.some((c) => c.id === target.id)) return;
      run = this.beginRun(target, profile.name, meta);
      const result = await runMockTurn(
        {
          target,
          mode: 'chat',
          profileName: profile.name,
          prompt: text,
          projectPath: cwd,
          meta,
          attachmentNames: attachments.map((a) => a.name),
        },
        this.makeHooks(run, target),
      );
      const live = this.data.conversations.find((c) => c.id === target.id);
      if (live) {
        const cancelled = result.stopReason === 'cancelled';
        const assistant: ChatMessage = {
          id: newId('msg'),
          role: 'assistant',
          content: result.text,
          createdAt: nowIso(),
          reasoning: result.reasoning || undefined,
          steps: result.steps.length ? result.steps : undefined,
          plan: result.plan.length ? result.plan : undefined,
          permissionHistory: result.permissionHistory.length ? result.permissionHistory : undefined,
          status: cancelled ? 'cancelled' : 'done',
          stopReason: cancelled ? 'cancelled' : 'end_turn',
          durationMs: result.durationMs || Date.now() - started,
          usage: result.usage,
          agentName: profile.name,
          agentId: profile.id,
          modelName: result.modelName,
        };
        live.messages.push(assistant);
        live.meta = { ...effectiveDemoMeta(live.meta), agentName: profile.name, profileId: profile.id };
        this.updateProfileCache(profile.id, live.meta);
        live.updatedAt = assistant.createdAt;
        this.persist();
        this.active.delete(run.key);
        this.emit({
          target,
          type: 'turn_finished',
          messageId: run.messageId,
          stopReason: assistant.stopReason ?? 'end_turn',
          durationMs: result.durationMs,
          usage: result.usage,
          error: null,
          cancelled,
        });
        this.continueQueuedFollowup(run);
      } else {
        this.active.delete(run.key);
      }
    } catch (error) {
      if (run) await this.failMessageRun(target, run, meta, profile, error);
    } finally {
      this.releaseProfileSlot(profile.id);
    }
  }

  private async runBotChatTurn(
    target: AcpTarget,
    botId: string,
    text: string,
    attachments: Attachment[],
    modelId: string,
  ): Promise<void> {
    const bot = this.data.bots.find((b) => b.id === botId);
    if (!bot) return;
    const thread = this.ensureBotChat(botId);
    const profile = this.profileFor(modelId);
    await this.acquireProfileSlot(profile.id);
    const meta = { ...effectiveDemoMeta(thread.meta), agentName: profile.name, profileId: profile.id };
    const started = Date.now();
    let run: ActiveRun | null = null;
    try {
      if (this.pendingQueuedCancel.delete(this.keyOf(target))) return;
      if (!this.data.bots.some((b) => b.id === botId)) return;
      run = this.beginRun(target, profile.name, meta);
      const result = await runMockTurn(
        {
          target,
          mode: 'bot_chat',
          profileName: profile.name,
          prompt: text,
          projectPath: bot.projectPath,
          botName: bot.name,
          botRole: bot.role,
          meta,
          attachmentNames: attachments.map((a) => a.name),
        },
        this.makeHooks(run, target),
      );
      const liveBot = this.data.bots.find((b) => b.id === botId);
      const liveThread = this.data.botChats[botId];
      if (liveBot && liveThread) {
        const cancelled = result.stopReason === 'cancelled';
        const assistant: ChatMessage = {
          id: newId('msg'),
          role: 'assistant',
          content: result.text,
          createdAt: nowIso(),
          reasoning: result.reasoning || undefined,
          steps: result.steps.length ? result.steps : undefined,
          plan: result.plan.length ? result.plan : undefined,
          permissionHistory: result.permissionHistory.length ? result.permissionHistory : undefined,
          status: cancelled ? 'cancelled' : 'done',
          stopReason: cancelled ? 'cancelled' : 'end_turn',
          durationMs: result.durationMs || Date.now() - started,
          usage: result.usage,
          agentName: profile.name,
          agentId: profile.id,
          modelName: result.modelName,
        };
        liveThread.messages.push(assistant);
        liveThread.meta = { ...effectiveDemoMeta(liveThread.meta), agentName: profile.name, profileId: profile.id };
        this.updateProfileCache(profile.id, liveThread.meta);
        liveThread.updatedAt = assistant.createdAt;
        liveBot.updatedAt = assistant.createdAt;
        this.persist();
        this.active.delete(run.key);
        this.emit({
          target,
          type: 'turn_finished',
          messageId: run.messageId,
          stopReason: assistant.stopReason ?? 'end_turn',
          durationMs: result.durationMs,
          usage: result.usage,
          error: null,
          cancelled,
        });
        this.continueQueuedFollowup(run);
      } else {
        this.active.delete(run.key);
      }
    } catch (error) {
      if (!run) return;
      const threadLive = this.data.bots.find((b) => b.id === botId);
      const message = error instanceof Error ? error.message : String(error);
      const liveThread = this.data.botChats[botId];
      if (threadLive && liveThread) {
        liveThread.messages.push({
          id: newId('msg'),
          role: 'assistant',
          content: '',
          createdAt: nowIso(),
          status: 'error',
          error: message,
          stopReason: 'error',
          durationMs: Date.now() - started,
          agentName: profile.name,
          agentId: profile.id,
        });
        liveThread.meta = meta;
        this.persist();
      }
      this.active.delete(run.key);
      this.emit({
        target,
        type: 'turn_finished',
        messageId: run.messageId,
        stopReason: 'error',
        durationMs: Date.now() - started,
        usage: null,
        error: message,
        cancelled: false,
      });
      this.continueQueuedFollowup(run);
    } finally {
      this.releaseProfileSlot(profile.id);
    }
  }

  private async failMessageRun(
    target: AcpTarget,
    run: ActiveRun,
    meta: SessionMeta,
    profile: AgentProfile,
    error: unknown,
  ): Promise<void> {
    const message = error instanceof Error ? error.message : String(error);
    if (target.kind === 'conversation') {
      const conv = this.data.conversations.find((c) => c.id === target.id);
      if (conv) {
        conv.messages.push({
          id: newId('msg'),
          role: 'assistant',
          content: '',
          createdAt: nowIso(),
          status: 'error',
          error: message,
          stopReason: 'error',
          agentName: profile.name,
          agentId: profile.id,
        });
        conv.meta = meta;
        conv.updatedAt = nowIso();
        this.persist();
      }
    }
    this.active.delete(run.key);
    this.emit({
      target,
      type: 'turn_finished',
      messageId: run.messageId,
      stopReason: 'error',
      durationMs: 800,
      usage: null,
      error: message,
      cancelled: false,
    });
    this.continueQueuedFollowup(run);
  }

  /* ------------------------------- attachments ------------------------------ */

  async pickFolder(): Promise<string | null> {
    return null;
  }

  async inspectProject(path: string): Promise<ProjectInfo> {
    const trimmed = path.trim();
    const name = projectNameFromPath(trimmed);
    const exists = trimmed.length > 1;
    return {
      path: trimmed,
      name,
      exists,
      isDir: exists,
      isGit: false,
      gitBranch: null,
      hasAgentsMd: false,
      agentsMdExcerpt: null,
      readmeExcerpt: null,
      fileCount: 0,
      topEntries: [],
    };
  }

  async pickAttachments(): Promise<Attachment[]> {
    if (typeof document === 'undefined') return [];
    return new Promise<Attachment[]>((resolve) => {
      const input = document.createElement('input');
      input.type = 'file';
      input.multiple = true;
      input.style.display = 'none';
      let settled = false;
      const finish = (files: Attachment[]) => {
        if (settled) return;
        settled = true;
        input.remove();
        resolve(files);
      };
      input.addEventListener('change', () => {
        const files = Array.from(input.files ?? []);
        if (files.length === 0) {
          finish([]);
          return;
        }
        void Promise.all(files.map((file) => this.prepareFile(file)))
          .then(finish)
          .catch(() => finish([]));
      });
      input.addEventListener('cancel', () => finish([]));
      document.body.appendChild(input);
      input.click();
    });
  }

  async prepareFile(file: File): Promise<Attachment> {
    const mime = file.type || 'application/octet-stream';
    const base = {
      id: newId('att'),
      name: file.name,
      mime,
      size: file.size,
    };
    if (mime.startsWith('image/')) {
      const dataUrl = await readAsDataUrl(file);
      return { ...base, kind: 'image', dataUrl };
    }
    const isText =
      mime.startsWith('text/') ||
      /\.(md|markdown|txt|json|ya?ml|toml|ts|tsx|js|jsx|css|html|xml|csv|log|sh|py|rs|go|java)$/i.test(
        file.name,
      );
    if (isText && file.size <= 512 * 1024) {
      const text = await file.text();
      return { ...base, kind: 'text', text };
    }
    return { ...base, kind: 'file' };
  }

  async openPath(_path: string): Promise<void> {
    // no-op in browser preview
  }

  async openUrl(url: string): Promise<void> {
    if (typeof window !== 'undefined') {
      window.open(url, '_blank', 'noopener,noreferrer');
    }
  }

  async readLocalImage(_path: string): Promise<string> {
    throw new Error(t('preview.noImage'));
  }
}

function mockGeneratedTitle(prompt: string): string {
  const cleaned = prompt.replace(/\s+/g, ' ').trim();
  const rules: Array<[RegExp, string]> = [
    [/登录页|按钮遮挡|遮挡/, '修复移动端登录页问题'],
    [/Safari|闪烁/i, '修复 Safari 导航闪烁'],
    [/Hero|首页/i, '重构首页 Hero 响应式布局'],
    [/竞品|差异化|机会/, '梳理 AI 笔记差异化机会'],
    [/访谈|痛点/, '整理用户访谈核心痛点'],
    [/标题|文案|发布/, '撰写新品发布主标题'],
    [/目录结构|入口文件/, '梳理项目结构与入口'],
  ];
  for (const [pattern, title] of rules) {
    if (pattern.test(cleaned)) return title;
  }
  const short = cleaned
    .replace(/^(请|帮我|麻烦)?\s*/, '')
    .slice(0, 18)
    .replace(/[，。,.!！?？；;：:、]+$/, '');
  return short || '未命名任务';
}

function readAsDataUrl(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(new Error(t('error.image')));
    reader.readAsDataURL(file);
  });
}

let engineSingleton: MockEngine | null = null;

export function getMockEngine(): MockEngine {
  if (!engineSingleton) engineSingleton = new MockEngine();
  return engineSingleton;
}

export type { MockEngine };
