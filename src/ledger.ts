export interface Project {
  id: number
  name: string
  emoji: string
  shortcut: string
  color: string
  /** Anchor phrases for the local BGE model (stored in the `keywords` column). */
  bgeKeywords: string
  /** Natural-language rule for the LLM engine. */
  llmPrompt: string

}

export interface Block {
  id: number
  startMs: number
  endMs: number
  projectId: number | null
  note: string

  /** Set when the block was created from a gogh record rather than by hand. */
  isImported?: boolean

  /** The timer preset name exactly as gogh recorded it, when it had one. */
  sourceName?: string | null
  sourceColor?: string | null

}

export type BlockDraft = Omit<Block, 'id'> & { id: number | null; /** Optional rename. */ name?: string | null }

export type ProjectDraft = Omit<Project, 'id'> & { id: number | null }

export interface Pending {
  id: number
  startMs: number
  endMs: number

  /** The timer preset name gogh recorded, when it had one. */
  preset?: string | null

}

/** The three appearance values the calendar previews; the model flag is not visual. */

export type Appearance = Pick<Preferences, 'snapMinutes' | 'blurPixels' | 'glassOpacity'>

export interface Preferences {
  snapMinutes: number
  blurPixels: number
  glassOpacity: number
  wallpaperPath: string | null
  semanticModelEnabled: boolean
  /** The pre-blurred backdrop baked in Rust, so the UI never filters per frame. */
  bakedWallpaperPath: string | null
  llmEnabled: boolean
  llmBaseUrl: string
  llmApiKey: string
  llmModel: string
  accentColor: string
  eventTint: number
  blockRadius: number
  goghPresets: string

}

export type ModelStatus =

  | { state: 'off' }

  | { state: 'loading' }

  | { state: 'ready' }

  | { state: 'failed'; detail: string }

/** What the configured LLM endpoint reports about itself. */
export interface LlmEndpointInfo {
  models: string[]
  /** Formatted balance ("余额：¥12.34"); null when the provider has no such API. */
  balance: string | null
}



/** Where an unnamed record goes, by the hour it started. Opt-in. */

export interface TimeRules {
  enabled: boolean

  /** 00:00–06:00 */
  night: number | null

  /** 06:00–12:00 */
  morning: number | null

  /** 12:00–18:00 */
  afternoon: number | null

  /** 18:00–24:00 */
  evening: number | null

}

export interface DailyTotal {

  /** Local midnight of the day, in epoch milliseconds. */
  dayMs: number

  /** The preset name exactly as gogh stored it, when it had one. */
  sourceName: string | null
  seconds: number

}

export interface RpgProfile {
  mode: 'standalone' | 'habitica'
  habiticaUserId: string | null
  habiticaUsername: string | null
  dayStartHour: number
  hp: number
  maxHp: number
  exp: number
  toNextLevel: number
  gp: number
  lvl: number
  activeBossKey: string
  activeBossName: string
  bossHp: number
  bossMaxHp: number
  lastCronDate: string | null
  autoAllocStrategy: 'manual' | 'mage_int' | 'boss_str' | 'survivor_con' | 'focus_mirror' | string
}

export type RpgAttribute = 'str' | 'int' | 'con' | 'per'

export interface ProjectContract {
  projectId: number
  contractType: 'daily' | 'habit' | 'todo' | 'elective' | 'none'
  targetMinutes: number
  difficulty: number
  weekdaysMask: number
  cloudAlias?: string | null
  attribute: RpgAttribute | string
  boundTaskId?: string | null
  boundTaskText?: string | null
  chunkMinutes: number
}

export interface NamedCount {
  key: string
  count: number
}

export interface CompanionStatus {
  key: string
  name: string
  title: string
  unlockedCount: number
  totalCount: number
  growthPercent: number
}

export interface AvatarLook {
  size: string
  skin: string
  shirt: string
  chair: string | null
  background: string | null
  sleep: boolean
  useCostume: boolean
  hairColor: string
  hairBase: number
  hairBangs: number
  hairMustache: number
  hairBeard: number
  hairFlower: number
  armor: string | null
  head: string | null
  headAccessory: string | null
  eyewear: string | null
  body: string | null
  back: string | null
  weapon: string | null
  shield: string | null
  currentPet: string | null
  currentMount: string | null
  visualBuff: string | null
}

export interface CloudUserStats {
  username: string
  className: string
  hp: number
  maxHp: number
  mp: number
  maxMp: number
  exp: number
  toNextLevel: number
  gp: number
  gems: number
  lvl: number
  dayStart: number
  currentPet: string | null
  currentMount: string | null
  petCount: number
  mountCount: number
  eggCount: number
  potionCount: number
  foodCount: number
  ownedPets: string[]
  eggs: NamedCount[]
  avatar: AvatarLook
  points: number
  statStr: number
  statInt: number
  statCon: number
  statPer: number
  buffStr: number
  buffInt: number
  buffCon: number
  buffPer: number
  autoAllocate: boolean
}

export interface CloudChecklistItem {
  id: string
  text: string
  completed: boolean
}

export interface CloudTask {
  id: string
  alias: string | null
  taskType: 'habit' | 'daily' | 'todo' | 'reward' | string
  text: string
  notes: string
  priority: number
  attribute: string
  value: number
  completed: boolean
  isDue: boolean
  streak: number
  up: boolean
  down: boolean
  counterUp: number
  counterDown: number
  date: string | null
  cost: number
  checklist: CloudChecklistItem[]
}

export interface ClassSpellInfo {
  id: string
  name: string
  mana: number
  unlockLevel: number
  targetType: 'task' | 'party' | 'self' | string
  description: string
  unlocked: boolean
  canCast: boolean
  recommended: boolean
  recommendReason: string | null
  suggestedTargetId: string | null
  suggestedTargetText: string | null
}

export interface StatAllocationAdvice {
  availablePoints: number
  strategy: string
  addStr: number
  addInt: number
  addCon: number
  addPer: number
  rationale: string
  focusAttrMinutes: Record<string, number>
  usedLlm: boolean
}

export interface TaskMatchSuggestion {
  taskId: string
  taskType: string
  taskText: string
  checklistItemId: string | null
  checklistText: string | null
  reason: string
  confidence: number
}

export interface CastSpellResult {
  mp: number
  hp: number
  exp: number
  gp: number
  bossDmg: number
  message: string
}

export interface ScoreReward {
  hp: number
  exp: number
  gp: number
  lvl: number
  questDmg: number
  dropDialog: string | null
}

export interface PartyMemberDamage {
  name: string
  className: string
  lvl: number
  hp: number
  maxHp: number
  mp: number
  maxMp: number
  pendingDamage: number
  currentPet: string | null
  currentMount: string | null
  avatar: AvatarLook
}

export interface PartyQuestInfo {
  partyName: string
  questKey: string | null
  bossHp: number | null
  bossRage: number | null
  active: boolean
  memberCount: number
  members: PartyMemberDamage[]
}

export interface RpgRewardNotice {
  id: number
  headline: string
  detail: string
  bossDmg: number
  dropDialog: string | null
  isCloud: boolean
}

export interface RpgSnapshot {
  profile: RpgProfile
  contracts: ProjectContract[]
  logicalDate: string
  todayMinutes: Record<string, number>
  totalMinutes: Record<string, number>
  completedDailyIds: number[]
  completedTodoIds: number[]
  companion: CompanionStatus
  cloudStats: CloudUserStats | null
  partyQuest: PartyQuestInfo | null
  cloudTasks: CloudTask[]
  spells: ClassSpellInfo[]
  statAdvice: StatAllocationAdvice | null
  lastReward: RpgRewardNotice | null
  pendingCloudSync: number
}

export interface HabiticaAccount {
  userId: string
  username: string
  dayStart: number
}

export interface BackupImportReport {
  projects: number
  blocks: number
}

export interface UpdaterController {
  appVersion: string
  status: 'idle' | 'checking' | 'available' | 'downloading' | 'installing' | 'up-to-date' | 'error'
  availableVersion: string | null
  notes: string | null
  progress: number | null
  message: string
  checkNow: (silent?: boolean) => Promise<void>
  installNow: () => Promise<void>
}

export interface NudgeConfig {
  enabled: boolean
  persona: 'sarcastic' | 'drill' | 'gentle' | 'tactician' | 'custom' | string
  customPrompt: string
  idleMinutes: number
  goghOfflineMinutes: number
  quietStart: number
  quietEnd: number
}

export interface TargetGap {
  projectId: number
  projectName: string
  contractType: string
  doneMinutes: number
  targetMinutes: number
  remainingMinutes: number
}

export interface NudgePayload {
  id: number
  persona: string
  personaLabel: string
  triggerKind: string
  title: string
  message: string
  goghRunning: boolean
  idleMinutes: number
  todayMinutes: number
  targetGaps: TargetGap[]
  usedLlm: boolean
}

export interface Snapshot {
  projects: Project[]
  blocks: Block[]
  pending: Pending[]

  /** gogh's per-day preset totals for days without exact intervals. */
  dailyTotals?: DailyTotal[]

  /** The default project that receives unmatched imports (其他). */
  fallbackProjectId?: number | null
  preferences: Preferences
  capture: { state: string; detail: string }
  shortcut: string
  model?: ModelStatus
  timeRules?: TimeRules
  /** gogh's own timer preset names, for one-click naming. */
  goghPresets?: string[]
  /** The calendar block shown in the completion card. */
  completionBlockId?: number | null
  /** Dual-engine RPG + Habitica snapshot. */
  rpg?: RpgSnapshot
  /** Registry-free Windows startup shortcut status. */
  autostartEnabled?: boolean
  /** AI study persona nudge settings. */
  nudgeConfig?: NudgeConfig
  /** Latest generated nudge payload for the floating nudge window. */
  latestNudge?: NudgePayload | null
  /** Live detection of whether gogh is currently running. */
  goghRunning?: boolean
}



/** A partial edit to a block that already exists on the calendar. */

export interface CompletionEdit {
  id: number

  /** New length in minutes; the end time stays anchored. */
  minutes?: number

  /** Omit to keep the current project; null clears it. */
  projectId?: number | null
  note?: string

}

export interface PendingPlacement {
  id: number
  startMs: number
  minutes: number | null
  projectId: number | null
  note: string

}

export const MINUTE = 60_000

export const UNASSIGNED_COLOR = '#786c63'

const pad = (value: number) => String(value).padStart(2, '0')

export function localDay(date: Date) {
  const start = new Date(date)
  start.setHours(0, 0, 0, 0)
  return start

}

export function nextDay(date: Date) {
  const end = localDay(date)
  end.setDate(end.getDate() + 1)
  return end

}

export function dayKey(date: Date) {
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`

}

export function clock(ms: number) {
  const date = new Date(ms)
  return `${pad(date.getHours())}:${pad(date.getMinutes())}`

}

export function dateTimeInput(ms: number) {
  return `${dayKey(new Date(ms))}T${clock(ms)}`

}

export function parseLocalMinute(value: string) {
  if (!/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}$/.test(value)) return null
  const ms = new Date(value).getTime()
  return Number.isFinite(ms) && dateTimeInput(ms) === value ? ms : null

}

export function minuteNow() {
  return Math.floor(Date.now() / MINUTE) * MINUTE

}

export function minutesBetween(startMs: number, endMs: number) {
  return Math.round((endMs - startMs) / MINUTE)

}

export function durationLabel(minutes: number) {
  const hours = Math.floor(minutes / 60)
  const remainder = minutes % 60
  if (hours === 0) return `${remainder}m`
  return remainder === 0 ? `${hours}h` : `${hours}h ${remainder}m`

}

export function normalizeHex(value: string) {
  const hex = value.trim().replace(/^#/, '')
  if (/^[\da-f]{6}$/i.test(hex)) return `#${hex.toLowerCase()}`
  if (/^[\da-f]{3}$/i.test(hex)) {
    return `#${hex.toLowerCase().split('').map((character) => character.repeat(2)).join('')}`

  }
  return null

}

export function projectColor(project: Project | undefined) {
  return (project && normalizeHex(project.color)) || UNASSIGNED_COLOR

}

export function adjacentBlocks(block: Block, blocks: Block[]) {
  return blocks

    .filter((candidate) => candidate.id !== block.id && (
      candidate.endMs === block.startMs || candidate.startMs === block.endMs

    ))

    .sort((a, b) => a.startMs - b.startMs || a.id - b.id)

}

export function clipBlocks(blocks: Block[], startMs: number, endMs: number) {
  return blocks

    .filter((block) => block.startMs < endMs && block.endMs > startMs && block.startMs < block.endMs)

    .slice()

    .sort((a, b) => a.startMs - b.startMs || a.endMs - b.endMs || a.id - b.id)

    .map((block) => ({

      ...block,
      startMs: Math.max(block.startMs, startMs),
      endMs: Math.min(block.endMs, endMs),

    }))

}

export function projectTotals(blocks: Block[]) {
  const totals = new Map<number | null, number>()
  for (const block of blocks) {
    const minutes = minutesBetween(block.startMs, block.endMs)
    totals.set(block.projectId, (totals.get(block.projectId) ?? 0) + minutes)

  }
  return totals

}

export type SummaryPeriod = 'day' | 'week' | 'month' | 'year' | 'custom'

function formatBlockLine(block: Block, dayEndMs: number, projectName: (id: number | null) => string) {
  const end = block.endMs >= dayEndMs ? '24:00' : clock(block.endMs)
  const project = projectName(block.projectId)
  // The gogh timer name is a finer label than the project: a block may be unassigned
  // while its timer clearly said 数学. Keep it whenever it adds information.
  const source = block.sourceName?.trim()
  const label = source && source !== project ? `${project}（gogh：${source}）` : project
  const lines = [`- ${clock(block.startMs)}–${end} · ${label} · ${humanMinutes(minutesBetween(block.startMs, block.endMs))}`]
  const note = block.note.replace(/\s*[\r\n\u2028\u2029]+\s*/g, ' ').trim()
  if (note) lines.push(`  备注：${note}`)
  return lines.join('\n')
}

export function formatPeriodSummary(
  view: SummaryPeriod,
  start: Date,
  end: Date,
  blocks: Block[],
  projects: Project[],
) {
  const startDay = localDay(start)
  const endDay = localDay(end)
  const startMs = startDay.getTime()
  const endMs = endDay.getTime()
  const clipped = clipBlocks(blocks, startMs, endMs)
  const names = new Map(projects.map((project) => [project.id, project.name]))
  const projectName = (id: number | null) => id === null ? '未分类' : names.get(id) ?? '未分类'
  const totalMinutes = clipped.reduce((sum, block) => sum + minutesBetween(block.startMs, block.endMs), 0)

  if (view === 'day') {
    const rows = clipped.map((block) => formatBlockLine(block, endMs, projectName))
    const totals = Array.from(projectTotals(clipped), ([id, minutes]) => `- ${projectName(id)}：${humanMinutes(minutes)}`)
    return [
      `# ${dayKey(startDay)} 专注日报`,
      '',
      `**总专注时长**：${humanMinutes(totalMinutes)}（共 ${clipped.length} 个时段）`,
      '',
      ...(rows.length ? ['## 时段明细', ...rows] : ['当日暂无专注时段。']),
      ...(totals.length ? ['', '## 项目汇总', ...totals] : []),
    ].join('\n').trimEnd()
  }

  const totals = Array.from(projectTotals(clipped))
    .sort((a, b) => b[1] - a[1])
    .map(([id, minutes]) => `- ${projectName(id)}：${humanMinutes(minutes)}`)

  if (view === 'year') {
    const year = startDay.getFullYear()
    let activeDays = 0
    const monthLines: string[] = []
    for (let month = 0; month < 12; month += 1) {
      const mStart = localDay(new Date(year, month, 1))
      const mEnd = localDay(new Date(year, month + 1, 1))
      const mBlocks = clipBlocks(clipped, mStart.getTime(), mEnd.getTime())
      if (mBlocks.length === 0) continue
      let mActive = 0
      for (let day = new Date(mStart); day.getTime() < mEnd.getTime(); day = nextDay(day)) {
        const dStart = day.getTime()
        const dEnd = nextDay(day).getTime()
        if (mBlocks.some((block) => block.startMs < dEnd && block.endMs > dStart)) mActive += 1
      }
      activeDays += mActive
      const mMinutes = mBlocks.reduce((sum, block) => sum + minutesBetween(block.startMs, block.endMs), 0)
      monthLines.push(`- ${year}-${pad(month + 1)}：${humanMinutes(mMinutes)}（${mBlocks.length} 个时段，活跃 ${mActive} 天）`)
    }
    const stats = clipped.length > 0
      ? `**总专注时长**：${humanMinutes(totalMinutes)}（共 ${clipped.length} 个时段，活跃 ${activeDays} 天）`
      : '**总专注时长**：0 分钟（共 0 个时段）'
    return [
      `# ${year} 年专注年报`,
      '',
      stats,
      '',
      ...(totals.length ? ['## 项目汇总', ...totals, ''] : []),
      ...(monthLines.length ? ['## 月度汇总', ...monthLines] : ['本年暂无专注时段。']),
    ].join('\n').trimEnd()
  }

  const weekdayNames = ['日', '一', '二', '三', '四', '五', '六']
  const daySections: string[] = []
  let activeDays = 0
  for (let day = new Date(startDay); day.getTime() < endMs; day = nextDay(day)) {
    const dStart = day.getTime()
    const dEnd = nextDay(day).getTime()
    const dayBlocks = clipBlocks(clipped, dStart, dEnd)
    if (dayBlocks.length === 0) continue
    activeDays += 1
    const dayMinutes = dayBlocks.reduce((sum, block) => sum + minutesBetween(block.startMs, block.endMs), 0)
    daySections.push(
      `### ${dayKey(day)}（周${weekdayNames[day.getDay()]}） · ${humanMinutes(dayMinutes)}`,
      ...dayBlocks.map((block) => formatBlockLine(block, dEnd, projectName)),
      '',
    )
  }
  const lastDay = new Date(endMs - 1)
  const heading = view === 'week'
    ? `${dayKey(startDay)} 至 ${dayKey(lastDay)} 专注周报`
    : view === 'month'
      ? `${startDay.getFullYear()}-${pad(startDay.getMonth() + 1)} 专注月报`
      : `${dayKey(startDay)} 至 ${dayKey(lastDay)} 专注报告`
  const emptyText = view === 'week'
    ? '本周暂无专注时段。'
    : view === 'month'
      ? '本月暂无专注时段。'
      : '该时间段内暂无专注时段。'
  const stats = clipped.length > 0
    ? `**总专注时长**：${humanMinutes(totalMinutes)}（共 ${clipped.length} 个时段，活跃 ${activeDays} 天）`
    : '**总专注时长**：0 分钟（共 0 个时段）'
  return [
    `# ${heading}`,
    '',
    stats,
    '',
    ...(totals.length ? ['## 项目汇总', ...totals, ''] : []),
    ...(daySections.length ? ['## 每日明细', ...daySections] : [emptyText]),
  ].join('\n').trimEnd()
}

export function formatDailySummary(day: Date, blocks: Block[], projects: Project[]) {
  const start = localDay(day)
  return formatPeriodSummary('day', start, nextDay(start), blocks, projects)
}

/** Readable Chinese duration for the copied daily report. */
function humanMinutes(minutes: number) {
  const hours = Math.floor(minutes / 60)
  const remainder = minutes % 60
  if (hours === 0) return `${remainder} 分钟`
  if (remainder === 0) return `${hours} 小时`
  return `${hours} 小时 ${remainder} 分钟`
}

export function errorMessage(error: unknown) {
  if (typeof error === 'string') return error
  if (error instanceof Error) return error.message
  return 'The change could not be completed.'
}
