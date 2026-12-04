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

export function formatDailySummary(day: Date, blocks: Block[], projects: Project[]) {
  const start = localDay(day)
  const endMs = nextDay(start).getTime()
  const clipped = clipBlocks(blocks, start.getTime(), endMs)
  const names = new Map(projects.map((project) => [project.id, project.name]))
  const projectName = (id: number | null) => id === null ? '未分类' : names.get(id) ?? '未分类'
  const totalMinutes = clipped.reduce((sum, block) => sum + minutesBetween(block.startMs, block.endMs), 0)
  const rows = clipped.map((block) => {
    const end = block.endMs >= endMs ? '24:00' : clock(block.endMs)
    const project = projectName(block.projectId)
    // The gogh timer name is a finer label than the project: a block may be unassigned
    // while its timer clearly said 数学. Keep it whenever it adds information.
    const source = block.sourceName?.trim()
    const label = source && source !== project ? `${project}（gogh：${source}）` : project
    const lines = [`- ${clock(block.startMs)}–${end} · ${label} · ${humanMinutes(minutesBetween(block.startMs, block.endMs))}`]
    const note = block.note.replace(/\s*[\r\n\u2028\u2029]+\s*/g, ' ').trim()
    if (note) lines.push(`  备注：${note}`)
    return lines.join('\n')
  })
  const totals = Array.from(projectTotals(clipped), ([id, minutes]) => `- ${projectName(id)}：${humanMinutes(minutes)}`)
  return [
    `# ${dayKey(start)} 专注日报`,
    '',
    `**总专注时长**：${humanMinutes(totalMinutes)}（共 ${clipped.length} 个时段）`,
    '',
    ...(rows.length ? ['## 时段明细', ...rows] : ['今日暂无专注时段。']),
    ...(totals.length ? ['', '## 项目汇总', ...totals] : []),
  ].join('\n').trimEnd()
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

export interface DailyTotal {
  /** Local midnight of the day, in epoch milliseconds. */
  dayMs: number
  /** The preset name exactly as gogh stored it, when it had one. */
  sourceName: string | null
  seconds: number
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
