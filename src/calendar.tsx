import { CalendarDays, ChevronLeft, ChevronRight, ClipboardCopy, Clock3, Download, GripVertical, Plus, Timer, X } from 'lucide-react'
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import { BlockEditor, blockTimeRange, type BlockEditorTarget } from './block-editor'
import { bridge } from './bridge'
import {
  clipBlocks, dayKey, durationLabel, errorMessage, formatDailySummary, localDay, MINUTE, minuteNow,
  minutesBetween, nextDay, projectColor, projectTotals, type Block, type Pending, type Snapshot,
} from './ledger'
import { Brand, Button, type NoticeData } from './ui'
import { Settings } from './settings'
import { TimeGrid } from './time-grid'
import type { Appearance } from './ledger'
import { t } from './i18n'

const dateFormat = new Intl.DateTimeFormat('zh-CN', { month: 'long', day: 'numeric', year: 'numeric' })
const weekFormat = new Intl.DateTimeFormat('zh-CN', { month: 'short', day: 'numeric', year: 'numeric' })
const monthFormat = new Intl.DateTimeFormat('zh-CN', { month: 'long', year: 'numeric' })
const weekdayShort = ['一', '二', '三', '四', '五', '六', '日']
type CalendarView = 'day' | 'week' | 'month' | 'year'

interface CalendarProps {
  snapshot: Snapshot
  onRefresh: () => Promise<void>
  onNotice: (notice: NoticeData) => void
  onPreview: (appearance: Appearance | null) => void
}

export function Calendar({ snapshot, onRefresh, onNotice, onPreview }: CalendarProps) {
  const { blocks, projects, pending, preferences, capture, shortcut } = snapshot
  const addButton = useRef<HTMLButtonElement>(null)
  const editorSequence = useRef(0)
  const appearanceSave = useRef<number | undefined>(undefined)
  const [editor, setEditor] = useState<{ target: BlockEditorTarget; key: number; anchor: DOMRect } | null>(null)
  const [importing, setImporting] = useState(false)
  const [railCollapsed, setRailCollapsed] = useState(false)
  const [view, setView] = useState<CalendarView>('day')
  const [cursor, setCursor] = useState(() => localDay(new Date()))
  // How many event name rows fit inside one month cell at the current window size.
  const monthCellsRef = useRef<HTMLDivElement>(null)
  const [monthCapacity, setMonthCapacity] = useState(3)
  const [appearance, setAppearance] = useState<Appearance>(() => ({
    snapMinutes: preferences.snapMinutes,
    blurPixels: preferences.blurPixels,
    glassOpacity: preferences.glassOpacity,
  }))

  function describeError(reason: unknown) {
    onNotice({ text: errorMessage(reason), isError: true })
  }

  function previewAppearance(next: Appearance) {
    setAppearance(next)
    onPreview(next)
    // Live preview with a debounced save: sliders commit while dragging, and
    // keyboard arrows land too because every change schedules the same save.
    window.clearTimeout(appearanceSave.current)
    appearanceSave.current = window.setTimeout(() => {
      bridge.savePreferences(next).then(onRefresh).catch(describeError)
    }, 400)
  }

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

  /** One entry per block, described once so the grid and the chips agree. */
  const describe = useCallback((block: Block) => {
    const project = projects.find((item) => item.id === block.projectId)
    // The block shows the SESSION name, never the project name: the project is a
    // grouping label and belongs in the editor. A gogh record without a name stays
    // 未命名 even after a project is assigned.
    const title = block.sourceName?.trim() || (block.isImported ? t('未命名') : t('手动记录'))
    const color = project ? projectColor(project) : block.sourceColor || projectColor(undefined)
    return { title, color, unnamed: block.isImported === true && !block.sourceName }
  }, [projects])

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

  function closeEditor() {
    setEditor(null)
  }

  function openEditor(target: BlockEditorTarget, position: HTMLElement | MouseEvent) {
    const original = position instanceof HTMLElement ? position : null
    const rect = original?.getBoundingClientRect()
      ?? new DOMRect((position as MouseEvent).clientX, (position as MouseEvent).clientY, 1, 1)
    editorSequence.current += 1
    setEditor({ target, key: editorSequence.current, anchor: rect })
  }

  function openManual() {
    const step = preferences.snapMinutes * MINUTE
    const now = minuteNow()
    const startMs = dayKey(cursor) === dayKey(new Date(now)) ? Math.floor(now / step) * step : cursor.setHours(9, 0, 0, 0)
    if (addButton.current) openEditor({ kind: 'new', startMs, endMs: startMs + 30 * MINUTE }, addButton.current)
  }

  async function moveBlock(block: Block, startMs: number, endMs: number) {
    try {
      await bridge.saveBlock({ ...block, startMs, endMs })
      await onRefresh()
    } catch (reason) {
      describeError(reason)
    }
  }

  function createAt(startMs: number, endMs: number, anchor: HTMLElement) {
    openEditor({ kind: 'new', startMs, endMs }, anchor)
  }

  async function copy(day: Date) {
    try {
      await bridge.copySummary(formatDailySummary(day, blocks, projects))
      onNotice({ text: t('已复制 {date} 的专注日报。', { date: dayKey(day) }) })
    } catch (reason) {
      describeError(reason)
    }
  }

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

  function openPending(session: Pending, element: HTMLElement) {
    openEditor({ kind: 'new', startMs: session.startMs, endMs: session.endMs, pending: session }, element)
  }

  function shift(direction: -1 | 1) {
    const next = new Date(cursor)
    if (view === 'day') next.setDate(next.getDate() + direction)
    else if (view === 'week') next.setDate(next.getDate() + direction * 7)
    else if (view === 'month') next.setMonth(next.getMonth() + direction)
    else next.setFullYear(next.getFullYear() + direction)
    setCursor(localDay(next))
  }

  const spanDays = Math.max(1, Math.round((period.end.getTime() - period.start.getTime()) / 86_400_000))
  const lastDay = new Date(period.end.getTime() - 1)
  const title = view === 'year' ? String(cursor.getFullYear())
    : view === 'month' ? monthFormat.format(cursor)
      : view === 'week' ? weekFormat.formatRange(period.start, lastDay)
        : dateFormat.format(cursor)

  // The rail always reports today's focus, independent of the browsed period.
  const todayStart = localDay(new Date()).getTime()
  const todayTotals = projectTotals(clipBlocks(blocks, todayStart, nextDay(new Date()).getTime()))
  const todayTotal = Array.from(todayTotals.values()).reduce((sum, value) => sum + value, 0)
  const todayLegend = [
    ...projects.map((project) => ({ id: project.id, name: project.name, emoji: project.emoji, color: projectColor(project) })),
    ...(todayTotals.has(null) ? [{ id: null, name: t('未命名'), emoji: '', color: projectColor(undefined) }] : []),
  ]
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

  /** Month and year cells, computed once per period instead of per frame. */
  const monthCells = useMemo(() => {
    if (view !== 'month' && view !== 'year') return []
    const cells: { date: Date; blocks: Block[]; minutes: number }[] = []
    const start = localDay(period.start)
    const lead = (start.getDay() + 6) % 7
    const first = new Date(start)
    first.setDate(first.getDate() - lead)
    const total = view === 'year' ? 42 * 12 : Math.ceil((spanDays + lead) / 7) * 7
    for (let index = 0; index < total; index += 1) {
      const date = new Date(first)
      date.setDate(first.getDate() + index)
      const dayStart = date.getTime()
      const dayBlocks = blocks.filter((block) => block.startMs < dayStart + 86_400_000 && block.endMs > dayStart)
      const minutes = dayBlocks.reduce((sum, block) => sum + minutesBetween(block.startMs, block.endMs), 0)
      cells.push({ date, blocks: dayBlocks, minutes })
    }
    return cells
  }, [blocks, period.start, spanDays, view])

  const visibleMonth = cursor.getMonth()
  const visibleYear = cursor.getFullYear()

  return (
    <div className="desktop-shell">
      <header className="masthead">
        <Brand />
        <div className="masthead-actions">
          <Button variant="outline" onClick={() => void bridge.showCard().catch(describeError)}>
            <Timer /> {t('Focus card')} {shortcut && <kbd className="tray-shortcut">{shortcut}</kbd>}
          </Button>
          <Settings snapshot={snapshot} onRefresh={onRefresh} onNotice={onNotice} onPreview={onPreview} />
        </div>
      </header>
      <main className={railCollapsed ? 'workspace rail-collapsed' : 'workspace'}>
        <aside className="workspace-rail">
          <section className="glass rail-summary" aria-label={t('Logged focus time')}>
            <div className="summary-label"><Clock3 /> {t('今日专注')}</div>
            <p className="focus-total" title={`${todayTotal} minutes`}>{durationLabel(todayTotal)}<span>{t(' logged')}</span></p>
            <div className="project-swatch-bar" aria-hidden="true">
              {todayLegend.map(({ id, color }) => todayTotals.has(id) && <div key={id ?? 'unassigned'} style={{ backgroundColor: color, flexGrow: todayTotals.get(id) }} />)}
            </div>
            <ul className="project-legend">
              {todayLegend.map(({ id, name, emoji, color }) => (
                <li key={id ?? 'unassigned'}>
                  <i style={{ backgroundColor: color }} />
                  <span className="legend-project" title={name}>{emoji && <span aria-hidden="true">{emoji} </span>}{name}</span>
                  <span className="legend-minutes">{durationLabel(todayTotals.get(id) ?? 0)}</span>
                </li>
              ))}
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
            <label className="rail-slider">
              <span>{t('Wallpaper blur')}<output>{appearance.blurPixels}px</output></span>
              <input type="range" min={0} max={40} value={appearance.blurPixels}
                onChange={(event) => previewAppearance({ ...appearance, blurPixels: Number(event.target.value) })} />
            </label>
            <label className="rail-slider">
              <span>{t('Glass opacity')}<output>{appearance.glassOpacity}%</output></span>
              <input type="range" min={20} max={95} value={appearance.glassOpacity}
                onChange={(event) => previewAppearance({ ...appearance, glassOpacity: Number(event.target.value) })} />
            </label>
            <div className="rail-footer">
              {capture.detail && (
                <div className="capture-status" title={t(capture.detail)}>
                  <i data-state={capture.state} aria-hidden="true" /><span>{t(capture.detail)}</span>
                </div>
              )}
              <Button variant="outline" size="sm" className="import-history" disabled={importing}
                onClick={() => void importHistory()}>
                <Download /> {importing ? t('Importing…') : t('Import gogh history')}
              </Button>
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
              <h1>{title}</h1>
              {spanDays > 1 && view !== 'month' && view !== 'year' && <span className="calendar-heading-label">{t('本周')}</span>}
            </div>
            <div className="calendar-tools">
              <div className="date-controls" role="group" aria-label={t('Calendar navigation')}>
                <Button variant="ghost" size="icon" aria-label={t('Previous period')} onClick={() => shift(-1)}><ChevronLeft /></Button>
                <Button variant="ghost" size="sm" onClick={() => setCursor(localDay(new Date()))}>{t('Today')}</Button>
                <Button variant="ghost" size="icon" aria-label={t('Next period')} onClick={() => shift(1)}><ChevronRight /></Button>
              </div>
              <div className="segmented" role="group" aria-label={t('Calendar view')}>
                {([['day', '日'], ['week', '周'], ['month', '月'], ['year', '年']] as const).map(([id, label]) => (
                  <Button key={id} variant="ghost" size="sm" aria-pressed={view === id} onClick={() => setView(id)}>{label}</Button>
                ))}
              </div>
              <div className="segmented" role="group" aria-label={t('Calendar snap')}>
                {[5, 1].map((minutes) => (
                  <Button key={minutes} variant="ghost" size="sm" aria-pressed={preferences.snapMinutes === minutes}
                    onClick={() => bridge.savePreferences({ snapMinutes: minutes, blurPixels: appearance.blurPixels, glassOpacity: appearance.glassOpacity })
                      .then(onRefresh).catch(describeError)}>{minutes}{t('m')}</Button>
                ))}
              </div>
              <Button variant="outline" className="copy-bill" onClick={() => void copy(localDay(new Date()))}>
                <ClipboardCopy /> {t('复制专注日报')}
              </Button>
              <Button ref={addButton} variant="ghost" size="icon" aria-label={t('Add block')} title={t('Add block')} onClick={openManual}><Plus /></Button>
            </div>
          </header>
          <div className="calendar-body">
            {(view === 'day' || view === 'week') && (
              <>
                <div className="grid-head" style={{ gridTemplateColumns: `56px repeat(${days.length}, minmax(0, 1fr))` }}>
                  <span />
                  {days.map((day) => (
                    <span key={dayKey(day)} className="grid-head-day" data-today={dayKey(day) === dayKey(new Date()) || undefined}>
                      <em>{weekdayShort[(day.getDay() + 6) % 7]}</em>
                      <b>{day.getDate()}</b>
                      <small>{durationLabel(Array.from(projectTotals(clipBlocks(blocks, day.getTime(), day.getTime() + 86_400_000)).values()).reduce((sum, value) => sum + value, 0))}</small>
                    </span>
                  ))}
                </div>
                <TimeGrid
                  days={days}
                  blocks={blocks}
                  projects={projects}
                  snapMinutes={preferences.snapMinutes}
                  describe={describe}
                  onOpenBlock={(block, anchor) => openEditor({ kind: 'existing', id: block.id }, anchor)}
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
                {Array.from({ length: 12 }, (_, month) => {
                  const monthStart = localDay(new Date(visibleYear, month, 1))
                  const monthEnd = new Date(visibleYear, month + 1, 1).getTime()
                  const minutes = Array.from(projectTotals(clipBlocks(blocks, monthStart.getTime(), monthEnd)).values())
                    .reduce((sum, value) => sum + value, 0)
                  return (
                    <button key={month} type="button" className="year-cell" onClick={() => { setCursor(localDay(new Date(visibleYear, month, 1))); setView('month') }}>
                      <span className="year-cell-name">{month + 1} 月</span>
                      <span className="year-cell-total">{minutes > 0 ? durationLabel(minutes) : '—'}</span>
                    </button>
                  )
                })}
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
          <BlockEditor key={editor.key} target={editor.target} snapshot={snapshot} onRefresh={onRefresh} onClose={closeEditor} onNotice={onNotice} />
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
