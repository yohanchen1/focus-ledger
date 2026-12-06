import { convertFileSrc, invoke, isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import {
  adjacentBlocks, dayKey, localDay, MINUTE, minutesBetween, normalizeHex,
  type Appearance, type BackupImportReport, type Block, type BlockDraft, type CastSpellResult,
  type CompletionEdit, type HabiticaAccount, type LlmEndpointInfo, type NudgeConfig,
  type NudgePayload, type PendingPlacement, type ProjectContract, type ProjectDraft,
  type RpgRewardNotice, type RpgSnapshot, type ScoreReward, type Snapshot,
  type StatAllocationAdvice, type TaskMatchSuggestion, type TimeRules,
} from './ledger'

export interface ImportReport {
  intervals: number
  dailyTotals: number
  updated: number
}

export const native = isTauri()
const updatedEvent = 'ledger-updated'
const cardEvent = 'card-opened'
const storageKey = 'focus-ledger-preview-v6'
const browserView = () => {
  const v = new URLSearchParams(location.search).get('view')
  return v === 'quick' || v === 'nudge' ? v : 'main'
}

export const windowLabel = native ? getCurrentWindow().label : browserView()

type BrowserSnapshot = Snapshot & {
  nextBlockId?: number
  nextPendingId?: number
  queuedIntervals?: string[]
}

function defaultRpg(): RpgSnapshot {
  return {
    profile: {
      mode: 'standalone',
      habiticaUserId: null,
      habiticaUsername: null,
      dayStartHour: 4,
      hp: 50,
      maxHp: 50,
      exp: 35,
      toNextLevel: 150,
      gp: 12.5,
      lvl: 1,
      activeBossKey: 'boss_procrastination_dragon',
      activeBossName: '拖延古龙',
      bossHp: 240,
      bossMaxHp: 300,
      lastCronDate: dayKey(new Date()),
      autoAllocStrategy: 'manual',
    },
    contracts: [],
    logicalDate: dayKey(new Date()),
    todayMinutes: {},
    totalMinutes: {},
    completedDailyIds: [],
    completedTodoIds: [],
    companion: {
      key: 'amber-owl',
      name: '琥珀书枭',
      title: '夜读守望者',
      unlockedCount: 1,
      totalCount: 4,
      growthPercent: 23,
    },
    cloudStats: null,
    partyQuest: null,
    cloudTasks: [],
    spells: [],
    statAdvice: null,
    lastReward: null,
    pendingCloudSync: 0,
  }
}

/** Empty state for a fresh browser preview: no invented gogh records. */
function emptySnapshot(): BrowserSnapshot {
  return {
    projects: [],
    blocks: [],
    pending: [],
    dailyTotals: [],
    fallbackProjectId: null,
    preferences: { snapMinutes: 5, blurPixels: 12, glassOpacity: 72, wallpaperPath: null, bakedWallpaperPath: null, semanticModelEnabled: false, llmEnabled: false, llmBaseUrl: '', llmApiKey: '', llmModel: '', accentColor: '#E8B15C', eventTint: 22, blockRadius: 6, goghPresets: '' },
    capture: { state: 'preview', detail: '浏览器预览：连接 gogh 后这里显示真实记录' },
    shortcut: 'Ctrl + Alt + G',
    model: { state: 'off' },
    timeRules: { enabled: false, night: null, morning: null, afternoon: null, evening: null },
    completionBlockId: null,
    rpg: defaultRpg(),
    autostartEnabled: false,
    nudgeConfig: {
      enabled: false,
      persona: 'sarcastic',
      customPrompt: '',
      idleMinutes: 45,
      goghOfflineMinutes: 60,
      quietStart: 23,
      quietEnd: 8,
    },
    latestNudge: null,
    goghRunning: false,
  }
}

/**
 * Explicit demo fixture, only reachable with ?demo=1 — never mixed into normal views.
 *
 * The schedule is an ordinary student's month, generated day by day from two templates
 * (weekday / weekend, with occasional skipped sessions as rest gaps), so the week and
 * month views are as full as the day view. Every name and note is generic demo content.
 */
function fixture(): BrowserSnapshot {
  const today = localDay(new Date())
  const at = (day: Date, hour: number, minute = 0) => new Date(day).setHours(hour, minute, 0, 0)
  // [from, to, project, gogh timer name, note]
  type Session = [number, number, number, number, number, string, string]
  const weekday: Session[] = [
    [7, 40, 8, 20, 2, '背单词', '晨读'],
    [9, 0, 10, 40, 1, '高等数学', '新课与例题'],
    [10, 50, 12, 0, 1, '线性代数', '习题巩固'],
    [14, 0, 15, 30, 3, '论文', '读方法章节'],
    [15, 40, 17, 0, 3, '代码', '跑实验与整理'],
    [19, 0, 20, 30, 5, '编程', '算法练习'],
    [21, 0, 21, 45, 6, '阅读', '专业书一章'],
  ]
  const saturday: Session[] = [
    [9, 30, 11, 30, 1, '高等数学', '一周错题复盘'],
    [15, 0, 16, 30, 4, '运动', '操场跑步'],
    [20, 0, 21, 30, 6, '写作', '整理读书笔记'],
  ]
  const sunday: Session[] = [
    [10, 0, 11, 0, 6, '阅读', '随意翻阅'],
    [16, 0, 17, 0, 7, '复盘', '计划下周'],
  ]
  const blocks: BrowserSnapshot['blocks'] = []
  // Cover the whole current month plus a week on each side, so the day, week and month
  // views are all filled wherever the cursor sits.
  const monthStart = new Date(today.getFullYear(), today.getMonth(), 1)
  const monthEnd = new Date(today.getFullYear(), today.getMonth() + 1, 1)
  const start = new Date(monthStart)
  start.setDate(start.getDate() - 7)
  const end = new Date(monthEnd)
  end.setDate(end.getDate() + 6)
  let id = 1
  for (let day = new Date(start); day < end; day.setDate(day.getDate() + 1)) {
    const current = new Date(day)
    const weekend = current.getDay() === 0 || current.getDay() === 6
    const template = current.getDay() === 0 ? sunday : current.getDay() === 6 ? saturday : weekday
    template.forEach(([fromH, fromM, toH, toM, projectId, sourceName, note], index) => {
      // Skip a couple of sessions on rotating days so the month has breathing room.
      const rest = (current.getDate() + index) % 9 === 0
      if (rest) return
      blocks.push({
        id: id++,
        startMs: at(current, fromH, fromM),
        endMs: at(current, toH, toM),
        projectId,
        note,
        isImported: true,
        sourceName,
      })
    })
  }
  return {
    ...emptySnapshot(),
    projects: [
      { id: 1, name: '数学学习', emoji: '📐', shortcut: '1', color: '#0B8043', bgeKeywords: '数学,高数,线代,习题', llmPrompt: '数学类学习归入本项目。' },
      { id: 2, name: '英语学习', emoji: '🔤', shortcut: '2', color: '#8E5BD0', bgeKeywords: '英语,单词,听力,阅读', llmPrompt: '英语类学习归入本项目。' },
      { id: 3, name: '科研训练', emoji: '🔬', shortcut: '3', color: '#176AA0', bgeKeywords: '论文,实验,代码,笔记', llmPrompt: '科研与论文相关归入本项目。' },
      { id: 4, name: '运动', emoji: '🏃', shortcut: '4', color: '#D9822B', bgeKeywords: '跑步,健身,运动', llmPrompt: '运动归入本项目。' },
      { id: 5, name: '编程练习', emoji: '💻', shortcut: '5', color: '#2F9E8F', bgeKeywords: '编程,算法,数据结构', llmPrompt: '编程练习归入本项目。' },
      { id: 6, name: '阅读写作', emoji: '📖', shortcut: '6', color: '#E67C73', bgeKeywords: '阅读,读书,写作,笔记', llmPrompt: '阅读与写作归入本项目。' },
      { id: 7, name: '其他', emoji: '◌', shortcut: '', color: '#7C8794', bgeKeywords: '', llmPrompt: '' },
    ],
    blocks,
    pending: [],
    // 其他 is the fallback the native app creates, so the demo must protect it too.
    fallbackProjectId: 7,
    preferences: { snapMinutes: 5, blurPixels: 12, glassOpacity: 72, wallpaperPath: '/demo/wallpaper.jpg', bakedWallpaperPath: null, semanticModelEnabled: true, llmEnabled: true, llmBaseUrl: '', llmApiKey: '', llmModel: '', accentColor: '#E8B15C', eventTint: 22, blockRadius: 6, goghPresets: '' },
    capture: { state: 'preview', detail: '演示数据（?demo=1）：非真实记录' },
    model: { state: 'ready' },
    goghPresets: ['高等数学', '线性代数', '背单词', '论文', '代码', '编程', '运动', '阅读'],
    rpg: {
      ...defaultRpg(),
      profile: {
        ...defaultRpg().profile,
        lvl: 6,
        hp: 46,
        maxHp: 50,
        exp: 185,
        toNextLevel: 260,
        gp: 64.5,
        activeBossKey: 'boss_procrastination_dragon',
        activeBossName: '拖延古龙',
        bossHp: 178,
        bossMaxHp: 300,
      },
      companion: {
        key: 'pine-fox',
        name: '松烟赤狐',
        title: '灵思伴读',
        unlockedCount: 2,
        totalCount: 4,
        growthPercent: 71,
      },
      contracts: [
        { projectId: 1, contractType: 'daily', targetMinutes: 120, difficulty: 1.5, weekdaysMask: 127, attribute: 'int', boundTaskId: null, boundTaskText: null, chunkMinutes: 25 },
        { projectId: 2, contractType: 'habit', targetMinutes: 30, difficulty: 1, weekdaysMask: 127, attribute: 'int', boundTaskId: null, boundTaskText: null, chunkMinutes: 25 },
        { projectId: 3, contractType: 'daily', targetMinutes: 120, difficulty: 2, weekdaysMask: 31, attribute: 'int', boundTaskId: null, boundTaskText: null, chunkMinutes: 25 },
        { projectId: 5, contractType: 'habit', targetMinutes: 60, difficulty: 1.5, weekdaysMask: 127, attribute: 'int', boundTaskId: null, boundTaskText: null, chunkMinutes: 25 },
        { projectId: 6, contractType: 'todo', targetMinutes: 300, difficulty: 1.5, weekdaysMask: 127, attribute: 'per', boundTaskId: null, boundTaskText: null, chunkMinutes: 25 },
      ],
      todayMinutes: { '1': 170, '2': 40, '3': 170, '5': 90, '6': 45 },
      totalMinutes: { '1': 1240, '2': 520, '3': 1680, '5': 840, '6': 210 },
      completedDailyIds: [1, 3],
    },
    nudgeConfig: {
      enabled: true,
      persona: 'sarcastic',
      customPrompt: '',
      idleMinutes: 45,
      goghOfflineMinutes: 60,
      quietStart: 23,
      quietEnd: 8,
    },
  }
}

let browserMemory: BrowserSnapshot | undefined
let memoryOnly = false

/** The demo fixture, for read-only screenshot/preview rendering in any window. */
export function demoSnapshot(): BrowserSnapshot {
  return browserMemory ??= fixture()
}

function browserSnapshot(): BrowserSnapshot {
  if (new URLSearchParams(location.search).has('demo')) {
    try {
      const stored = localStorage.getItem(storageKey)
      if (stored) return JSON.parse(stored) as BrowserSnapshot
    } catch {
      memoryOnly = true
    }
    return browserMemory ??= fixture()
  }
  // Normal preview starts empty; interactions persist into localStorage so the
  // workflow can be exercised without pretending to hold real gogh data.
  if (!memoryOnly) {
    try {
      const stored = localStorage.getItem(storageKey)
      if (stored) return { ...emptySnapshot(), ...JSON.parse(stored) as BrowserSnapshot }
    } catch {
      memoryOnly = true
    }
  }
  return browserMemory ??= emptySnapshot()
}

function browserEdit<T>(edit: (snapshot: BrowserSnapshot) => T): T {
  const next = structuredClone(browserSnapshot())
  const result = edit(next)
  browserMemory = next
  try {
    localStorage.setItem(storageKey, JSON.stringify(next))
    memoryOnly = false
  } catch {
    memoryOnly = true
  }
  window.dispatchEvent(new Event(updatedEvent))
  return result
}

function persistBlock(snapshot: BrowserSnapshot, draft: BlockDraft) {
  const { startMs, endMs, projectId } = draft
  if (startMs % MINUTE !== 0 || endMs % MINUTE !== 0 || endMs <= startMs) {
    throw new Error('Choose an end time after the start, with both times aligned to a minute.')
  }
  if (projectId !== null && !snapshot.projects.some((project) => project.id === projectId)) {
    throw new Error('This project is no longer available.')
  }
  const index = snapshot.blocks.findIndex((block) => block.id === draft.id)
  if (draft.id !== null && index < 0) throw new Error('This block is no longer available.')
  const id = draft.id ?? snapshot.nextBlockId ?? Math.max(0, ...snapshot.blocks.map((block) => block.id)) + 1
  // Mirror the native save: an explicit `name` becomes the block's source name.
  const { name, ...rest } = draft
  const saved = {
    ...rest,
    id,
    sourceName: name === undefined ? rest.sourceName ?? null : (name?.trim() || null),
  }
  if (index < 0) {
    snapshot.nextBlockId = id + 1
    snapshot.blocks.push(saved)
  } else snapshot.blocks[index] = saved
  return saved
}

function findBlock(snapshot: Snapshot, id: number) {
  const block = snapshot.blocks.find((candidate) => candidate.id === id)
  if (!block) throw new Error('This block is no longer available.')
  return block
}

function readBrowserWallpaper() {
  return new Promise<string | null>((resolve, reject) => {
    const input = document.createElement('input')
    input.type = 'file'
    input.accept = 'image/*'
    input.addEventListener('cancel', () => resolve(null), { once: true })
    input.addEventListener('change', () => {
      const file = input.files?.[0]
      if (!file) return resolve(null)
      const reader = new FileReader()
      reader.onload = () => resolve(String(reader.result))
      reader.onerror = () => reject(new Error('The image could not be opened.'))
      reader.readAsDataURL(file)
    }, { once: true })
    input.click()
  })
}

function openBrowserView(view: 'main' | 'quick') {
  if (browserView() === view) return
  const url = new URL(location.href)
  if (view === 'quick') url.searchParams.set('view', 'quick')
  else url.searchParams.delete('view')
  location.assign(url)
}

export const bridge = {
  getSnapshot: () => native ? invoke<Snapshot>('get_snapshot') : Promise.resolve(browserSnapshot()),
  saveBlock: async (block: BlockDraft) => native
    ? invoke<Block>('save_block', { block })
    : browserEdit((snapshot) => persistBlock(snapshot, block)),
  /** Partial edit to an existing block; the end time stays anchored. */
  updateCompletedBlock: async (edit: CompletionEdit) => native
    ? invoke<Block>('update_completed_block', { edit })
    : browserEdit((snapshot) => {
      const block = findBlock(snapshot, edit.id)
      const minutes = edit.minutes ?? minutesBetween(block.startMs, block.endMs)
      const saved = persistBlock(snapshot, {
        ...block,
        startMs: block.endMs - minutes * MINUTE,
        projectId: edit.projectId === undefined ? block.projectId : edit.projectId,
        note: edit.note ?? block.note,
      })
      return saved
    }),
  deleteBlock: async (id: number) => native
    ? invoke<void>('delete_block', { id })
    : browserEdit((snapshot) => {
      findBlock(snapshot, id)
      snapshot.blocks = snapshot.blocks.filter((block) => block.id !== id)
    }),
  splitBlock: async (id: number, splitMs: number) => native
    ? invoke<void>('split_block', { id, splitMs })
    : browserEdit((snapshot) => {
      const block = findBlock(snapshot, id)
      if (splitMs <= block.startMs || splitMs >= block.endMs || splitMs % MINUTE !== 0) {
        throw new Error('The split must be on a minute inside the block.')
      }
      persistBlock(snapshot, { ...block, endMs: splitMs })
      persistBlock(snapshot, { ...block, id: null, startMs: splitMs })
    }),
  mergeBlocks: async (id: number, adjacentId: number) => native
    ? invoke<void>('merge_blocks', { id, adjacentId })
    : browserEdit((snapshot) => {
      const block = findBlock(snapshot, id)
      const adjacent = adjacentBlocks(block, snapshot.blocks).find((candidate) => candidate.id === adjacentId)
      if (!adjacent) throw new Error('These blocks must share a boundary.')
      const ordered = [block, adjacent].sort((a, b) => a.startMs - b.startMs)
      persistBlock(snapshot, {
        ...block,
        startMs: ordered[0].startMs,
        endMs: ordered[1].endMs,
        projectId: block.projectId ?? adjacent.projectId,
        note: Array.from(new Set(ordered.map((part) => part.note.trim()).filter(Boolean))).join('\n'),
      })
      snapshot.blocks = snapshot.blocks.filter((candidate) => candidate.id !== adjacentId)
    }),
  placePending: async ({ id, startMs, minutes, projectId, note }: PendingPlacement) => native
    ? invoke<Block>('place_pending', { id, startMs, minutes, projectId, note })
    : browserEdit((snapshot) => {
      const pending = snapshot.pending.find((candidate) => candidate.id === id)
      if (!pending) throw new Error('This pending session has already been placed.')
      const length = minutes ?? minutesBetween(pending.startMs, pending.endMs)
      const saved = persistBlock(snapshot, { id: null, startMs, endMs: startMs + length * MINUTE, projectId, note })
      snapshot.pending = snapshot.pending.filter((candidate) => candidate.id !== id)
      return saved
    }),
  queueFocus: async (endMs: number, minutes: number) => native
    ? invoke<boolean>('queue_focus', { endMs, minutes })
    : browserEdit((snapshot) => {
      const startMs = endMs - minutes * MINUTE
      if (!Number.isFinite(startMs) || startMs % MINUTE !== 0 || endMs % MINUTE !== 0 || minutes < 1) {
        throw new Error('Choose a valid local start and duration.')
      }
      const interval = `${startMs}:${endMs}`
      const history = snapshot.queuedIntervals ??= []
      if (history.includes(interval)) return false
      const id = snapshot.nextPendingId ?? Math.max(2, ...snapshot.pending.map((session) => session.id)) + 1
      snapshot.pending.push({ id, startMs, endMs })
      snapshot.nextPendingId = id + 1
      history.push(interval)
      return true
    }),
  savePreferences: async ({ snapMinutes, blurPixels, glassOpacity }: Appearance) => native
    ? invoke<void>('save_preferences', { snapMinutes, blurPixels, glassOpacity })
    : browserEdit((snapshot) => { Object.assign(snapshot.preferences, { snapMinutes, blurPixels, glassOpacity }) }),
  saveProject: async (project: ProjectDraft) => native
    ? invoke<void>('save_project', { project })
    : browserEdit((snapshot) => {
      const index = snapshot.projects.findIndex((candidate) => candidate.id === project.id)
      if (project.id !== null && index < 0) throw new Error('This project is no longer available.')
      const name = project.name.trim()
      const shortcut = project.shortcut.trim()
      const color = normalizeHex(project.color)
      if (!name || !color) throw new Error('Enter a project name and a valid HEX color.')
      if (shortcut && snapshot.projects.some((item) => item.id !== project.id && item.shortcut === shortcut)) {
        throw new Error('Another project already uses that shortcut.')
      }
      const id = project.id ?? Math.max(0, ...snapshot.projects.map((item) => item.id)) + 1
      const saved = { ...project, id, name, shortcut, color, bgeKeywords: project.bgeKeywords ?? '', llmPrompt: project.llmPrompt ?? '' }
      if (index < 0) snapshot.projects.push(saved)
      else snapshot.projects[index] = saved
    }),
  /** Deletes a project; its logged blocks and notes survive without a project. */
  deleteProject: async (id: number) => {
    if (native) return invoke<void>('delete_project', { id })
    browserEdit((snapshot) => {
      snapshot.blocks = snapshot.blocks.map((block) =>
        block.projectId === id ? { ...block, projectId: null } : block)
      snapshot.projects = snapshot.projects.filter((project) => project.id !== id)
    })
  },
  /** Toggles the local semantic model; enabling retries a failed load. */
  setSemanticModel: async (enabled: boolean) => {
    if (native) return invoke<void>('set_semantic_model', { enabled })
    browserEdit((snapshot) => {
      snapshot.preferences.semanticModelEnabled = enabled
      snapshot.model = enabled ? { state: 'ready' } : { state: 'off' }
    })
  },
  /** Persists accent colour, block tint and corner radius. */
  saveStyle: async (style: { accent: string; eventTint: number; blockRadius: number }) => {
    if (native) return invoke<void>('save_style', style)
    browserEdit((snapshot) => {
      Object.assign(snapshot.preferences, {
        accentColor: style.accent, eventTint: style.eventTint, blockRadius: style.blockRadius,
      })
    })
  },
  /** Persists the optional LLM endpoint. */
  saveLlmConfig: async (config: { enabled: boolean; baseUrl: string; apiKey: string; model: string }) => {
    if (native) return invoke<void>('save_llm_config', {
      enabled: config.enabled, baseUrl: config.baseUrl, apiKey: config.apiKey, model: config.model,
    })
    browserEdit((snapshot) => {
      Object.assign(snapshot.preferences, {
        llmEnabled: config.enabled, llmBaseUrl: config.baseUrl,
        llmApiKey: config.apiKey, llmModel: config.model,
      })
    })
  },
  /** Asks the endpoint which models it offers and, when reported, the account balance. */
  fetchLlmInfo: async (baseUrl: string, apiKey: string): Promise<LlmEndpointInfo> => {
    if (native) return invoke<LlmEndpointInfo>('fetch_llm_info', { baseUrl, apiKey })
    // Browser preview: a small stand-in list so the chips are visible in demos.
    await new Promise((resolve) => window.setTimeout(resolve, 400))
    return { models: ['deepseek-chat', 'deepseek-reasoner'], balance: '余额：¥12.34' }
  },
  /** Persists the opt-in time-of-day fallback for unnamed records. */
  saveTimeRules: async (rules: TimeRules): Promise<TimeRules> => native
    ? invoke<TimeRules>('save_time_rules', { rules })
    : browserEdit((snapshot) => { snapshot.timeRules = rules; return rules }),
  chooseWallpaper: async () => {
    if (native) return invoke<void>('choose_wallpaper')
    const wallpaperPath = await readBrowserWallpaper()
    if (wallpaperPath) browserEdit((snapshot) => { snapshot.preferences.wallpaperPath = wallpaperPath })
  },
  clearWallpaper: async () => native
    ? invoke<void>('clear_wallpaper')
    : browserEdit((snapshot) => { snapshot.preferences.wallpaperPath = null }),
  wallpaperSource: (path: string) => {
    // App-bundled demo assets ("/demo/…") resolve inside the frontend origin in both
    // the browser preview and the packaged app, so they never go through asset://.
    if (path.startsWith('/')) return path
    return native ? convertFileSrc(path) : path
  },
  copySummary: async (text: string) => native ? invoke<void>('copy_summary', { text }) : navigator.clipboard.writeText(text),
  showCalendar: async () => native ? invoke<void>('show_calendar') : openBrowserView('main'),
  showCard: async () => native ? invoke<void>('show_card') : openBrowserView('quick'),
  focusCard: async () => { if (native) await invoke<void>('focus_card') },
  hideCard: async () => native ? invoke<void>('hide_card') : openBrowserView('main'),
  /** Reads gogh's own focus log and places every completed session. */
  importGoghHistory: async (): Promise<ImportReport> => {
    if (native) return invoke<ImportReport>('import_gogh_history')
    // Browser preview: a couple of sample sessions so the flow can be exercised.
    const base = new Date()
    const at = (hour: number, minute: number) => new Date(base).setHours(hour, minute, 0, 0)
    const sessions = [
      { startMs: at(9, 0), endMs: at(9, 50) },
      { startMs: at(14, 0), endMs: at(14, 25) },
    ]
    let imported = 0
    browserEdit((draft) => {
      for (const session of sessions) {
        const interval = `${session.startMs}:${session.endMs}`
        const history = draft.queuedIntervals ??= []
        if (history.includes(interval)) continue
        const id = draft.nextPendingId ?? Math.max(2, ...draft.pending.map((item) => item.id)) + 1
        draft.pending.push({ id, ...session })
        draft.nextPendingId = id + 1
        history.push(interval)
        imported += 1
      }
    })
    return { intervals: imported, dailyTotals: 0, updated: 0 }
  },
  // ── RPG & Habitica ────────────────────────────────────────────────────────
  saveProjectContract: async (contract: ProjectContract): Promise<ProjectContract> => native
    ? invoke<ProjectContract>('save_project_contract', { contract })
    : browserEdit((snapshot) => {
      const rpg = snapshot.rpg ??= defaultRpg()
      const idx = rpg.contracts.findIndex((item) => item.projectId === contract.projectId)
      if (idx >= 0) rpg.contracts[idx] = contract
      else rpg.contracts.push(contract)
      return contract
    }),
  rpgLoginPassword: async (username: string, password: string): Promise<HabiticaAccount> => {
    if (native) return invoke<HabiticaAccount>('rpg_login_password', { username, password })
    throw new Error('Habitica 账号绑定仅在桌面端可用。')
  },
  rpgBindToken: async (userId: string, apiToken: string): Promise<HabiticaAccount> => {
    if (native) return invoke<HabiticaAccount>('rpg_bind_token', { userId, apiToken })
    throw new Error('Habitica Token 绑定仅在桌面端可用。')
  },
  rpgDisconnect: async (): Promise<void> => native
    ? invoke<void>('rpg_disconnect')
    : browserEdit((snapshot) => {
      const rpg = snapshot.rpg ??= defaultRpg()
      rpg.profile.mode = 'standalone'
      rpg.profile.habiticaUserId = null
      rpg.profile.habiticaUsername = null
    }),
  rpgSetDayStart: async (hour: number): Promise<void> => native
    ? invoke<void>('rpg_set_day_start', { hour })
    : browserEdit((snapshot) => {
      const rpg = snapshot.rpg ??= defaultRpg()
      rpg.profile.dayStartHour = Math.max(0, Math.min(12, hour))
    }),
  rpgSetAllocStrategy: async (strategy: string): Promise<void> => native
    ? invoke<void>('rpg_set_alloc_strategy', { strategy })
    : browserEdit((snapshot) => {
      const rpg = snapshot.rpg ??= defaultRpg()
      rpg.profile.autoAllocStrategy = strategy
    }),
  rpgStatAdvice: async (strategy?: string, useLlm = false): Promise<StatAllocationAdvice> => {
    if (native) return invoke<StatAllocationAdvice>('rpg_stat_advice', { strategy: strategy ?? null, useLlm })
    throw new Error('属性加点军师仅在桌面端绑定 Habitica 后可用。')
  },
  rpgAllocateStats: async (addStr: number, addInt: number, addCon: number, addPer: number): Promise<void> => {
    if (native) return invoke<void>('rpg_allocate_stats', { addStr, addInt, addCon, addPer })
    throw new Error('属性加点仅在桌面端可用。')
  },
  rpgCastSpell: async (spellId: string, targetId?: string | null): Promise<CastSpellResult> => {
    if (native) return invoke<CastSpellResult>('rpg_cast_spell', { spellId, targetId: targetId ?? null })
    throw new Error('职业技能施放仅在桌面端可用。')
  },
  rpgScoreCloudTask: async (taskId: string, direction: 'up' | 'down' = 'up'): Promise<ScoreReward> => {
    if (native) return invoke<ScoreReward>('rpg_score_cloud_task', { taskId, direction })
    throw new Error('云端打卡仅在桌面端可用。')
  },
  rpgScoreChecklist: async (taskId: string, itemId: string): Promise<void> => {
    if (native) return invoke<void>('rpg_score_checklist', { taskId, itemId })
    throw new Error('勾选子清单仅在桌面端可用。')
  },
  rpgCreateCloudTask: async (draft: {
    text: string
    taskType: 'habit' | 'daily' | 'todo' | 'reward'
    notes: string
    priority: number
    attribute: string
    weekdaysMask: number
    cost: number
  }): Promise<void> => {
    if (native) return invoke<void>('rpg_create_cloud_task', draft)
    throw new Error('新建云端任务仅在桌面端可用。')
  },
  rpgAiMatchToday: async (): Promise<TaskMatchSuggestion[]> => {
    if (native) return invoke<TaskMatchSuggestion[]>('rpg_ai_match_today')
    return []
  },
  rpgSyncNow: async (): Promise<RpgRewardNotice | null> => native
    ? invoke<RpgRewardNotice | null>('rpg_sync_now')
    : null,
  rpgReconcile: async (): Promise<RpgRewardNotice | null> => native
    ? invoke<RpgRewardNotice | null>('rpg_reconcile')
    : null,
  openHabiticaWindow: async (autoBind = false): Promise<void> => {
    if (native) return invoke<void>('open_habitica_window', { autoBind })
    window.open('https://habitica.com', '_blank', 'noopener,noreferrer')
  },
  // ── AI one-click reclassification ─────────────────────────────────────────
  reclassifyFallbackBlocks: async (startMs: number, endMs: number): Promise<number> => native
    ? invoke<number>('reclassify_fallback_blocks', { startMs, endMs })
    : 0,
  // ── Data backup & export ──────────────────────────────────────────────────
  exportBackupJson: async (): Promise<string | null> => {
    if (native) return invoke<string | null>('export_backup_json')
    const blob = new Blob([JSON.stringify(browserSnapshot(), null, 2)], { type: 'application/json' })
    const url = URL.createObjectURL(blob)
    const a = document.createElement('a')
    a.href = url
    a.download = `focus-ledger-backup-${dayKey(new Date())}.json`
    a.click()
    URL.revokeObjectURL(url)
    return a.download
  },
  exportBlocksCsv: async (): Promise<string | null> => {
    if (native) return invoke<string | null>('export_blocks_csv')
    return null
  },
  importBackupJson: async (): Promise<BackupImportReport | null> => {
    if (native) return invoke<BackupImportReport | null>('import_backup_json')
    throw new Error('JSON 备份导入请在桌面端使用。')
  },
  openDataDir: async (): Promise<void> => {
    if (native) return invoke<void>('open_data_dir')
  },
  // ── Auto-start & AI Study Persona Nudge ───────────────────────────────────
  setAutostart: async (enabled: boolean): Promise<boolean> => native
    ? invoke<boolean>('set_autostart', { enabled })
    : browserEdit((snapshot) => {
      snapshot.autostartEnabled = enabled
      return enabled
    }),
  saveNudgeConfig: async (config: NudgeConfig): Promise<NudgeConfig> => native
    ? invoke<NudgeConfig>('save_nudge_config', { config })
    : browserEdit((snapshot) => {
      snapshot.nudgeConfig = config
      return config
    }),
  triggerNudgeTest: async (): Promise<NudgePayload> => {
    if (native) return invoke<NudgePayload>('trigger_nudge_test')
    return {
      id: Date.now(),
      persona: 'sarcastic',
      personaLabel: '毒舌督学',
      triggerKind: 'manual',
      title: '杂鱼，gogh 都要积灰了！',
      message: '不会吧，已经 60 分钟没专注了，数学还差 90 分钟呢，快滚去打开 gogh！',
      goghRunning: false,
      idleMinutes: 60,
      todayMinutes: 28,
      targetGaps: [],
      usedLlm: false,
    }
  },
  dismissNudge: async (snoozeMinutes?: number): Promise<void> => {
    if (native) return invoke<void>('dismiss_nudge', { snoozeMinutes: snoozeMinutes ?? null })
  },
}

export async function subscribeNudge(
  onOpened: (payload: NudgePayload) => void,
  onHidden: () => void,
) {
  if (!native) return () => {}
  const stops = [
    await listen<NudgePayload>('nudge-opened', (event) => onOpened(event.payload)),
    await listen('nudge-hidden', onHidden),
  ]
  return () => stops.forEach((stop) => stop())
}

export async function subscribeLedger(
  onUpdate: () => void,
  onCardOpened?: () => void,
  onCardHidden?: () => void,
  onRpgReward?: (notice: RpgRewardNotice) => void,
) {
  if (native) {
    const stops = [await listen(updatedEvent, onUpdate)]
    if (onCardOpened) stops.push(await listen(cardEvent, onCardOpened))
    if (onCardHidden) stops.push(await listen('card-hidden', onCardHidden))
    if (onRpgReward) stops.push(await listen<RpgRewardNotice>('rpg-reward', (event) => onRpgReward(event.payload)))
    return () => stops.forEach((stop) => stop())
  }

  const onStorage = (event: StorageEvent) => {
    if (event.key === storageKey || event.key === null) onUpdate()
  }
  window.addEventListener('storage', onStorage)
  window.addEventListener(updatedEvent, onUpdate)
  if (onCardOpened) window.addEventListener(cardEvent, onCardOpened)
  return () => {
    window.removeEventListener('storage', onStorage)
    window.removeEventListener(updatedEvent, onUpdate)
    if (onCardOpened) window.removeEventListener(cardEvent, onCardOpened)
  }
}
