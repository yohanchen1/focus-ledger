import * as PopoverPrimitive from '@radix-ui/react-popover'
import { CalendarRange, ChevronDown, ClipboardCopy } from 'lucide-react'
import { useMemo, useState } from 'react'
import { bridge } from './bridge'
import {
  clipBlocks, dayKey, durationLabel, errorMessage, formatPeriodSummary, localDay,
  minutesBetween, nextDay, type Block, type Project, type SummaryPeriod,
} from './ledger'
import { Button, type NoticeData } from './ui'

interface ReportCopyMenuProps {
  activeView: 'day' | 'week' | 'month' | 'year'
  activeStart: Date
  activeEnd: Date
  blocks: Block[]
  projects: Project[]
  onNotice: (notice: NoticeData) => void
}

function parseYmd(value: string): Date {
  const [y, m, d] = value.split('-').map(Number)
  if (!y || !m || !d) return localDay(new Date())
  return localDay(new Date(y, m - 1, d))
}

function weekBoundsFor(date: Date): { start: Date; end: Date } {
  const start = localDay(date)
  const offset = (start.getDay() + 6) % 7
  start.setDate(start.getDate() - offset)
  const end = new Date(start)
  end.setDate(start.getDate() + 7)
  return { start, end }
}

function monthKey(date: Date): string {
  return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, '0')}`
}

export function ReportCopyMenu({
  activeView,
  activeStart,
  activeEnd,
  blocks,
  projects,
  onNotice,
}: ReportCopyMenuProps) {
  const [open, setOpen] = useState(false)
  const today = useMemo(() => localDay(new Date()), [])
  const [mode, setMode] = useState<SummaryPeriod>('day')
  const [pickedDay, setPickedDay] = useState(() => dayKey(today))
  const [pickedWeekDay, setPickedWeekDay] = useState(() => dayKey(today))
  const [pickedMonth, setPickedMonth] = useState(() => monthKey(today))
  const [pickedYear, setPickedYear] = useState(() => today.getFullYear())
  const [customFrom, setCustomFrom] = useState(() => {
    const start = new Date(today)
    start.setDate(start.getDate() - 6)
    return dayKey(start)
  })
  const [customTo, setCustomTo] = useState(() => dayKey(today))

  const quickScope = useMemo(() => {
    const last = new Date(activeEnd.getTime() - 1)
    if (activeView === 'day') return `${dayKey(activeStart)} 的专注日报`
    if (activeView === 'week') return `${dayKey(activeStart)} 至 ${dayKey(last)} 的专注周报`
    if (activeView === 'month') return `${monthKey(activeStart)} 的专注月报`
    return `${activeStart.getFullYear()} 年的专注年报`
  }, [activeView, activeStart, activeEnd])

  const quickLabel = activeView === 'day' ? '复制日报'
    : activeView === 'week' ? '复制周报'
      : activeView === 'month' ? '复制月报'
        : '复制年报'

  const selection = useMemo(() => {
    if (mode === 'day') {
      const start = parseYmd(pickedDay)
      const end = nextDay(start)
      return { start, end, scope: `${dayKey(start)} 的专注日报` }
    }
    if (mode === 'week') {
      const { start, end } = weekBoundsFor(parseYmd(pickedWeekDay))
      const last = new Date(end.getTime() - 1)
      return { start, end, scope: `${dayKey(start)} 至 ${dayKey(last)} 的专注周报` }
    }
    if (mode === 'month') {
      const [y, m] = pickedMonth.split('-').map(Number)
      const year = y || today.getFullYear()
      const month = (m || today.getMonth() + 1) - 1
      const start = localDay(new Date(year, month, 1))
      const end = localDay(new Date(year, month + 1, 1))
      return { start, end, scope: `${year}-${String(month + 1).padStart(2, '0')} 的专注月报` }
    }
    if (mode === 'year') {
      const year = Math.max(2000, Math.min(2100, Number(pickedYear) || today.getFullYear()))
      const start = localDay(new Date(year, 0, 1))
      const end = localDay(new Date(year + 1, 0, 1))
      return { start, end, scope: `${year} 年的专注年报` }
    }
    const a = parseYmd(customFrom)
    const b = parseYmd(customTo)
    const start = a.getTime() <= b.getTime() ? a : b
    const last = a.getTime() <= b.getTime() ? b : a
    const end = nextDay(last)
    return { start, end, scope: `${dayKey(start)} 至 ${dayKey(last)} 的专注报告` }
  }, [mode, pickedDay, pickedWeekDay, pickedMonth, pickedYear, customFrom, customTo, today])

  const previewStats = useMemo(() => {
    const clipped = clipBlocks(blocks, selection.start.getTime(), selection.end.getTime())
    const minutes = clipped.reduce((sum, item) => sum + minutesBetween(item.startMs, item.endMs), 0)
    const activeDayKeys = new Set(clipped.map((item) => dayKey(new Date(item.startMs))))
    return { count: clipped.length, minutes, days: activeDayKeys.size }
  }, [blocks, selection])

  async function copyQuick() {
    try {
      const md = formatPeriodSummary(activeView, activeStart, activeEnd, blocks, projects)
      await bridge.copySummary(md)
      onNotice({ text: `已复制 ${quickScope}。` })
    } catch (reason) {
      onNotice({ text: errorMessage(reason), isError: true })
    }
  }

  async function copySelected() {
    try {
      const md = formatPeriodSummary(mode, selection.start, selection.end, blocks, projects)
      await bridge.copySummary(md)
      setOpen(false)
      onNotice({ text: `已复制 ${selection.scope}。` })
    } catch (reason) {
      onNotice({ text: errorMessage(reason), isError: true })
    }
  }

  function shiftPreset(kind: 'today' | 'yesterday' | 'thisWeek' | 'lastWeek' | 'thisMonth' | 'lastMonth') {
    const base = localDay(new Date())
    if (kind === 'today') {
      setPickedDay(dayKey(base))
    } else if (kind === 'yesterday') {
      base.setDate(base.getDate() - 1)
      setPickedDay(dayKey(base))
    } else if (kind === 'thisWeek') {
      setPickedWeekDay(dayKey(base))
    } else if (kind === 'lastWeek') {
      base.setDate(base.getDate() - 7)
      setPickedWeekDay(dayKey(base))
    } else if (kind === 'thisMonth') {
      setPickedMonth(monthKey(base))
    } else if (kind === 'lastMonth') {
      base.setMonth(base.getMonth() - 1)
      setPickedMonth(monthKey(base))
    }
  }

  return (
    <div className="report-split">
      <Button
        variant="outline"
        className="report-split-main"
        title={`一键复制 ${quickScope}`}
        onClick={() => void copyQuick()}
      >
        <ClipboardCopy /> {quickLabel}
      </Button>
      <PopoverPrimitive.Root
        open={open}
        onOpenChange={(next) => {
          if (next) {
            // Initialize picker with current browsed view & date, while keeping everything freely editable.
            setMode(activeView)
            setPickedDay(dayKey(activeStart))
            setPickedWeekDay(dayKey(activeStart))
            setPickedMonth(monthKey(activeStart))
            setPickedYear(activeStart.getFullYear())
          }
          setOpen(next)
        }}
      >
        <PopoverPrimitive.Trigger asChild>
          <Button
            variant="outline"
            size="icon"
            className="report-split-caret"
            aria-label="选择任意日期、周、月或自定义区间复制专注报告"
            title="任选某一天 / 某一周 / 某一月 / 自定义区间"
          >
            <ChevronDown />
          </Button>
        </PopoverPrimitive.Trigger>
        <PopoverPrimitive.Portal>
          <PopoverPrimitive.Content align="end" sideOffset={8} className="report-popover">
            <div className="report-popover-head">
              <CalendarRange aria-hidden="true" />
              <div>
                <strong>导出专注报告</strong>
                <span>任选日期、周、月、年或自定义区间</span>
              </div>
            </div>
            <div className="report-mode-tabs" role="tablist" aria-label="报告周期类型">
              {([
                ['day', '日报'],
                ['week', '周报'],
                ['month', '月报'],
                ['year', '年报'],
                ['custom', '自定义'],
              ] as const).map(([id, label]) => (
                <button
                  key={id}
                  type="button"
                  role="tab"
                  aria-selected={mode === id}
                  className="report-mode-tab"
                  onClick={() => setMode(id)}
                >
                  {label}
                </button>
              ))}
            </div>

            {mode === 'day' && (
              <div className="report-picker-body">
                <div className="report-quick-chips">
                  <button type="button" onClick={() => shiftPreset('today')}>今天</button>
                  <button type="button" onClick={() => shiftPreset('yesterday')}>昨天</button>
                </div>
                <label className="report-field">
                  <span>选择日期</span>
                  <input type="date" value={pickedDay} onChange={(e) => e.target.value && setPickedDay(e.target.value)} />
                </label>
              </div>
            )}

            {mode === 'week' && (
              <div className="report-picker-body">
                <div className="report-quick-chips">
                  <button type="button" onClick={() => shiftPreset('thisWeek')}>本周</button>
                  <button type="button" onClick={() => shiftPreset('lastWeek')}>上周</button>
                </div>
                <label className="report-field">
                  <span>选择该周内任意一天（自动对齐周一至周日）</span>
                  <input type="date" value={pickedWeekDay} onChange={(e) => e.target.value && setPickedWeekDay(e.target.value)} />
                </label>
                <p className="report-range-readout">{selection.scope}</p>
              </div>
            )}

            {mode === 'month' && (
              <div className="report-picker-body">
                <div className="report-quick-chips">
                  <button type="button" onClick={() => shiftPreset('thisMonth')}>本月</button>
                  <button type="button" onClick={() => shiftPreset('lastMonth')}>上月</button>
                </div>
                <label className="report-field">
                  <span>选择月份</span>
                  <input type="month" value={pickedMonth} onChange={(e) => e.target.value && setPickedMonth(e.target.value)} />
                </label>
              </div>
            )}

            {mode === 'year' && (
              <div className="report-picker-body">
                <div className="report-quick-chips">
                  <button type="button" onClick={() => setPickedYear(today.getFullYear())}>今年</button>
                  <button type="button" onClick={() => setPickedYear(today.getFullYear() - 1)}>去年</button>
                </div>
                <label className="report-field">
                  <span>选择年份</span>
                  <input
                    type="number"
                    min={2000}
                    max={2100}
                    value={pickedYear}
                    onChange={(e) => setPickedYear(Number(e.target.value) || today.getFullYear())}
                  />
                </label>
              </div>
            )}

            {mode === 'custom' && (
              <div className="report-picker-body">
                <div className="report-custom-grid">
                  <label className="report-field">
                    <span>开始日期</span>
                    <input type="date" value={customFrom} onChange={(e) => e.target.value && setCustomFrom(e.target.value)} />
                  </label>
                  <label className="report-field">
                    <span>结束日期</span>
                    <input type="date" value={customTo} onChange={(e) => e.target.value && setCustomTo(e.target.value)} />
                  </label>
                </div>
              </div>
            )}

            <div className="report-preview-bar">
              <span><strong>{durationLabel(previewStats.minutes)}</strong></span>
              <span>{previewStats.count} 个时段</span>
              <span>活跃 {previewStats.days} 天</span>
            </div>

            <Button size="sm" className="report-copy-confirm" onClick={() => void copySelected()}>
              <ClipboardCopy /> 复制 Markdown 报告
            </Button>
          </PopoverPrimitive.Content>
        </PopoverPrimitive.Portal>
      </PopoverPrimitive.Root>
    </div>
  )
}
