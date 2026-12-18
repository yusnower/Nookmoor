#!/usr/bin/env node
/**
 * Nookmoor Demo Agent — a zero-dependency ACP (Agent Client Protocol) agent over stdio.
 *
 * It implements the baseline ACP surface Nookmoor relies on:
 *   initialize · session/new · session/prompt · session/cancel · session/update
 *   session/request_permission (agent → client) · session/set_config_option / set_model / set_mode
 *
 * The responses are deterministic and offline: useful for trying Nookmoor without any API keys,
 * for E2E tests, and as a readable reference implementation of the protocol.
 */
import readline from 'node:readline';
import { randomUUID } from 'node:crypto';
import path from 'node:path';

// Bound the test process even if the harness unwinds during the handshake,
// before the child has been registered as a live session.
if (process.env.NOOKMOOR_TEST_WATCHDOG === '1') {
  setTimeout(() => {
    console.error('ACP test fixture exceeded its 45-second lifetime');
    process.exit(1);
  }, 45_000).unref();
}

const PROTOCOL_VERSION = 1;

/** @type {Map<string, any>} */
const sessions = new Map();
/** @type {Map<string, {resolve: Function, reject: Function}>} */
const pendingOutgoing = new Map();
let outgoingSeq = 1;

/* ------------------------------- JSON-RPC I/O ------------------------------ */

function send(message) {
  process.stdout.write(`${JSON.stringify(message)}\n`);
}

function respond(id, result) {
  send({ jsonrpc: '2.0', id, result });
}

function respondError(id, code, message) {
  send({ jsonrpc: '2.0', id, error: { code, message } });
}

function notify(method, params) {
  send({ jsonrpc: '2.0', method, params });
}

function log(...args) {
  process.stderr.write(`[nookmoor-demo-agent] ${args.join(' ')}\n`);
}

function requestClient(method, params, abort) {
  return new Promise((resolve, reject) => {
    const id = `agent-${outgoingSeq++}`;
    pendingOutgoing.set(id, { resolve, reject });
    if (abort) {
      abort.pending.add(id);
      abort.cleanup.set(id, () => pendingOutgoing.delete(id));
    }
    send({ jsonrpc: '2.0', id, method, params });
  });
}

function settlePending(id, handler) {
  const pending = pendingOutgoing.get(id);
  if (!pending) return false;
  pendingOutgoing.delete(id);
  handler(pending);
  return true;
}

/* --------------------------------- config --------------------------------- */

function buildConfigOptions(session) {
  return [
    {
      id: 'model',
      name: '模型',
      description: '为本次会话选择演示模型',
      category: 'model',
      type: 'select',
      currentValue: session.config.model,
      options: [
        { value: 'demo-2.5', name: 'Nookmoor Demo 2.5', description: '均衡 · 适合大多数任务' },
        { value: 'demo-2.5-pro', name: 'Nookmoor Demo 2.5 Pro', description: '深度推理 · 更完整的分析' },
        { value: 'demo-mini', name: 'Nookmoor Demo Mini', description: '轻量快速 · 适合简单问答' },
      ],
    },
    {
      id: 'thought_level',
      name: '思考强度',
      category: 'thought_level',
      type: 'select',
      currentValue: session.config.thought_level,
      options: [
        { value: 'low', name: '低' },
        { value: 'medium', name: '中' },
        { value: 'high', name: '高' },
      ],
    },
    {
      id: 'mode',
      name: '工作模式',
      category: 'mode',
      type: 'select',
      currentValue: session.config.mode,
      options: [
        { value: 'balanced', name: '均衡' },
        { value: 'deep', name: '深度' },
        { value: 'fast', name: '快速' },
      ],
    },
  ];
}

function buildModels(session) {
  return {
    currentModelId: session.config.model,
    availableModels: [
      { modelId: 'demo-2.5', name: 'Nookmoor Demo 2.5', description: '均衡 · 适合大多数任务' },
      { modelId: 'demo-2.5-pro', name: 'Nookmoor Demo 2.5 Pro', description: '深度推理 · 更完整的分析' },
      { modelId: 'demo-mini', name: 'Nookmoor Demo Mini', description: '轻量快速 · 适合简单问答' },
    ],
  };
}

function buildModes(session) {
  return {
    currentModeId: session.config.mode,
    availableModes: [
      { id: 'balanced', name: '均衡', description: '在速度与完整度之间保持平衡' },
      { id: 'deep', name: '深度', description: '更充分地阅读项目资料并思考' },
      { id: 'fast', name: '快速', description: '减少等待，快速给出结果' },
    ],
  };
}

function buildQuota() {
  return {
    pools: [
      {
        poolId: 'demo-plan',
        label: 'Demo plan',
        state: 'available',
        meters: [
          {
            meterId: 'five_hour',
            label: '5-hour limit',
            usedPercent: 42,
            window: 'PT5H',
            resetsAt: new Date(Date.now() + 2 * 3600_000).toISOString(),
            status: 'ok',
          },
          {
            meterId: 'seven_day',
            label: 'Weekly limit',
            usedPercent: 68,
            window: 'P7D',
            resetsAt: new Date(Date.now() + 3 * 86_400_000).toISOString(),
            status: 'ok',
          },
        ],
      },
    ],
  };
}

function modelNameOf(session) {
  const options = buildConfigOptions(session);
  const modelOption = options.find((o) => o.id === 'model');
  return modelOption?.options.find((o) => o.value === modelOption.currentValue)?.name ?? 'Nookmoor Demo 2.5';
}

/* -------------------------------- cancelling -------------------------------- */

function cancelSession(session) {
  const abort = session.active;
  if (!abort) return;
  abort.cancelled = true;
  for (const wake of abort.wake) wake();
  abort.wake.clear();
  for (const id of [...abort.pending]) {
    settlePending(id, (pending) => pending.resolve({ outcome: { outcome: 'cancelled' } }));
  }
  abort.pending.clear();
}

function sleep(ms, abort) {
  if (abort.cancelled) return Promise.resolve();
  return new Promise((resolve) => {
    const timer = setTimeout(() => {
      abort.wake.delete(wake);
      resolve();
    }, ms);
    const wake = () => {
      clearTimeout(timer);
      resolve();
    };
    abort.wake.add(wake);
  });
}

/* ------------------------------ content helpers ----------------------------- */

function emitUpdate(session, update) {
  notify('session/update', { sessionId: session.id, update });
}

function emitChunk(session, channel, text) {
  emitUpdate(session, {
    sessionUpdate: channel,
    content: { type: 'text', text },
  });
}

function chunkText(text, size = 12) {
  const chunks = [];
  for (let i = 0; i < text.length; i += size) chunks.push(text.slice(i, i + size));
  return chunks;
}

async function streamText(session, abort, text, delay = 14) {
  for (const chunk of chunkText(text, 10)) {
    if (abort.cancelled) return;
    emitChunk(session, 'agent_message_chunk', chunk);
    await sleep(delay, abort);
  }
}

function truncate(value, max) {
  const clean = String(value ?? '').replace(/\s+/g, ' ').trim();
  return clean.length <= max ? clean : `${clean.slice(0, max).trimEnd()}…`;
}

function parseFrame(textBlocks) {
  const first = textBlocks[0] ?? '';
  if (!first.startsWith('[Nookmoor Bot 执行上下文]') || textBlocks.length < 2) {
    return {
      framed: false,
      userText: textBlocks[0] ?? '',
      botName: null,
      botRole: '',
      projectName: null,
      mode: 'chat',
    };
  }
  const botMatch = /^Bot：(.+?)（(.+?)）/m.exec(first);
  const botName = botMatch?.[1]?.trim() ?? null;
  const botRole = botMatch?.[2]?.trim() ?? '';
  const cwdLine = /^记忆目录：(.+?)（/m.exec(first)?.[1]?.trim() ?? '';
  const mode = /模式：任务卡片/.test(first) ? 'task' : 'bot_chat';
  return {
    framed: true,
    userText: textBlocks[textBlocks.length - 1] ?? '',
    botName,
    botRole,
    projectName: cwdLine ? path.basename(cwdLine) : null,
    mode,
  };
}

/* -------------------------------- scenarios -------------------------------- */

const GREETING_RE = /^(你好|您好|hi|hello|hey|嗨|在吗|早上好|晚上好)[!！。.\s]*$/i;
const WRITE_RE = /(修复|重构|实现|创建文件|写入|改一下|改成|替换|落地页|写一个组件|写个组件|加一个|加上|删除|重命名|优化.{0,6}(布局|样式|代码|性能)|bug|报错)/i;
const RESEARCH_RE = /(分析|梳理|研究|调研|对比|评估|判断|建议|方案|机会|竞品|访谈|痛点)/;
const WRITING_RE = /(标题|文案|slogan|口号|发布|周报|改写|润色|稿|推文|介绍语)/i;

function shouldWrite(frame, userText) {
  const text = userText.trim();
  if (GREETING_RE.test(text) || text.length <= 4) return false;
  if (!frame.framed) {
    return /(帮我|请|直接).{0,8}(写|改|做|实现|重构|修复|创建|生成).{0,12}(页面|组件|代码|文件|样式|函数|落地页|bug|问题)|落地页|修复.{0,8}(bug|问题|报错)/i.test(
      text,
    );
  }
  if (frame.mode === 'bot_chat') {
    const engineering = /前端|工程|代码|开发/.test(frame.botRole ?? '') || /Forge/i.test(frame.botName ?? '');
    return engineering && WRITE_RE.test(text) && !RESEARCH_RE.test(text);
  }
  if (frame.mode === 'task') {
    const engineering = /前端|工程|代码|开发/.test(frame.botRole ?? '') || /Forge/i.test(frame.botName ?? '');
    if (engineering) {
      if (RESEARCH_RE.test(text) && !/(修复|重构|实现|落地页|代码|组件|样式|页)/.test(text)) return false;
      return true;
    }
    return WRITE_RE.test(text) && !WRITING_RE.test(text);
  }
  return false;
}

function attachmentsNote(blocks) {
  const extra = blocks.filter((b) => b.type !== 'text').length;
  return extra > 0 ? `\n\n> 已结合 ${extra} 个附件内容。` : '';
}

function writeResult(userText, projectName, rejected, blocks) {
  if (rejected) {
    return [
      '### 任务结果',
      '',
      `我没有执行写入操作，**${projectName}** 中的文件保持原样。`,
      '',
      '### 当前进展',
      `- 已经定位到需要调整的位置：\`${projectName}/src/features/update.tsx\`。`,
      '- 变更方案与验证步骤已经准备好，只差文件写入授权。',
      '',
      '### 建议',
      '如果希望继续，可以在权限请求出现时选择「允许一次」重新执行。',
      attachmentsNote(blocks),
    ].join('\n');
  }
  return [
    `已完成任务：**${truncate(userText, 48)}**。`,
    '',
    '### 完成内容',
    `- 在 \`${projectName}/src/features/update.tsx\` 中完成核心改动，保持与现有结构和代码风格一致。`,
    '- 补充了边界状态处理，并为主流程添加了必要的注释说明。',
    '- 更新了相关的样式与类型定义，没有引入新的依赖。',
    '',
    '### 验证',
    '- 运行构建与类型检查，全部通过。',
    '- 检查关键交互路径，行为符合预期，未发现回归问题。',
    '',
    '### 说明',
    '- 本次变更范围控制在任务描述内，未改动无关文件。' + attachmentsNote(blocks),
  ].join('\n');
}

function researchResult(userText, projectName, blocks) {
  if (/访谈|痛点/.test(userText)) {
    return [
      '## 访谈痛点摘要',
      '',
      '综合项目里的访谈记录，出现频次最高的三个问题：',
      '',
      '1. **资料收进来之后「沉底」**（5/6）—— 收藏很快，真正写作时却找不到当时的上下文。',
      '2. **AI 总结缺少出处**（4/6）—— 用户需要能回到原始记录验证结论。',
      '3. **从笔记到交付物断层**（4/6）—— 周报、方案仍然靠手动复制粘贴。',
      '',
      '**优先级建议**：先解决「可追溯」，它同时影响信任与复用率；「自动成稿」可以作为第二步。' +
        attachmentsNote(blocks),
    ].join('\n');
  }
  if (/竞品|机会|切入|差异化/.test(userText)) {
    return [
      '## 结论',
      '',
      '与其在「全能 AI 笔记」上正面竞争，更适合从 **研究型用户的第二大脑** 切入，把「收集 → 提炼 → 产出」做顺。',
      '',
      '### 三个机会点',
      '| 机会 | 依据 | 优先级 |',
      '| --- | --- | --- |',
      '| **本地优先的项目记忆** | 7/9 受访者担心资料被锁定 | P0 |',
      '| **带来源引用的结论卡片** | 用户不信任没有出处的总结 | P0 |',
      '| **从笔记直接生成交付物** | 把笔记变成汇报最耗时 | P1 |',
      '',
      '### 下一步',
      '1. 两周内验证「只读项目记忆 + 带引用的结论卡片」原型。',
      '2. 在下一轮访谈中测试一键导出周报的付费意愿。',
      '3. 暂缓通用写作功能，避免与现有产品同质化。' + attachmentsNote(blocks),
    ].join('\n');
  }
  if (/标题|文案|发布|品牌|推文/.test(userText)) {
    return [
      '### 三版主标题',
      '',
      '**01 · 强调秩序**',
      '> 让纷乱的项目，重新各归其位。',
      '',
      '**02 · 强调掌控感**',
      '> 复杂没有消失，只是终于看得清了。',
      '',
      '**03 · 强调节奏**',
      '> 少一点追问，多一点进展。',
      '',
      '### 建议',
      '- 发布会主视觉选 **01**，与品牌一贯的克制语气最一致。',
      '- 信息流投放选 **03**，更口语，停顿感更强。' + attachmentsNote(blocks),
    ].join('\n');
  }
  return [
    '## 结果摘要',
    '',
    `围绕「${truncate(userText, 46)}」，我结合 \`${projectName}\` 里的资料整理出以下结论：`,
    '',
    '### 关键发现',
    '- **需求是真实的，但优先级需要收敛**：先解决最影响交付链路的那一个环节，比同时铺开更有效。',
    '- **现有资料支持小步验证**：可以先做一个范围可控的原型或实验，再决定是否扩大投入。',
    '- **主要风险在假设未被验证**：把关键假设写成可证伪的实验，比继续补充方案更有价值。',
    '',
    '### 建议的下一步',
    '1. 明确这次要验证的唯一核心指标，并约定观察周期。',
    '2. 用最小改动完成第一轮验证，记录真实反馈。',
    '3. 根据结果决定继续加码、调整方向或停止。' + attachmentsNote(blocks),
  ].join('\n');
}

function botChatAnswer(frame, userText, projectName, blocks) {
  if (/假设|最值得|优先验证/.test(userText)) {
    return [
      '结合项目里的访谈记录，我认为最值得先验证的是这个假设：',
      '',
      '> **如果 AI 给出的每条结论都能一键回到原始资料，用户会愿意把真实项目放进本地工作区。**',
      '',
      '它同时对应两个最强信号：**对资料锁定的顾虑（7/9）** 与 **对无出处总结的不信任（6/9）**，并且可以用一个两周内的小原型验证。',
      '',
      '**建议的验证方式**：给 5 位受访者一个带引用的结论卡片原型，观察他们是否会在下一次真实写作任务中主动打开来源。' +
        attachmentsNote(blocks),
    ].join('\n');
  }
  if (/结构|目录|项目/.test(userText)) {
    return [
      `\`${projectName}\` 目前是一个典型的「资料 + 产出」双区结构：`,
      '',
      '- `README.md`：项目目标与当前阶段。',
      '- `AGENTS.md`：协作规范与输出偏好。',
      '- `research/`：原始资料、访谈与竞品笔记。',
      '- `drafts/`：正在推进的方案与草稿。',
      '',
      '如果你接下来要查资料或做判断，我会优先从 `research/` 里找依据，再回到 `README.md` 对齐当前目标。' +
        attachmentsNote(blocks),
    ].join('\n');
  }
  if (/值得|需求|判断|要不要/.test(userText)) {
    return [
      '我的判断是：**值得做小范围验证，但还不适合直接投入完整开发**。',
      '',
      '### 判断依据',
      '- 这个问题在访谈中被反复提到，说明痛点真实存在。',
      '- 但目前还缺少「用户愿意为它改变现有工作流」的证据。',
      '- 最小验证成本可控，可以先做一个只覆盖核心链路的原型。',
      '',
      '### 我会怎么验证',
      '1. 找 3–5 位目标用户做一次真实任务测试，而不是只听意见。',
      '2. 观察他们是否在没有提示的情况下主动使用。',
      '3. 设定明确的继续/停止标准，再决定下一步。' + attachmentsNote(blocks),
    ].join('\n');
  }
  const botName = frame.botName ?? 'Bot';
  return [
    `作为 ${botName}，我会先把这个问题放回 \`${projectName}\` 的上下文里看。`,
    '',
    `- **从项目目标看**：「${truncate(userText, 42)}」与当前阶段最相关的部分，是先确认它是否能直接推动下一步决策。`,
    '- **从已有资料看**：可以先翻一遍 `research/` 与 `AGENTS.md`，确认我们过去对类似问题做过哪些判断。',
    '- **从执行角度看**：如果它需要改动文件或产出完整交付物，建议切到 **任务面板** 派发成任务卡片，我会按规范执行并只把结果带回来。',
    '',
    '需要的话，告诉我你更关心「查资料」「做判断」还是「直接产出」，我可以继续展开。' + attachmentsNote(blocks),
  ].join('\n');
}

function chatAnswer(userText, blocks) {
  if (/tauri|electron/i.test(userText)) {
    return [
      '按桌面 Agent 工作台的场景，**优先推荐 Tauri 2**：',
      '',
      '### 为什么',
      '- **体积与内存更轻**：使用系统 WebView，安装包通常 10–25 MB；Electron 通常 90 MB 起步。',
      '- **本地进程管理很顺**：Rust 侧用 `tokio::process` 管理 ACP 子进程与 JSON-RPC 流，边界清晰。',
      '- **前端体验不打折**：仍然是 React + Vite，组件生态可以完整复用。',
      '',
      '### 需要注意',
      '- macOS / Windows 的 WebView 存在差异，涉及复杂 CSS 时要把兼容性纳入回归。',
      '- 如果团队完全没有 Rust 经验，且强依赖 Chromium 独有行为，Electron 仍是更稳的选择。',
      '',
      '> 一句话：你的诉求（小体积、低内存、本地 CLI 进程）几乎正好落在 Tauri 2 的甜点区。' +
        attachmentsNote(blocks),
    ].join('\n');
  }
  if (/周报|改写|润色/.test(userText)) {
    return [
      '**改写版**',
      '',
      '> 本周完成首页改版：与设计对齐 3 轮方案后完成开发并上线；同时修复 2 个线上问题。',
      '',
      '如果希望更强调结果与影响，可以用这一版：',
      '',
      '> 主导首页改版上线（3 轮方案对齐），并清理 2 个线上问题，页面体验与稳定性同步提升。' +
        attachmentsNote(blocks),
    ].join('\n');
  }
  if (/报错|错误|exception|error/i.test(userText)) {
    return [
      '这类报错可以先按三步定位：',
      '',
      '1. **确认触发边界**：是稳定复现，还是只在特定输入/环境下出现？',
      '2. **找到第一现场**：看错误栈里第一个属于业务代码的帧，而不是最外层框架包装。',
      '3. **最小化复现**：把输入缩到最小，再对照最近改动定位引入点。',
      '',
      '如果方便，把完整错误栈或相关代码贴进来（也可以作为附件添加），我可以直接帮你判断根因。' +
        attachmentsNote(blocks),
    ].join('\n');
  }
  return [
    `关于「${truncate(userText, 40)}」，可以先抓住这三个要点：`,
    '',
    '1. **先定义清楚目标**：你希望最终拿到的是一个判断、一份方案，还是一份可以直接使用的成稿？目标不同，组织方式也不同。',
    '2. **收敛到关键变量**：把影响因素按「影响大小 × 不确定性」排序，优先处理最重要且最不确定的那一项。',
    '3. **给出可执行的下一步**：把结论落到 1–2 个马上能做的动作上，并为它设定一个可观察的结果。',
    '',
    '如果你愿意补充一些背景或约束（比如时间、对象、已有资料），我可以把上面的框架直接应用到你的具体场景里。' +
      attachmentsNote(blocks),
  ].join('\n');
}

/* ---------------------------------- turn ----------------------------------- */

async function handlePrompt(id, params) {
  const session = sessions.get(params.sessionId);
  if (!session) {
    respondError(id, -32602, `Unknown session: ${params.sessionId}`);
    return;
  }
  if (session.active) {
    respondError(id, -32600, 'This demo agent handles one prompt at a time per session.');
    return;
  }

  const abort = {
    cancelled: false,
    pending: new Set(),
    cleanup: new Map(),
    wake: new Set(),
  };
  session.active = abort;
  const startedAt = Date.now();
  notify('quota/status_update', buildQuota());
  const blocks = Array.isArray(params.prompt) ? params.prompt : [];
  const textBlocks = blocks.filter((b) => b.type === 'text' && typeof b.text === 'string').map((b) => b.text);
  const frame = parseFrame(textBlocks);
  const projectName = frame.projectName || path.basename(session.cwd || 'project');
  const userText = frame.userText;
  const fast = session.config.model === 'demo-mini' || session.config.mode === 'fast';

  if (userText.trimStart().startsWith('[Nookmoor 生成标题]')) {
    const lowered = userText.toLowerCase();
    const title =
      /移动端|按钮遮挡|登录页/.test(userText) || lowered.includes('login')
        ? '修复移动端登录页问题'
        : /safari|闪烁/.test(userText)
          ? '修复 Safari 导航闪烁'
          : '梳理项目资料要点';
    await sleep(20, abort);
    await streamText(session, abort, title, 2);
    respond(id, { stopReason: abort.cancelled ? 'cancelled' : 'end_turn' });
    return;
  }

  const tools = [];
  const upsertTool = (tool) => {
    const index = tools.findIndex((t) => t.toolCallId === tool.toolCallId);
    if (index === -1) {
      tools.push(tool);
      emitUpdate(session, { sessionUpdate: 'tool_call', ...tool });
    } else {
      tools[index] = { ...tools[index], ...tool };
      emitUpdate(session, { sessionUpdate: 'tool_call_update', ...tool });
    }
  };

  const emitPlan = async (entries) => {
    emitUpdate(session, { sessionUpdate: 'plan', entries });
    await sleep(40, abort);
  };

  try {
    await sleep(110, abort);
    if (abort.cancelled) {
      respond(id, { stopReason: 'cancelled' });
      return;
    }

    const greeting = GREETING_RE.test(userText.trim()) || (frame.mode === 'chat' && userText.trim().length <= 5);
    const write = shouldWrite(frame, userText);
    const modelName = modelNameOf(session);

    if (greeting) {
      const text = frame.framed
        ? `你好，我是 **${frame.botName ?? 'Nookmoor Demo Agent'}**。我以本地项目 \`${projectName}\` 作为记忆，可以帮你查资料、做判断，或者把任务交给任务面板执行。`
        : `你好，我是 **${modelName}**。今天想一起处理什么？可以直接提问、添加附件，或者在下方切换模型/代理。`;
      await streamText(session, abort, text, 12);
      respond(id, {
        stopReason: abort.cancelled ? 'cancelled' : 'end_turn',
        usage: { inputTokens: 160, outputTokens: 60, totalTokens: 220 },
      });
      return;
    }

    // Reasoning stream
    const reasoning = write
      ? `先确认 ${projectName} 的规范与现有实现，再按“定位 → 改动 → 验证”的顺序推进。涉及写入的操作需要先获得授权。`
      : `先回到 ${projectName} 的资料里确认事实，再把用户目标压缩成几条可以直接行动的结论，避免泛泛而谈。`;
    for (const chunk of chunkText(reasoning, 14)) {
      if (abort.cancelled) break;
      emitChunk(session, 'agent_thought_chunk', chunk);
      await sleep(fast ? 6 : 12, abort);
    }
    if (abort.cancelled) {
      respond(id, { stopReason: 'cancelled' });
      return;
    }

    const isTask = frame.mode === 'task';
    const demoSubagents = isTask && process.env.NOOKMOOR_DEMO_SUBAGENTS === '1';
    if (isTask) {
      await emitPlan([
        { content: '确认项目规范与目标范围', priority: 'high', status: 'in_progress' },
        { content: write ? '定位需要改动的文件' : '检索项目资料与事实依据', priority: 'high', status: 'pending' },
        { content: write ? '实施改动并自检' : '归纳关键发现与结论', priority: 'medium', status: 'pending' },
        { content: write ? '验证结果并整理交付' : '整理可执行的建议', priority: 'high', status: 'pending' },
      ]);
    }
    if (demoSubagents) {
      // Legacy Codex v1 child session notifications.
      emitUpdate(session, {
        sessionUpdate: 'subagent_spawned',
        subagentSessionId: 'child_1',
        name: '代码检索',
        task: '定位登录页实现',
      });
      emitUpdate(session, {
        sessionUpdate: 'subagent_spawned',
        subagentSessionId: 'child_2',
        name: '测试验证',
        task: '检查移动端断点',
      });
      notify('session/update', {
        sessionId: 'child_1',
        update: {
          sessionUpdate: 'tool_call',
          toolCallId: 'child_tool_1',
          title: '读取 Login.tsx',
          status: 'in_progress',
        },
      });
      notify('session/update', {
        sessionId: 'child_2',
        update: {
          sessionUpdate: 'agent_message_chunk',
          content: { type: 'text', text: '正在检查 390px 视口' },
        },
      });
      // Codex ACP v2 subagent_update shape.
      emitUpdate(session, {
        sessionUpdate: 'subagent_update',
        sessionId: 'child_v2',
        title: '实现改动',
        description: '重构响应式布局',
        state: { state: 'running' },
      });
      notify('session/update', {
        sessionId: 'child_v2',
        update: {
          sessionUpdate: 'tool_call',
          toolCallId: 'child_tool_v2',
          title: '编辑 Hero.tsx',
          status: 'in_progress',
        },
      });
      // OpenCode custom child update extension.
      notify('opencode/session/child_update', {
        rootSessionId: session.id,
        childSessionId: 'child_3',
        parentSessionId: session.id,
        depth: 1,
        title: '样式梳理',
        type: 'status',
        status: 'running',
      });
      notify('opencode/session/child_update', {
        rootSessionId: session.id,
        childSessionId: 'child_3',
        parentSessionId: session.id,
        depth: 1,
        title: '样式梳理',
        type: 'update',
        update: {
          sessionUpdate: 'tool_call',
          toolCallId: 'child_tool_3',
          title: '扫描样式文件',
        },
      });
    }

    const stepDelay = fast ? 140 : 240;
    const toolBase = `demo_${Date.now().toString(36)}`;

    // Step 1 — read project memory
    upsertTool({
      toolCallId: `${toolBase}_1`,
      title: '读取 AGENTS.md 与项目结构',
      kind: 'read',
      status: 'in_progress',
      locations: [{ path: `${projectName}/AGENTS.md` }],
    });
    await sleep(stepDelay, abort);
    if (abort.cancelled) {
      respond(id, { stopReason: 'cancelled' });
      return;
    }
    upsertTool({
      toolCallId: `${toolBase}_1`,
      title: '读取 AGENTS.md 与项目结构',
      kind: 'read',
      status: 'completed',
      locations: [{ path: `${projectName}/AGENTS.md` }, { path: `${projectName}/README.md` }],
      rawOutput: '已确认协作规范与当前项目目标',
    });

    if (isTask) {
      await emitPlan([
        { content: '确认项目规范与目标范围', priority: 'high', status: 'completed' },
        { content: write ? '定位需要改动的文件' : '检索项目资料与事实依据', priority: 'high', status: 'in_progress' },
        { content: write ? '实施改动并自检' : '归纳关键发现与结论', priority: 'medium', status: 'pending' },
        { content: write ? '验证结果并整理交付' : '整理可执行的建议', priority: 'high', status: 'pending' },
      ]);
    }

    // Step 2 — search memory
    upsertTool({
      toolCallId: `${toolBase}_2`,
      title: write ? '定位相关实现与依赖' : '检索项目记忆与相关资料',
      kind: 'search',
      status: 'in_progress',
      rawInput: { query: truncate(userText, 32) },
    });
    await sleep(stepDelay, abort);
    if (abort.cancelled) {
      respond(id, { stopReason: 'cancelled' });
      return;
    }
    upsertTool({
      toolCallId: `${toolBase}_2`,
      title: write ? '定位相关实现与依赖' : '检索项目记忆与相关资料',
      kind: 'search',
      status: 'completed',
      rawInput: { query: truncate(userText, 32) },
      rawOutput: write
        ? '找到 2 个相关文件，现有结构与规范一致'
        : '命中 4 条相关记录，其中 2 条来自最近的访谈与竞品笔记',
    });

    let finalText;
    let rejected = false;

    if (write) {
      if (isTask) {
        await emitPlan([
          { content: '确认项目规范与目标范围', priority: 'high', status: 'completed' },
          { content: '定位需要改动的文件', priority: 'high', status: 'completed' },
          { content: '实施改动并自检', priority: 'medium', status: 'in_progress' },
          { content: '验证结果并整理交付', priority: 'high', status: 'pending' },
        ]);
      }
      const tool3 = `${toolBase}_3`;
      const targetPath = `${projectName}/src/features/update.tsx`;
      const permissionToolCall = {
        toolCallId: tool3,
        title: `修改 ${targetPath}`,
        kind: 'edit',
        status: 'pending',
        locations: [{ path: targetPath }],
        rawInput: { path: targetPath, summary: truncate(userText, 80) },
      };
      upsertTool(permissionToolCall);

      let permissionResult;
      try {
        permissionResult = await requestClient(
          'session/request_permission',
          {
            sessionId: session.id,
            toolCall: permissionToolCall,
            options: [
              { optionId: 'allow_once', name: '允许一次', kind: 'allow_once' },
              { optionId: 'allow_always', name: '本次会话内允许', kind: 'allow_always' },
              { optionId: 'reject_once', name: '拒绝', kind: 'reject_once' },
            ],
          },
          abort,
        );
      } catch (error) {
        log('permission request failed', String(error?.message ?? error));
        permissionResult = { outcome: { outcome: 'cancelled' } };
      }

      if (abort.cancelled || permissionResult?.outcome?.outcome === 'cancelled') {
        respond(id, { stopReason: 'cancelled' });
        return;
      }
      const optionId = String(permissionResult?.outcome?.optionId ?? 'reject_once');
      rejected = /reject|deny/i.test(optionId);

      await sleep(fast ? 120 : 220, abort);
      if (abort.cancelled) {
        respond(id, { stopReason: 'cancelled' });
        return;
      }
      upsertTool({
        toolCallId: tool3,
        title: permissionToolCall.title,
        status: rejected ? 'failed' : 'completed',
        rawOutput: rejected ? '未获得写入授权，已跳过改动' : '已写入变更并通过局部自检',
      });

      if (!rejected) {
        const tool4 = `${toolBase}_4`;
        if (isTask) {
          await emitPlan([
            { content: '确认项目规范与目标范围', priority: 'high', status: 'completed' },
            { content: '定位需要改动的文件', priority: 'high', status: 'completed' },
            { content: '实施改动并自检', priority: 'medium', status: 'completed' },
            { content: '验证结果并整理交付', priority: 'high', status: 'in_progress' },
          ]);
        }
        upsertTool({
          toolCallId: tool4,
          title: '运行构建与类型检查',
          kind: 'execute',
          status: 'in_progress',
          rawInput: { command: 'pnpm build' },
        });
        await sleep(stepDelay, abort);
        if (abort.cancelled) {
          respond(id, { stopReason: 'cancelled' });
          return;
        }
        upsertTool({
          toolCallId: tool4,
          title: '运行构建与类型检查',
          kind: 'execute',
          status: 'completed',
          rawInput: { command: 'pnpm build' },
          rawOutput: 'typecheck ✓  build ✓  0 errors',
        });
      }

      if (isTask) {
        await emitPlan([
          { content: '确认项目规范与目标范围', priority: 'high', status: 'completed' },
          { content: '定位需要改动的文件', priority: 'high', status: 'completed' },
          { content: '实施改动并自检', priority: 'medium', status: 'completed' },
          { content: '验证结果并整理交付', priority: 'high', status: rejected ? 'pending' : 'completed' },
        ]);
      }
      finalText = writeResult(userText, projectName, rejected, blocks);
    } else {
      const tool3 = `${toolBase}_3`;
      upsertTool({ toolCallId: tool3, title: '阅读相关资料并归纳要点', kind: 'read', status: 'in_progress' });
      await sleep(stepDelay, abort);
      if (abort.cancelled) {
        respond(id, { stopReason: 'cancelled' });
        return;
      }
      upsertTool({
        toolCallId: tool3,
        title: '阅读相关资料并归纳要点',
        kind: 'read',
        status: 'completed',
        rawOutput: '提炼出 3 条与当前目标最相关的结论',
      });
      if (isTask) {
        await emitPlan([
          { content: '确认项目规范与目标范围', priority: 'high', status: 'completed' },
          { content: '检索项目资料与事实依据', priority: 'high', status: 'completed' },
          { content: '归纳关键发现与结论', priority: 'medium', status: 'in_progress' },
          { content: '整理可执行的建议', priority: 'high', status: 'pending' },
        ]);
        await sleep(110, abort);
        await emitPlan([
          { content: '确认项目规范与目标范围', priority: 'high', status: 'completed' },
          { content: '检索项目资料与事实依据', priority: 'high', status: 'completed' },
          { content: '归纳关键发现与结论', priority: 'medium', status: 'completed' },
          { content: '整理可执行的建议', priority: 'high', status: 'completed' },
        ]);
      }
      if (isTask) finalText = researchResult(userText, projectName, blocks);
      else if (frame.mode === 'bot_chat') finalText = botChatAnswer(frame, userText, projectName, blocks);
      else finalText = chatAnswer(userText, blocks);
    }

    if (abort.cancelled) {
      respond(id, { stopReason: 'cancelled' });
      return;
    }
    if (demoSubagents) {
      notify('opencode/session/child_update', {
        rootSessionId: session.id,
        childSessionId: 'child_3',
        parentSessionId: session.id,
        depth: 1,
        title: '样式梳理',
        type: 'status',
        status: 'completed',
      });
      notify('session/update', {
        sessionId: 'child_1',
        update: {
          sessionUpdate: 'tool_call_update',
          toolCallId: 'child_tool_1',
          title: '读取 Login.tsx',
          status: 'completed',
        },
      });
      emitUpdate(session, { sessionUpdate: 'subagent_state_update', subagentSessionId: 'child_1', state: 'completed' });
      emitUpdate(session, { sessionUpdate: 'subagent_state_update', subagentSessionId: 'child_2', state: 'completed' });
      emitUpdate(session, {
        sessionUpdate: 'subagent_update',
        sessionId: 'child_v2',
        title: '实现改动',
        description: '重构响应式布局',
        state: { state: 'completed' },
      });
    }
    await streamText(session, abort, finalText, fast ? 7 : 12);
    const durationMs = Date.now() - startedAt;
    const inputTokens = 2400 + Math.min(9000, userText.length * 18);
    const outputTokens = Math.max(180, Math.round(finalText.length * 0.72));
    respond(id, {
      stopReason: abort.cancelled ? 'cancelled' : 'end_turn',
      usage: {
        inputTokens,
        outputTokens,
        totalTokens: inputTokens + outputTokens,
      },
      _meta: { durationMs },
    });
  } catch (error) {
    log('prompt failed', String(error?.stack ?? error));
    if (abort.cancelled) respond(id, { stopReason: 'cancelled' });
    else respondError(id, -32603, String(error?.message ?? error));
  } finally {
    session.active = null;
    abort.cleanup.clear();
  }
}

/* ------------------------------- RPC dispatch ------------------------------- */

async function handleRequest(method, id, params) {
  switch (method) {
    case 'initialize': {
      respond(id, {
        protocolVersion: PROTOCOL_VERSION,
        agentInfo: { name: 'Nookmoor Demo Agent', version: '0.1.0', title: 'Nookmoor Demo Agent' },
        agentCapabilities: {
          loadSession: false,
          promptCapabilities: { image: true, embeddedContext: true, audio: false },
          mcpCapabilities: { http: false, sse: false },
          sessionCapabilities: {},
          quota: {},
        },
        ...(process.env.NOOKMOOR_DEMO_STEERING === '1' ? { _meta: { steering: { supported: true } } } : {}),
        authMethods: [],
      });
      return;
    }
    case 'authenticate': {
      respond(id, {});
      return;
    }
    case 'quota/status': {
      respond(id, buildQuota());
      return;
    }
    case 'session/new': {
      const sessionId = `demo-${randomUUID()}`;
      const session = {
        id: sessionId,
        cwd: typeof params?.cwd === 'string' ? params.cwd : process.cwd(),
        config: { model: 'demo-2.5', thought_level: 'medium', mode: 'balanced' },
        active: null,
      };
      sessions.set(sessionId, session);
      respond(id, {
        sessionId,
        configOptions: buildConfigOptions(session),
        models: buildModels(session),
        modes: buildModes(session),
      });
      return;
    }
    case 'session/prompt': {
      void handlePrompt(id, params ?? {});
      return;
    }
    case '_session/steering': {
      const session = sessions.get(params?.sessionId);
      if (!session || !session.active) {
        respond(id, { outcome: 'promptRequired' });
        return;
      }
      const blocks = Array.isArray(params?.prompt) ? params.prompt : [];
      const text = blocks.filter((b) => b.type === 'text' && typeof b.text === 'string').pop()?.text ?? '';
      if (text) {
        emitChunk(session, 'agent_message_chunk', `\n\n收到追加：${text}`);
      }
      respond(id, { outcome: 'injected' });
      return;
    }
    case 'session/set_config_option': {
      const session = sessions.get(params?.sessionId);
      if (!session) {
        respondError(id, -32602, `Unknown session: ${params?.sessionId}`);
        return;
      }
      const configId = params.configId;
      if (configId === 'model' || configId === 'mode' || configId === 'thought_level') {
        const allowed = buildConfigOptions(session).find((o) => o.id === configId)?.options.map((o) => o.value) ?? [];
        if (!allowed.includes(params.value)) {
          respondError(id, -32602, `Unsupported value for ${configId}: ${params.value}`);
          return;
        }
        session.config[configId] = params.value;
      }
      respond(id, { configOptions: buildConfigOptions(session) });
      return;
    }
    case 'session/set_model': {
      const session = sessions.get(params?.sessionId);
      if (!session) {
        respondError(id, -32602, `Unknown session: ${params?.sessionId}`);
        return;
      }
      const allowed = buildModels(session).availableModels.map((m) => m.modelId);
      if (!allowed.includes(params.modelId)) {
        respondError(id, -32602, `Unsupported model: ${params.modelId}`);
        return;
      }
      session.config.model = params.modelId;
      notify('session/update', {
        sessionId: session.id,
        update: { sessionUpdate: 'config_option_update', configOptions: buildConfigOptions(session) },
      });
      respond(id, {});
      return;
    }
    case 'session/set_mode': {
      const session = sessions.get(params?.sessionId);
      if (!session) {
        respondError(id, -32602, `Unknown session: ${params?.sessionId}`);
        return;
      }
      const allowed = buildModes(session).availableModes.map((m) => m.id);
      if (!allowed.includes(params.modeId)) {
        respondError(id, -32602, `Unsupported mode: ${params.modeId}`);
        return;
      }
      session.config.mode = params.modeId;
      notify('session/update', {
        sessionId: session.id,
        update: { sessionUpdate: 'current_mode_update', currentModeId: params.modeId },
      });
      respond(id, {});
      return;
    }
    case 'session/cancel': {
      const session = sessions.get(params?.sessionId);
      if (session) cancelSession(session);
      if (id !== undefined) respond(id, {});
      return;
    }
    case 'session/load': {
      respondError(id, -32601, 'session/load is not supported by the demo agent (loadSession=false).');
      return;
    }
    case 'session/list': {
      respond(id, {
        sessions: [...sessions.values()].map((s) => ({ sessionId: s.id, cwd: s.cwd, title: null, updatedAt: null })),
      });
      return;
    }
    default:
      respondError(id, -32601, `Method not found: ${method}`);
  }
}

async function handleMessage(message) {
  if (!message || typeof message !== 'object') return;
  const { id, method, params } = message;
  const hasId = id !== undefined && id !== null;

  if (typeof method === 'string') {
    if (hasId) {
      await handleRequest(method, id, params);
    } else if (method === 'session/cancel') {
      const session = sessions.get(params?.sessionId);
      if (session) cancelSession(session);
    }
    // Other client notifications are ignored by the demo agent.
    return;
  }

  // Response to an agent → client request (e.g. session/request_permission)
  if (hasId) {
    settlePending(id, (pending) => {
      if (message.error) pending.reject(new Error(message.error.message ?? 'Client request failed'));
      else pending.resolve(message.result);
    });
  }
}

const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });

rl.on('line', (line) => {
  const trimmed = line.trim();
  if (!trimmed) return;
  let message;
  try {
    message = JSON.parse(trimmed);
  } catch {
    log('ignored non-JSON line on stdout');
    return;
  }
  handleMessage(message).catch((error) => {
    log('unhandled error', String(error?.stack ?? error));
    if (message && typeof message.method === 'string' && message.id !== undefined && message.id !== null) {
      respondError(message.id, -32603, String(error?.message ?? error));
    }
  });
});

rl.on('close', () => {
  process.exit(0);
});

process.on('SIGTERM', () => process.exit(0));
process.on('SIGINT', () => process.exit(0));
