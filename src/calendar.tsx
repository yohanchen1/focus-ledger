import {
  ArrowDownToLine, ChevronLeft, ChevronRight, Clock3, Coins, Download, Gem, GripVertical,
  PawPrint, Plus, RefreshCw, Search, Shield, ShieldCheck, Sparkles, Swords, Timer, Undo2, Users, X,
} from 'lucide-react'
import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import { BlockEditor, blockTimeRange, type BlockEditorTarget, type UndoEntry } from './block-editor'
import { bridge } from './bridge'
import {
  clipBlocks, dayKey, durationLabel, errorMessage, localDay, MINUTE, minuteNow,
  minutesBetween, nextDay, projectColor, projectTotals, type Appearance, type Block, type Pending,
  type Snapshot, type UpdaterController,
} from './ledger'
import { HabiticaAvatar, getClassMeta } from './habitica-avatar'
import { ReportCopyMenu } from './report-popover'
import { Brand, Button, type NoticeData } from './ui'
import { Settings, type SettingsTab } from './settings'
import { TimeGrid } from './time-grid'
import { t } from './i18n'

const dateFormat = new Intl.DateTimeFormat('zh-CN', { month: 'long', day: 'numeric', year: 'numeric' })
const weekFormat = new Intl.DateTimeFormat('zh-CN', { month: 'short', day: 'numeric', year: 'numeric' })
const monthFormat = new Intl.DateTimeFormat('zh-CN', { month: 'long', year: 'numeric' })
const weekdayShort = ['一', '二', '三', '四', '五', '六', '日']
type CalendarView = 'day' | 'week' | 'month' | 'year'

interface CalendarProps {
  snapshot: Snapshot
  updater: UpdaterController
  onRefresh: () => Promise<void>
  onNotice: (notice: NoticeData) => void
  onPreview: (appearance: Appearance | null) => void
}

function ContractRing({ ratio, done, color }: { ratio: number; done: boolean; color: string }) {
  if (done) {
    return <ShieldCheck className="contract-shield" aria-label="今日契约已达成" />
  }
  const r = 6.5
  const c = 2 * Math.PI * r
  const clamped = Math.max(0, Math.min(1, ratio))
  return (
    <svg className="contract-ring" viewBox="0 0 18 18" aria-hidden="true">
      <circle cx="9" cy="9" r={r} className="contract-ring-bg" />
      <circle
        cx="9" cy="9" r={r}
        className="contract-ring-fg"
        style={{ stroke: color, strokeDasharray: `${c}`, strokeDashoffset: `${c * (1 - clamped)}` }}
      />
    </svg>
  )
}

const RailAppearanceSliders = memo(function RailAppearanceSliders({
  snapMinutes,
  blurPixels,
  glassOpacity,
  onPreview,
  onRefresh,
  onError,
}: {
  snapMinutes: number
  blurPixels: number
  glassOpacity: number
  onPreview: (appearance: Appearance | null) => void
  onRefresh: () => Promise<void>
  onError: (reason: unknown) => void
}) {
  const [blur, setBlur] = useState(blurPixels)
  const [opacity, setOpacity] = useState(glassOpacity)
  const saveTimer = useRef<number | undefined>(undefined)

  useEffect(() => {
    setBlur(blurPixels)
    setOpacity(glassOpacity)
  }, [blurPixels, glassOpacity])

  useEffect(() => () => window.clearTimeout(saveTimer.current), [])

  function scheduleSave(nextBlur: number, nextOpacity: number) {
    const next: Appearance = { snapMinutes, blurPixels: nextBlur, glassOpacity: nextOpacity }
    onPreview(next)
    window.clearTimeout(saveTimer.current)
    saveTimer.current = window.setTimeout(() => {
      bridge.savePreferences(next)
        .then(async () => {
          await onRefresh()
          onPreview(null)
        })
        .catch(onError)
    }, 400)
  }

  return (
    <>
      <label className="rail-slider">
        <span>{t('Wallpaper blur')}<output>{blur}px</output></span>
        <input
          type="range"
          min={0}
          max={40}
          value={blur}
          onChange={(event) => {
            const nextBlur = Number(event.target.value)
            setBlur(nextBlur)
            scheduleSave(nextBlur, opacity)
          }}
        />
      </label>
      <label className="rail-slider">
        <span>{t('Glass opacity')}<output>{opacity}%</output></span>
        <input
          type="range"
          min={20}
          max={95}
          value={opacity}
          onChange={(event) => {
            const nextOpacity = Number(event.target.value)
            setOpacity(nextOpacity)
            scheduleSave(blur, nextOpacity)
          }}
        />
      </label>
    </>
  )
})

export function Calendar({ snapshot, updater, onRefresh, onNotice, onPreview }: CalendarProps) {
  const { blocks, projects, pending, preferences, capture, shortcut, rpg } = snapshot
  const addButton = useRef<HTMLButtonElement>(null)
  const dateJumpInput = useRef<HTMLInputElement>(null)
  const editorSequence = useRef(0)
  const [editor, setEditor] = useState<{ target: BlockEditorTarget; key: number; anchor: DOMRect } | null>(null)
  const [importing, setImporting] = useState(false)
  const [reclassifying, setReclassifying] = useState(false)
  const [rpgSyncing, setRpgSyncing] = useState(false)
  const [railCollapsed, setRailCollapsed] = useState(false)
  const [view, setView] = useState<CalendarView>('day')
  const [cursor, setCursor] = useState(() => localDay(new Date()))
  const [projectFilter, setProjectFilter] = useState<number | 'unassigned' | null>(null)
  const [searchQuery, setSearchQuery] = useState('')
  const [undoStack, setUndoStack] = useState<UndoEntry[]>([])
  const [undoing, setUndoing] = useState(false)
  const [settingsOpen, setSettingsOpen] = useState(false)
  const [settingsTab, setSettingsTab] = useState<SettingsTab>('appearance')
  function openSettings(tab: SettingsTab = 'appearance') {
    setSettingsTab(tab)
    setSettingsOpen(true)
  }
  // How many event name rows fit inside one month cell at the current window size.
  const monthCellsRef = useRef<HTMLDivElement>(null)
  const [monthCapacity, setMonthCapacity] = useState(3)

  const describeError = useCallback((reason: unknown) => {
    onNotice({ text: errorMessage(reason), isError: true })
  }, [onNotice])

  /** The day columns the grid renders for the current view and cursor. */
  const days = useMemo(() => {
    if (view === 'day') return [cursor]
    const start = localDay(cursor)
    // Monday-first week.
    const offset = (start.getDay() + 6) % 7
    start.setDate(start.getDate() - offset)
    return Array.from({ length: 7 }, (_, index) => {
      const day = new Date(start)
      day.setDate(start.getDate() + index)
      return day
    })
  }, [cursor, view])

  const period = useMemo(() => {
    if (view === 'month') {
      const start = localDay(new Date(cursor.getFullYear(), cursor.getMonth(), 1))
      const end = new Date(cursor.getFullYear(), cursor.getMonth() + 1, 1)
      return { start, end }
    }
    if (view === 'year') {
      return {
        start: localDay(new Date(cursor.getFullYear(), 0, 1)),
        end: new Date(cursor.getFullYear() + 1, 0, 1),
      }
    }
    return { start: days[0], end: nextDay(days[days.length - 1]) }
  }, [cursor, days, view])

  const projectsById = useMemo(() => new Map(projects.map((item) => [item.id, item])), [projects])

  /** One entry per block, described once so the grid and the chips agree. */
  const describe = useCallback((block: Block) => {
    const project = block.projectId !== null ? projectsById.get(block.projectId) : undefined
    // The block shows the SESSION name, never the project name: the project is a
    // grouping label and belongs in the editor. A gogh record without a name stays
    // 未命名 even after a project is assigned.
    const title = block.sourceName?.trim() || (block.isImported ? t('未命名') : t('手动记录'))
    const color = project ? projectColor(project) : block.sourceColor || projectColor(undefined)
    return { title, color, unnamed: block.isImported === true && !block.sourceName }
  }, [projectsById])

  // Month cells share one row height, so one measurement per resize is enough. The
  // fixed header (date + total rows, gaps, padding) costs ≈50px; each name row is
  // 14px line + 2px gap.
  useEffect(() => {
    if (view !== 'month') return
    const grid = monthCellsRef.current
    if (!grid) return
    const measure = () => {
      const cell = grid.querySelector<HTMLElement>('.month-cell')
      if (!cell) return
      const capacity = Math.max(0, Math.min(4, Math.floor((cell.clientHeight - 50) / 16)))
      setMonthCapacity((current) => current === capacity ? current : capacity)
    }
    measure()
    const observer = new ResizeObserver(measure)
    observer.observe(grid)
    return () => observer.disconnect()
  }, [view])

  const closeEditor = useCallback(() => {
    setEditor(null)
  }, [])

  const openEditor = useCallback((target: BlockEditorTarget, position: HTMLElement | MouseEvent) => {
    const original = position instanceof HTMLElement ? position : null
    const rect = original?.getBoundingClientRect()
      ?? new DOMRect((position as MouseEvent).clientX, (position as MouseEvent).clientY, 1, 1)
    editorSequence.current += 1
    setEditor({ target, key: editorSequence.current, anchor: rect })
  }, [])

  const openBlock = useCallback((block: Block, anchor: HTMLElement) => {
    openEditor({ kind: 'existing', id: block.id }, anchor)
  }, [openEditor])

  const pushUndo = useCallback((entry: UndoEntry) => {
    setUndoStack((prev) => [...prev.slice(-19), entry])
  }, [])

  const performUndo = useCallback(async () => {
    if (undoing || undoStack.length === 0) return
    const entry = undoStack[undoStack.length - 1]
    setUndoing(true)
    try {
      if (entry.kind === 'restore-block') {
        const b = entry.before
        await bridge.saveBlock({ ...b, name: b.sourceName ?? null })
      } else if (entry.kind === 'recreate-block') {
        const b = entry.block
        await bridge.saveBlock({
          id: null,
          startMs: b.startMs,
          endMs: b.endMs,
          projectId: b.projectId,
          note: b.note,
          name: b.sourceName ?? null,
        })
      } else if (entry.kind === 'unmerge') {
        await bridge.deleteBlock(entry.mergedId)
        for (const part of [entry.first, entry.second]) {
          await bridge.saveBlock({
            id: null,
            startMs: part.startMs,
            endMs: part.endMs,
            projectId: part.projectId,
            note: part.note,
            name: part.sourceName ?? null,
          })
        }
      }
      setUndoStack((prev) => prev.slice(0, -1))
      await onRefresh()
      onNotice({ text: `已撤销：${entry.label}` })
    } catch (reason) {
      describeError(reason)
    } finally {
      setUndoing(false)
    }
  }, [undoing, undoStack, onRefresh, onNotice])

  function openManual() {
    const step = preferences.snapMinutes * MINUTE
    const now = minuteNow()
    const startMs = dayKey(cursor) === dayKey(new Date(now))
      ? Math.floor(now / step) * step
      : new Date(cursor).setHours(9, 0, 0, 0)
    if (addButton.current) openEditor({ kind: 'new', startMs, endMs: startMs + 30 * MINUTE }, addButton.current)
  }

  const moveBlock = useCallback(async (block: Block, startMs: number, endMs: number) => {
    const before = { ...block }
    try {
      await bridge.saveBlock({ ...block, startMs, endMs })
      pushUndo({ kind: 'restore-block', label: '移动/拉伸时段', before })
      await onRefresh()
    } catch (reason) {
      describeError(reason)
    }
  }, [describeError, onRefresh, pushUndo])

  const createAt = useCallback((startMs: number, endMs: number, anchor: HTMLElement) => {
    openEditor({ kind: 'new', startMs, endMs }, anchor)
  }, [openEditor])

  async function importHistory() {
    if (importing) return
    setImporting(true)
    try {
      const report = await bridge.importGoghHistory()
      await onRefresh()
      onNotice({ text: report.intervals > 0 ? t('已导入 {n} 个 gogh 专注时段。', { n: report.intervals }) : t('没有新的 gogh 时段可导入。') })
    } catch (reason) {
      describeError(reason)
    } finally {
      setImporting(false)
    }
  }

  async function reclassifyPeriod() {
    if (reclassifying) return
    setReclassifying(true)
    try {
      const count = await bridge.reclassifyFallbackBlocks(period.start.getTime(), period.end.getTime())
      await onRefresh()
      onNotice({
        text: count > 0
          ? `已重新归类当前周期内的 ${count} 个时段。`
          : '当前周期内没有可重新归类的“其他”时段。',
      })
    } catch (reason) {
      describeError(reason)
    } finally {
      setReclassifying(false)
    }
  }

  async function syncRpgNow() {
    if (rpgSyncing) return
    setRpgSyncing(true)
    try {
      const reward = await bridge.rpgSyncNow()
      await onRefresh()
      onNotice({
        text: reward ? `${reward.headline} ${reward.detail}` : 'RPG 契约与状态已同步。',
      })
    } catch (reason) {
      describeError(reason)
    } finally {
      setRpgSyncing(false)
    }
  }

  function openPending(session: Pending, element: HTMLElement) {
    openEditor({ kind: 'new', startMs: session.startMs, endMs: session.endMs, pending: session }, element)
  }

  const shift = useCallback((direction: -1 | 1) => {
    setCursor((current) => {
      const next = new Date(current)
      if (view === 'day') next.setDate(next.getDate() + direction)
      else if (view === 'week') next.setDate(next.getDate() + direction * 7)
      else if (view === 'month') next.setMonth(next.getMonth() + direction)
      else next.setFullYear(next.getFullYear() + direction)
      return localDay(next)
    })
  }, [view])

  // Global keyboard shortcuts for fast navigation & Ctrl+Z undo.
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.isComposing || event.keyCode === 229) return
      const target = event.target as HTMLElement | null
      const inField = Boolean(target?.closest('input, textarea, select, [contenteditable="true"]'))
      if ((event.ctrlKey || event.metaKey) && !event.shiftKey && event.key.toLowerCase() === 'z' && !inField && !editor) {
        if (undoStack.length > 0) {
          event.preventDefault()
          void performUndo()
        }
        return
      }
      if (inField || editor || event.ctrlKey || event.metaKey || event.altKey) return
      if (event.key === 'ArrowLeft') { event.preventDefault(); shift(-1) }
      else if (event.key === 'ArrowRight') { event.preventDefault(); shift(1) }
      else if (event.key.toLowerCase() === 't') { event.preventDefault(); setCursor(localDay(new Date())) }
      else if (event.key.toLowerCase() === 'd') { event.preventDefault(); setView('day') }
      else if (event.key.toLowerCase() === 'w') { event.preventDefault(); setView('week') }
      else if (event.key.toLowerCase() === 'm') { event.preventDefault(); setView('month') }
      else if (event.key.toLowerCase() === 'y') { event.preventDefault(); setView('year') }
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [editor, performUndo, shift, undoStack.length])

  const spanDays = Math.max(1, Math.round((period.end.getTime() - period.start.getTime()) / 86_400_000))
  const lastDay = new Date(period.end.getTime() - 1)
  const title = view === 'year' ? String(cursor.getFullYear())
    : view === 'month' ? monthFormat.format(cursor)
      : view === 'week' ? weekFormat.formatRange(period.start, lastDay)
        : dateFormat.format(cursor)

  // Filtered blocks for search query & project filter.
  const normalizedQuery = searchQuery.trim().toLowerCase()
  const filteredBlocks = useMemo(() => {
    if (projectFilter === null && !normalizedQuery) return blocks
    return blocks.filter((block) => {
      if (projectFilter === 'unassigned' && block.projectId !== null) return false
      if (typeof projectFilter === 'number' && block.projectId !== projectFilter) return false
      if (normalizedQuery) {
        const projectName = projects.find((item) => item.id === block.projectId)?.name ?? ''
        const haystack = `${block.sourceName ?? ''} ${block.note} ${projectName}`.toLowerCase()
        if (!haystack.includes(normalizedQuery)) return false
      }
      return true
    })
  }, [blocks, normalizedQuery, projectFilter, projects])

  // Side rail summary follows the active calendar period, aligned with gogh daily totals.
  const nowDay = localDay(new Date())
  const nowMs = nowDay.getTime()
  const isCurrentPeriod = nowMs >= period.start.getTime() && nowMs < period.end.getTime()
  const summaryTitle = view === 'day'
    ? (isCurrentPeriod ? t('今日专注') : `当日专注 · ${dayKey(period.start)}`)
    : view === 'week'
      ? (isCurrentPeriod ? '本周专注' : '该周专注')
      : view === 'month'
        ? (isCurrentPeriod ? '本月专注' : '该月专注')
        : (isCurrentPeriod ? '本年专注' : '该年专注')

  const periodTotals = useMemo(
    () => projectTotals(clipBlocks(blocks, period.start.getTime(), period.end.getTime())),
    [blocks, period.start, period.end],
  )
  const periodTotal = Array.from(periodTotals.values()).reduce((sum, value) => sum + value, 0)
  const periodLegend = [
    ...projects.map((project) => ({ id: project.id, name: project.name, emoji: project.emoji, color: projectColor(project) })),
    ...(periodTotals.has(null) ? [{ id: null, name: t('未命名'), emoji: '', color: projectColor(undefined) }] : []),
  ]
  const contractsByProject = useMemo(() => {
    const map = new Map<number, NonNullable<Snapshot['rpg']>['contracts'][number]>()
    for (const c of rpg?.contracts ?? []) map.set(c.projectId, c)
    return map
  }, [rpg?.contracts])
  const completedDailySet = useMemo(() => new Set(rpg?.completedDailyIds ?? []), [rpg?.completedDailyIds])

  const periodDaily = useMemo(() => {
    const start = period.start.getTime()
    const end = period.end.getTime()
    return snapshot.dailyTotals
      ?.filter((entry) => entry.dayMs >= start && entry.dayMs < end)
      .reduce((groups, entry) => {
        const key = entry.sourceName ?? t('未命名')
        const group = groups.get(key) ?? { seconds: 0, days: new Set<string>() }
        group.seconds += entry.seconds
        group.days.add(dayKey(new Date(entry.dayMs)))
        groups.set(key, group)
        return groups
      }, new Map<string, { seconds: number; days: Set<string> }>())
  }, [snapshot.dailyTotals, period.start, period.end])

  /** Month cells, computed once per period instead of per frame. */
  const monthCells = useMemo(() => {
    if (view !== 'month') return []
    const cells: { date: Date; blocks: Block[]; minutes: number }[] = []
    const start = localDay(period.start)
    const lead = (start.getDay() + 6) % 7
    const first = new Date(start)
    first.setDate(first.getDate() - lead)
    const total = Math.ceil((spanDays + lead) / 7) * 7
    for (let index = 0; index < total; index += 1) {
      const date = new Date(first)
      date.setDate(first.getDate() + index)
      const dayStart = date.getTime()
      const dayEnd = nextDay(date).getTime()
      const clippedDay = clipBlocks(filteredBlocks, dayStart, dayEnd)
      const minutes = clippedDay.reduce((sum, block) => sum + minutesBetween(block.startMs, block.endMs), 0)
      cells.push({ date, blocks: clippedDay, minutes })
    }
    return cells
  }, [filteredBlocks, period.start, spanDays, view])

  const dayHeaderTotals = useMemo(() => {
    if (view !== 'day' && view !== 'week') return []
    return days.map((day) => {
      const clipped = clipBlocks(filteredBlocks, day.getTime(), nextDay(day).getTime())
      return clipped.reduce((sum, block) => sum + minutesBetween(block.startMs, block.endMs), 0)
    })
  }, [days, filteredBlocks, view])

  const visibleMonth = cursor.getMonth()
  const visibleYear = cursor.getFullYear()

  const yearMonthTotals = useMemo(() => {
    if (view !== 'year') return []
    return Array.from({ length: 12 }, (_, month) => {
      const monthStart = localDay(new Date(visibleYear, month, 1)).getTime()
      const monthEnd = new Date(visibleYear, month + 1, 1).getTime()
      const clipped = clipBlocks(filteredBlocks, monthStart, monthEnd)
      return clipped.reduce((sum, block) => sum + minutesBetween(block.startMs, block.endMs), 0)
    })
  }, [filteredBlocks, view, visibleYear])

  return (
    <div className="desktop-shell">
      <header className="masthead">
        <Brand />
        <div className="masthead-actions">
          {(updater.status === 'available' || updater.status === 'downloading' || updater.status === 'installing') && (
            <Button
              variant="default"
              size="sm"
              className="update-pill"
              disabled={updater.status !== 'available'}
              title={updater.notes ?? updater.message}
              onClick={() => void updater.installNow()}
            >
              <ArrowDownToLine />
              {updater.status === 'available'
                ? `更新 v${updater.availableVersion}`
                : updater.status === 'downloading'
                  ? (updater.progress !== null ? `下载中 ${updater.progress}%` : '下载更新…')
                  : '正在重启…'}
            </Button>
          )}
          <Button variant="outline" onClick={() => void bridge.showCard().catch(describeError)}>
            <Timer /> {t('Focus card')} {shortcut && <kbd className="tray-shortcut">{shortcut}</kbd>}
          </Button>
          <Settings
            snapshot={snapshot}
            updater={updater}
            open={settingsOpen}
            initialTab={settingsTab}
            onOpenChange={(next) => {
              setSettingsOpen(next)
              if (!next) setSettingsTab('appearance')
            }}
            onRefresh={onRefresh}
            onNotice={onNotice}
            onPreview={onPreview}
          />
        </div>
      </header>
      <main className={railCollapsed ? 'workspace rail-collapsed' : 'workspace'}>
        <aside className="workspace-rail">
          {rpg && (
            <section className="glass rail-rpg" aria-label="RPG 激励状态">
              {rpg.profile.mode === 'habitica' && rpg.cloudStats ? (() => {
                const cls = getClassMeta(rpg.cloudStats.className)
                return (
                  <div className="rpg-rail-hero">
                    <button
                      type="button"
                      className="rail-avatar-btn"
                      title="点击查看角色穿搭、宠物与小队详情"
                      onClick={() => openSettings('habitica')}
                    >
                      <HabiticaAvatar look={rpg.cloudStats.avatar} scale={0.54} />
                    </button>
                    <div className="rpg-rail-identity">
                      <div className="rpg-rail-name-row">
                        <strong title={rpg.cloudStats.username}>{rpg.cloudStats.username || rpg.profile.habiticaUsername || 'Habitica'}</strong>
                        <button
                          type="button"
                          className="rpg-icon-btn"
                          title="立即对账并刷新状态"
                          disabled={rpgSyncing}
                          onClick={() => void syncRpgNow()}
                        >
                          <RefreshCw className={rpgSyncing ? 'spin' : undefined} />
                        </button>
                      </div>
                      <div className="rpg-rail-badges">
                        <span className="rpg-level">Lv.{rpg.profile.lvl}</span>
                        <span className="rpg-class-pill" style={{ '--cls-tint': cls.tint } as CSSProperties}>{cls.label}</span>
                      </div>
                      <div className="rpg-rail-currencies">
                        <span className="rpg-gp" title="金币">
                          <Coins aria-hidden="true" /> {rpg.profile.gp.toFixed(1)}
                        </span>
                        <span className="rpg-gem" title="宝石">
                          <Gem aria-hidden="true" /> {rpg.cloudStats.gems}
                        </span>
                      </div>
                    </div>
                  </div>
                )
              })() : (
                <div className="rpg-head">
                  <span className="rpg-level">Lv.{rpg.profile.lvl}</span>
                  <span className="rpg-mode" data-cloud={rpg.profile.mode === 'habitica' || undefined}>
                    {rpg.profile.mode === 'habitica' ? (rpg.profile.habiticaUsername || 'Habitica') : '单机养成'}
                  </span>
                  <span className="rpg-gp" title="金币">
                    <Coins aria-hidden="true" /> {rpg.profile.gp.toFixed(1)}
                  </span>
                  <button
                    type="button"
                    className="rpg-icon-btn"
                    title="立即对账并刷新状态"
                    disabled={rpgSyncing}
                    onClick={() => void syncRpgNow()}
                  >
                    <RefreshCw className={rpgSyncing ? 'spin' : undefined} />
                  </button>
                </div>
              )}
              <div className="rpg-bars">
                <div className="rpg-bar-row" title={`生命值 ${rpg.profile.hp.toFixed(1)} / ${rpg.profile.maxHp}`}>
                  <span>HP</span>
                  <div className="rpg-track"><div className="rpg-fill rpg-hp" style={{ width: `${Math.min(100, (rpg.profile.hp / Math.max(1, rpg.profile.maxHp)) * 100)}%` }} /></div>
                  <small>{Math.round(rpg.profile.hp)}/{Math.round(rpg.profile.maxHp)}</small>
                </div>
                <div className="rpg-bar-row" title={`经验值 ${rpg.profile.exp.toFixed(0)} / ${rpg.profile.toNextLevel.toFixed(0)}`}>
                  <span>XP</span>
                  <div className="rpg-track"><div className="rpg-fill rpg-xp" style={{ width: `${Math.min(100, (rpg.profile.exp / Math.max(1, rpg.profile.toNextLevel)) * 100)}%` }} /></div>
                  <small>{Math.round(rpg.profile.exp)}/{Math.round(rpg.profile.toNextLevel)}</small>
                </div>
                {rpg.profile.mode === 'habitica' && rpg.cloudStats && (
                  <div className="rpg-bar-row" title={`法力值 ${rpg.cloudStats.mp.toFixed(0)} / ${rpg.cloudStats.maxMp.toFixed(0)}`}>
                    <span>MP</span>
                    <div className="rpg-track"><div className="rpg-fill rpg-mp" style={{ width: `${Math.min(100, (rpg.cloudStats.mp / Math.max(1, rpg.cloudStats.maxMp)) * 100)}%` }} /></div>
                    <small>{Math.round(rpg.cloudStats.mp)}/{Math.round(rpg.cloudStats.maxMp)}</small>
                  </div>
                )}
                {rpg.profile.mode === 'standalone' ? (
                  <div className="rpg-bar-row" title={`单机 Boss：${rpg.profile.activeBossName} (${rpg.profile.bossHp.toFixed(0)} / ${rpg.profile.bossMaxHp.toFixed(0)})`}>
                    <span>BOSS</span>
                    <div className="rpg-track"><div className="rpg-fill rpg-boss" style={{ width: `${Math.min(100, (rpg.profile.bossHp / Math.max(1, rpg.profile.bossMaxHp)) * 100)}%` }} /></div>
                    <small>{Math.round(rpg.profile.bossHp)}/{Math.round(rpg.profile.bossMaxHp)}</small>
                  </div>
                ) : rpg.partyQuest?.active && rpg.partyQuest.bossHp !== null && (
                  <div className="rpg-bar-row" title={`小队 ${rpg.partyQuest.partyName} · Boss 剩余血量`}>
                    <span>副本</span>
                    <div className="rpg-track"><div className="rpg-fill rpg-boss" style={{ width: '100%' }} /></div>
                    <small>{Math.round(rpg.partyQuest.bossHp)}</small>
                  </div>
                )}
              </div>
              <div className="rpg-meta-strip">
                <span className="rpg-meta-item" title={rpg.profile.mode === 'habitica' ? '当前出战宠物' : `本地伴侣：${rpg.companion.name}`}>
                  <PawPrint aria-hidden="true" />
                  <span>
                    {rpg.profile.mode === 'habitica'
                      ? (rpg.cloudStats?.petCount ? `${rpg.cloudStats.petCount} 宠` : '宠物栏')
                      : rpg.companion.name}
                  </span>
                </span>
                <span className="rpg-meta-item" title={rpg.profile.mode === 'habitica' ? '小队成员与副本' : `当前 Boss：${rpg.profile.activeBossName}`}>
                  {rpg.profile.mode === 'habitica' ? <Users aria-hidden="true" /> : <Shield aria-hidden="true" />}
                  <span>
                    {rpg.profile.mode === 'habitica'
                      ? (rpg.partyQuest ? `${rpg.partyQuest.memberCount}人小队` : '未入小队')
                      : rpg.profile.activeBossName}
                  </span>
                </span>
              </div>
              <div className="rpg-actions">
                <Button
                  variant="outline"
                  size="sm"
                  className="rpg-detail-btn"
                  onClick={() => openSettings('habitica')}
                >
                  <span>{rpg.profile.mode === 'habitica' ? '军师与任务' : '伴侣与 Boss'}</span>
                  {rpg.profile.mode === 'habitica' && rpg.cloudStats && (
                    (rpg.cloudStats.points > 0) ? (
                      <em className="rpg-alert-pill">+{rpg.cloudStats.points}点</em>
                    ) : (rpg.cloudStats.mp / Math.max(1, rpg.cloudStats.maxMp) >= 0.85 && (rpg.spells ?? []).some((s) => s.canCast)) ? (
                      <em className="rpg-alert-pill">可施法</em>
                    ) : null
                  )}
                  <ChevronRight aria-hidden="true" />
                </Button>
                {rpg.profile.mode === 'habitica' && (
                  <Button
                    variant="ghost"
                    size="icon"
                    className="rpg-web-btn"
                    title="打开 Habitica 官网窗"
                    aria-label="打开 Habitica 官网窗"
                    onClick={() => void bridge.openHabiticaWindow(false).catch(describeError)}
                  >
                    <Swords />
                  </Button>
                )}
              </div>
            </section>
          )}
          <section className="glass rail-summary" aria-label={t('Logged focus time')}>
            <div className="summary-label">
              <Clock3 /> {summaryTitle}
              {projectFilter !== null && (
                <button type="button" className="filter-reset" onClick={() => setProjectFilter(null)}>清除筛选</button>
              )}
            </div>
            <p className="focus-total" title={`${periodTotal} minutes`}>{durationLabel(periodTotal)}<span>{t(' logged')}</span></p>
            <div className="project-swatch-bar" aria-hidden="true">
              {periodLegend.map(({ id, color }) => periodTotals.has(id) && <div key={id ?? 'unassigned'} style={{ backgroundColor: color, flexGrow: periodTotals.get(id) }} />)}
            </div>
            <ul className="project-legend">
              {periodLegend.map(({ id, name, emoji, color }) => {
                const filterKey = id === null ? 'unassigned' : id
                const active = projectFilter === filterKey
                const contract = id !== null ? contractsByProject.get(id) : undefined
                const todayMin = id !== null ? (rpg?.todayMinutes[String(id)] ?? 0) : 0
                const dailyDone = id !== null && (completedDailySet.has(id) || (contract?.contractType === 'daily' && todayMin >= contract.targetMinutes))
                return (
                  <li key={id ?? 'unassigned'}>
                    <button
                      type="button"
                      className="legend-row-btn"
                      data-active={active || undefined}
                      title={contract?.contractType === 'daily'
                        ? `${name} · 今日契约 ${todayMin}/${contract.targetMinutes}m（点击筛选该项目）`
                        : `${name}（点击筛选该项目）`}
                      onClick={() => setProjectFilter((current) => current === filterKey ? null : filterKey)}
                    >
                      {contract?.contractType === 'daily' ? (
                        <ContractRing ratio={todayMin / Math.max(1, contract.targetMinutes)} done={dailyDone} color={color} />
                      ) : (
                        <i style={{ backgroundColor: color }} />
                      )}
                      <span className="legend-project">{emoji && <span aria-hidden="true">{emoji} </span>}{name}</span>
                      <span className="legend-minutes" data-done={dailyDone || undefined}>
                        {durationLabel(periodTotals.get(id) ?? 0)}
                      </span>
                    </button>
                  </li>
                )
              })}
            </ul>
            {(periodDaily?.size ?? 0) > 0 && (
              <details className="rail-daily">
                <summary>{t('gogh 日汇总')} · {periodDaily?.size}</summary>
                <p className="pending-help">{t('gogh 按天记录的计时器总时长，用于没有精确时段的日期。')}</p>
                <ul className="daily-list">
                  {Array.from(periodDaily ?? [], ([name, group]) => (
                    <li key={name}>
                      <span className="legend-project" title={name}>{name}</span>
                      <span className="legend-minutes">{durationLabel(Math.round(group.seconds / 60))}<small>{group.days.size > 1 ? ` · ${group.days.size}${t(' 天')}` : ` · ${Array.from(group.days)[0]}`}</small></span>
                    </li>
                  ))}
                </ul>
              </details>
            )}
          </section>
          <section className="glass rail-appearance" aria-label={t('外观')}>
            <h2>{t('外观')}</h2>
            <RailAppearanceSliders
              snapMinutes={preferences.snapMinutes}
              blurPixels={preferences.blurPixels}
              glassOpacity={preferences.glassOpacity}
              onPreview={onPreview}
              onRefresh={onRefresh}
              onError={describeError}
            />
            <div className="rail-footer">
              {capture.detail && (
                <div className="capture-status" title={t(capture.detail)}>
                  <i data-state={capture.state} aria-hidden="true" /><span>{t(capture.detail)}</span>
                </div>
              )}
              <div className="rail-footer-actions">
                <Button variant="outline" size="sm" className="import-history" disabled={importing}
                  onClick={() => void importHistory()}>
                  <Download /> {importing ? t('Importing…') : t('Import gogh history')}
                </Button>
                <Button variant="outline" size="sm" className="reclassify-btn" disabled={reclassifying}
                  title="对当前周期内归入“其他”的时段重新运行 BGE / LLM / 时段规则归类"
                  onClick={() => void reclassifyPeriod()}>
                  <Sparkles /> {reclassifying ? '归类中…' : 'AI 重分类'}
                </Button>
              </div>
            </div>
          </section>
          {pending.length > 0 && (
            <details className="glass rail-pending">
              <summary>{t('待处理时段')} · {pending.length}</summary>
              <p className="pending-help">{t('点选一个时段把它放到日历上。')}</p>
              <div className="pending-list">
                {pending.map((session) => {
                  const minutes = minutesBetween(session.startMs, session.endMs)
                  return (
                    <button key={session.id} type="button" className="pending-session"
                      aria-label={t('Place pending session {range}', { range: blockTimeRange(session) })} onClick={(event) => openPending(session, event.currentTarget)}>
                      <GripVertical aria-hidden="true" />
                      <span><strong>{blockTimeRange(session)}</strong><small>{dateFormat.format(new Date(session.startMs))}</small></span>
                      <span className="pending-length">{durationLabel(minutes)}</span>
                    </button>
                  )
                })}
              </div>
            </details>
          )}
          <button type="button" className="rail-toggle" aria-expanded={!railCollapsed}
            aria-label={railCollapsed ? t('展开侧栏') : t('收起侧栏')} onClick={() => setRailCollapsed((value) => !value)}>
            {railCollapsed ? <ChevronRight /> : <ChevronLeft />}
          </button>
        </aside>
        <section className="glass calendar-pane" aria-label={t('Focus calendar')}>
          <header className="calendar-toolbar">
            <div className="calendar-heading">
              <button
                type="button"
                className="heading-jump"
                title="点击快速跳转到指定日期（快捷键：←/→ 切周期，T 今天，D/W/M/Y 切视图）"
                onClick={() => {
                  const input = dateJumpInput.current
                  if (!input) return
                  try {
                    input.showPicker()
                  } catch {
                    input.focus()
                  }
                }}
              >
                <h1>{title}</h1>
              </button>
              <input
                ref={dateJumpInput}
                type="date"
                className="heading-date-input"
                aria-label="快速跳转日期"
                value={dayKey(cursor)}
                onChange={(event) => {
                  if (!event.target.value) return
                  const [y, m, d] = event.target.value.split('-').map(Number)
                  if (y && m && d) setCursor(localDay(new Date(y, m - 1, d)))
                }}
              />
              {view === 'week' && isCurrentPeriod && <span className="calendar-heading-label">{t('本周')}</span>}
            </div>
            <div className="calendar-tools">
              <label className="calendar-search" aria-label="搜索时段名称或备注">
                <Search aria-hidden="true" />
                <input
                  type="search"
                  value={searchQuery}
                  placeholder="搜索名称/备注…"
                  onChange={(event) => setSearchQuery(event.target.value)}
                />
                {searchQuery && (
                  <button type="button" className="search-clear" aria-label="清除搜索" onClick={() => setSearchQuery('')}>
                    <X />
                  </button>
                )}
              </label>
              <div className="date-controls" role="group" aria-label={t('Calendar navigation')}>
                <Button variant="ghost" size="icon" aria-label={t('Previous period')} title="上一周期 (←)" onClick={() => shift(-1)}><ChevronLeft /></Button>
                <Button variant="ghost" size="sm" title="回到今天 (T)" onClick={() => setCursor(localDay(new Date()))}>{t('Today')}</Button>
                <Button variant="ghost" size="icon" aria-label={t('Next period')} title="下一周期 (→)" onClick={() => shift(1)}><ChevronRight /></Button>
              </div>
              <div className="segmented" role="group" aria-label={t('Calendar view')}>
                {([['day', '日', 'D'], ['week', '周', 'W'], ['month', '月', 'M'], ['year', '年', 'Y']] as const).map(([id, label, key]) => (
                  <Button key={id} variant="ghost" size="sm" title={`${label}视图 (${key})`} aria-pressed={view === id} onClick={() => setView(id)}>{label}</Button>
                ))}
              </div>
              <div className="segmented" role="group" aria-label={t('Calendar snap')}>
                {[5, 1].map((minutes) => (
                  <Button key={minutes} variant="ghost" size="sm" aria-pressed={preferences.snapMinutes === minutes}
                    onClick={() => bridge.savePreferences({ snapMinutes: minutes, blurPixels: preferences.blurPixels, glassOpacity: preferences.glassOpacity })
                      .then(onRefresh).catch(describeError)}>{minutes}{t('m')}</Button>
                ))}
              </div>
              {undoStack.length > 0 && (
                <Button variant="ghost" size="icon" disabled={undoing}
                  aria-label="撤销上一步"
                  title={`撤销：${undoStack[undoStack.length - 1].label} (Ctrl+Z)`}
                  onClick={() => void performUndo()}>
                  <Undo2 />
                </Button>
              )}
              <ReportCopyMenu
                activeView={view}
                activeStart={period.start}
                activeEnd={period.end}
                blocks={blocks}
                projects={projects}
                onNotice={onNotice}
              />
              <Button ref={addButton} variant="ghost" size="icon" aria-label={t('Add block')} title={t('Add block')} onClick={openManual}><Plus /></Button>
            </div>
          </header>
          <div className="calendar-body">
            {(view === 'day' || view === 'week') && (
              <>
                <div className="grid-head" style={{ gridTemplateColumns: `56px repeat(${days.length}, minmax(0, 1fr))` }}>
                  <span />
                  {days.map((day, idx) => (
                    <span key={dayKey(day)} className="grid-head-day" data-today={dayKey(day) === dayKey(new Date()) || undefined}>
                      <em>{weekdayShort[(day.getDay() + 6) % 7]}</em>
                      <b>{day.getDate()}</b>
                      <small>{durationLabel(dayHeaderTotals[idx] ?? 0)}</small>
                    </span>
                  ))}
                </div>
                <TimeGrid
                  days={days}
                  blocks={filteredBlocks}
                  projects={projects}
                  snapMinutes={preferences.snapMinutes}
                  describe={describe}
                  onOpenBlock={openBlock}
                  onCreate={createAt}
                  onMove={moveBlock}
                />
              </>
            )}
            {view === 'month' && (
              <div className="month-grid">
                <div className="month-weekdays">{weekdayShort.map((label) => <span key={label}>{label}</span>)}</div>
                <div className="month-cells" ref={monthCellsRef}>
                  {monthCells.map((cell) => {
                    // Leave one slot for the overflow line when it will be needed, so
                    // nothing is ever half-clipped by the cell boundary.
                    const overflow = cell.blocks.length > monthCapacity
                    const shown = overflow ? Math.max(0, monthCapacity - 1) : Math.min(cell.blocks.length, monthCapacity)
                    return (
                    <button
                      key={dayKey(cell.date)}
                      type="button"
                      className="month-cell"
                      data-outside={cell.date.getMonth() !== visibleMonth || cell.date.getFullYear() !== visibleYear || undefined}
                      data-today={dayKey(cell.date) === dayKey(new Date()) || undefined}
                      onClick={() => { setCursor(localDay(cell.date)); setView('day') }}
                    >
                      <span className="month-cell-date">{cell.date.getDate()}</span>
                      {cell.minutes > 0 && <span className="month-cell-total">{durationLabel(cell.minutes)}</span>}
                      {/* The same describe() the time grid uses, so month cells carry the
                          gogh timer names too; the row is height-adaptive and clips. */}
                      <span className="month-cell-events">
                        {cell.blocks.slice(0, shown).map((block) => {
                          const { title, color } = describe(block)
                          return (
                            <span key={block.id} className="month-event" title={title}>
                              <i style={{ backgroundColor: color }} />
                              <em>{title}</em>
                            </span>
                          )
                        })}
                        {overflow && (
                          <span className="month-event-more">{t('还有 {n} 项', { n: cell.blocks.length - shown })}</span>
                        )}
                      </span>
                    </button>
                    )
                  })}
                </div>
              </div>
            )}
            {view === 'year' && (
              <div className="year-grid">
                {yearMonthTotals.map((minutes, month) => (
                  <button key={month} type="button" className="year-cell" onClick={() => { setCursor(localDay(new Date(visibleYear, month, 1))); setView('month') }}>
                    <span className="year-cell-name">{month + 1} 月</span>
                    <span className="year-cell-total">{minutes > 0 ? durationLabel(minutes) : '—'}</span>
                  </button>
                ))}
              </div>
            )}
          </div>
        </section>
      </main>
      {editor && (
        <EditorLayer
          key={editor.key}
          anchor={editor.anchor}
          title={editor.target.kind === 'existing' ? t('Edit block') : editor.target.pending ? t('Place session') : t('Add block')}
          onClose={closeEditor}
        >
          <BlockEditor key={editor.key} target={editor.target} snapshot={snapshot} onRefresh={onRefresh} onClose={closeEditor} onNotice={onNotice} onPushUndo={pushUndo} />
        </EditorLayer>
      )}
    </div>
  )
}

/**
 * A self-positioned editor instead of Radix's anchor popover.
 *
 * Radix positioned the panel from the anchor's rect and, when that rect fell outside
 * the viewport (which happens inside a scrolled grid), placed the panel in a corner
 * where it was clipped. This measures itself after layout and clamps to the viewport,
 * so it is always fully visible.
 */
function EditorLayer({ anchor, title, onClose, children }: {
  anchor: DOMRect
  title: string
  onClose: () => void
  children: ReactNode
}) {
  const panel = useRef<HTMLDivElement>(null)
  const [position, setPosition] = useState<{ left: number; top: number } | null>(null)

  useLayoutEffect(() => {
    const element = panel.current
    if (!element) return
    const width = element.offsetWidth
    const height = element.offsetHeight
    const viewWidth = window.innerWidth
    const viewHeight = window.innerHeight
    const margin = 8
    // Prefer the right of the block, fall back to the left, then clamp.
    let left = anchor.right + 9
    if (left + width > viewWidth - margin) left = anchor.left - width - 9
    if (left < margin) left = margin
    if (left + width > viewWidth - margin) left = Math.max(margin, viewWidth - width - margin)
    let top = anchor.top
    if (top + height > viewHeight - margin) top = viewHeight - height - margin
    if (top < margin) top = margin
    setPosition({ left, top })
  }, [anchor])

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => { if (event.key === 'Escape') onClose() }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [onClose])

  return createPortal(
    <>
      <div className="editor-backdrop" onPointerDown={onClose} />
      <div
        ref={panel}
        className="block-popover editor-floating"
        role="dialog"
        aria-label={title}
        style={position ? { left: position.left, top: position.top } : { left: -9999, top: -9999 }}
      >
        <header className="popover-header">
          <h2>{title}</h2>
          <Button variant="ghost" size="icon" aria-label={t('Close block editor')} onClick={onClose}><X /></Button>
        </header>
        {children}
      </div>
    </>,
    document.body,
  )
}
