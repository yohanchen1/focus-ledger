/**
 * A zero-dependency vertical time grid.
 *
 * FullCalendar was removed because its layout engine repaints the whole grid on
 * every interaction, which on a machine without a GPU (software WebView2) blocked
 * the main thread enough to swallow clicks. This grid positions every block with
 * `transform: translate3d`, so moving or resizing a block costs one composited
 * layer update and no reflow at all.
 */
import { useCallback, useEffect, useMemo, useRef, useState, type CSSProperties, type PointerEvent as ReactPointerEvent } from 'react'
import { clock, dayKey, localDay, MINUTE, nextDay, type Block, type Project } from './ledger'

/** Pixels per minute. 0.9 keeps a 24h day inside a 1296px column. */
const PX_PER_MINUTE = 0.9
const DAY_MINUTES = 1440
export const GRID_HEIGHT = DAY_MINUTES * PX_PER_MINUTE
/** The visible window of hours, so the grid can be virtualised to what is on screen. */
const HOUR_HEIGHT = 60 * PX_PER_MINUTE

export interface GridEvent {
  block: Block
  title: string
  color: string
  /** True when the record carries no gogh timer name. */
  unnamed: boolean
  note: string
}

interface TimeGridProps {
  /** Days to show as columns, in order. */
  days: Date[]
  blocks: Block[]
  projects: Project[]
  snapMinutes: number
  onOpenBlock: (block: Block, anchor: HTMLElement) => void
  onCreate: (startMs: number, endMs: number, anchor: HTMLElement) => void
  onMove: (block: Block, startMs: number, endMs: number) => Promise<void>
  /** Resolves the display title for a block; kept out of the grid so it stays generic. */
  describe: (block: Block) => { title: string; color: string; unnamed: boolean }
}

type Point = { x: number; y: number }
type GestureAction = { mode: 'create' } | { mode: 'move' | 'start' | 'end'; block: Block; anchor: HTMLElement }
type GridGesture = {
  action: GestureAction
  pointerId: number
  dayIndex: number
  origin: Point
  originYInGrid: number
  point: Point
  active: boolean
}
type GridPreview = { dayIndex: number; blockId: number | null; startMs: number; endMs: number }

/** Expands `#abc`/`#aabbcc` to an rgb triple, or falls back to the neutral tone. */
function rgbOf(hex: string): [number, number, number] {
  const value = hex.trim().replace('#', '')
  const full = value.length === 3 ? value.split('').map((c) => c + c).join('') : value
  if (!/^[\da-f]{6}$/i.test(full)) return [138, 127, 116]
  return [parseInt(full.slice(0, 2), 16), parseInt(full.slice(2, 4), 16), parseInt(full.slice(4, 6), 16)]
}

/**
 * Precomputes the tint, border and accent for a block.
 *
 * `rgb(from var(--x) r g b / 20%)` is not reliable in every WebView2 build — it
 * silently fell back to the neutral grey, so every block lost its project colour.
 * Doing the arithmetic here yields plain `rgba()` that always renders.
 */
function eventPalette(hex: string) {
  const [r, g, b] = rgbOf(hex)
  return {
    accent: `rgb(${r} ${g} ${b})`,
    // Alpha comes from --event-tint so the settings slider applies without a rebuild.
    tint: `rgb(${r} ${g} ${b} / var(--event-tint, 0.22))`,
    tintHover: `rgb(${r} ${g} ${b} / calc(var(--event-tint, 0.22) + 0.1))`,
    border: `rgb(${r} ${g} ${b} / 0.32)`,
    borderHover: `rgb(${r} ${g} ${b} / 0.55)`,
  }
}

/**
 * Lays overlapping blocks out side by side, like schedule-x's overlap convention.
 * Blocks are grouped into clusters of mutually overlapping events; inside a cluster
 * every block shares the same column count, so widths stay consistent instead of
 * mixing a 2-column block with 3-column neighbours (which drew them on top of
 * each other).
 *
 * Short blocks carry a name label that is taller than the block itself, so two short
 * sessions placed back to back would draw their labels over each other. Each block
 * therefore occupies at least the label's vertical footprint when clustering and
 * column-packing: a label-colliding neighbour joins the cluster as a side-by-side
 * column instead of stacking underneath.
 */
const LABEL_FOOTPRINT_MS = 20 * 60_000

function occupiedEnd(event: GridEvent) {
  const duration = event.block.endMs - event.block.startMs
  return duration < LABEL_FOOTPRINT_MS
    ? event.block.endMs + (LABEL_FOOTPRINT_MS - duration)
    : event.block.endMs
}

interface PlacedEvent {
  leftFrac: number
  widthFrac: number
  zIndex: number
  cascaded: boolean
}

function layoutOverlaps(events: GridEvent[]) {
  const sorted = events.slice().sort((a, b) =>
    a.block.startMs - b.block.startMs
    || (b.block.endMs - b.block.startMs) - (a.block.endMs - a.block.startMs)
    || a.block.id - b.block.id,
  )
  const placed = new Map<number, PlacedEvent>()
  let cluster: GridEvent[] = []
  let clusterEnd = Number.NEGATIVE_INFINITY

  const overlapsVisually = (a: GridEvent, b: GridEvent) =>
    occupiedEnd(a) > b.block.startMs && occupiedEnd(b) > a.block.startMs

  const flush = () => {
    if (cluster.length === 0) return
    const columns: GridEvent[][] = []
    const columnOf = new Map<number, number>()
    for (const event of cluster) {
      let column = columns.findIndex((group) => occupiedEnd(group[group.length - 1]) <= event.block.startMs)
      if (column < 0) {
        columns.push([event])
        column = columns.length - 1
      } else {
        columns[column].push(event)
      }
      columnOf.set(event.block.id, column)
    }

    const total = columns.length
    for (const event of cluster) {
      const col = columnOf.get(event.block.id) ?? 0
      if (total === 1) {
        placed.set(event.block.id, { leftFrac: 0, widthFrac: 1, zIndex: 1, cascaded: false })
        continue
      }

      // Expand into empty right columns that have no visually overlapping event.
      let span = 1
      while (col + span < total && !columns[col + span].some((other) => overlapsVisually(event, other))) {
        span += 1
      }

      // origin-space/event-calendar & Notion Calendar cascading overlap:
      // when 2 blocks overlap and the right block starts strictly later (>= 1 min),
      // give the background card 88% width and cascade the foreground card from 28%
      // with 72% width (~105px in Week view) so neither title nor time gets truncated.
      if (total === 2 && span === 1) {
        if (col === 1) {
          const leftNeighbors = columns[0].filter((other) => overlapsVisually(event, other))
          const isStaggered = leftNeighbors.length > 0
            && leftNeighbors.every((other) => event.block.startMs >= other.block.startMs + MINUTE)
          if (isStaggered) {
            placed.set(event.block.id, { leftFrac: 0.28, widthFrac: 0.72, zIndex: 2, cascaded: true })
            continue
          }
        } else if (col === 0) {
          const rightNeighbors = columns[1].filter((other) => overlapsVisually(event, other))
          const isParentOfStaggered = rightNeighbors.length > 0
            && rightNeighbors.every((other) => other.block.startMs >= event.block.startMs + MINUTE)
          if (isParentOfStaggered) {
            placed.set(event.block.id, { leftFrac: 0, widthFrac: 0.88, zIndex: 1, cascaded: false })
            continue
          }
        }
      }

      placed.set(event.block.id, {
        leftFrac: col / total,
        widthFrac: span / total,
        zIndex: 1 + col,
        cascaded: false,
      })
    }
    cluster = []
  }

  for (const event of sorted) {
    if (event.block.startMs >= clusterEnd) {
      flush()
    }
    clusterEnd = Math.max(clusterEnd, occupiedEnd(event))
    cluster.push(event)
  }
  flush()
  return placed
}

export function TimeGrid({ days, blocks, snapMinutes, onOpenBlock, onCreate, onMove, describe }: TimeGridProps) {
  const scroller = useRef<HTMLDivElement>(null)
  const columns = useRef<HTMLDivElement>(null)
  const gesture = useRef<GridGesture | null>(null)
  const saving = useRef(false)
  const [preview, setPreview] = useState<GridPreview | null>(null)
  const [visibleHours, setVisibleHours] = useState({ from: 6, to: 22 })

  const dayStarts = useMemo(() => days.map((day) => localDay(day).getTime()), [days])
  const periodKey = `${dayStarts[0]}:${days.length}`
  const step = snapMinutes * MINUTE

  const events = useMemo(() => {
    const list: GridEvent[] = []
    for (const block of blocks) {
      const startDay = localDay(new Date(block.startMs)).getTime()
      const index = dayStarts.indexOf(startDay)
      if (index < 0) continue
      const { title, color, unnamed } = describe(block)
      list.push({ block, title, color, unnamed, note: block.note })
    }
    return list
  }, [blocks, dayStarts, describe])

  const layout = useMemo(() => layoutOverlaps(events), [events])

  // Only render the hours near the viewport: a 24h grid with 48 slot lines is cheap,
  // but keeping the DOM small is what makes scrolling stay at 60fps.
  useEffect(() => {
    const element = scroller.current
    if (!element) return
    const update = () => {
      const from = Math.max(0, Math.floor(element.scrollTop / HOUR_HEIGHT) - 2)
      const to = Math.min(24, Math.ceil((element.scrollTop + element.clientHeight) / HOUR_HEIGHT) + 2)
      setVisibleHours((current) => (current.from === from && current.to === to ? current : { from, to }))
    }
    update()
    element.addEventListener('scroll', update, { passive: true })
    return () => element.removeEventListener('scroll', update)
  }, [])

  // Scroll to the current hour (today) or the day's first event.
  //
  // This waits for layout: setting scrollTop before the canvas has its full height is
  // silently ignored, which is why the grid kept opening at 00:00.
  const scrolledFor = useRef('')
  useEffect(() => {
    const element = scroller.current
    if (!element) return
    if (scrolledFor.current === periodKey) return
    const inView = events.filter((event) => dayStarts.includes(localDay(new Date(event.block.startMs)).getTime()))
    const isToday = days.length === 1 && dayKey(days[0]) === dayKey(new Date())
    const targetMs = isToday
      ? Date.now() - 30 * 60_000
      : inView.length > 0
        ? Math.min(...inView.map((event) => event.block.startMs))
        : dayStarts[0] + 8 * 60 * 60_000
    const minutes = Math.max(0, (targetMs - localDay(new Date(targetMs)).getTime()) / 60_000)
    let wanted = Math.max(0, minutes * PX_PER_MINUTE - 40)
    // Never open on an empty stretch: if nothing would be on screen at "now", jump to
    // the closest event instead of showing a blank evening.
    const tops = inView.map((event) => (event.block.startMs - localDay(new Date(event.block.startMs)).getTime()) / 60_000 * PX_PER_MINUTE)
    if (tops.length > 0) {
      const viewport = element.clientHeight || 600
      const onScreen = tops.some((top) => top >= wanted - 8 && top <= wanted + viewport - 24)
      if (!onScreen) {
        const nearest = tops.reduce((best, top) => Math.abs(top - wanted) < Math.abs(best - wanted) ? top : best, tops[0])
        wanted = Math.max(0, nearest - 40)
      }
    }
    // The first paint can have a different viewport height, so an early scrollTop is
    // clamped short and then never corrected. Re-apply for a few frames until layout
    // settles, then stop touching the scroll position.
    let tries = 0
    let timer = 0
    const apply = () => {
      if (scrolledFor.current === periodKey) return
      if (element.scrollHeight > element.clientHeight) element.scrollTop = wanted
      tries += 1
      if (tries < 6) {
        timer = window.setTimeout(apply, 80)
      } else {
        scrolledFor.current = periodKey
      }
    }
    const frame = window.requestAnimationFrame(apply)
    return () => {
      window.cancelAnimationFrame(frame)
      window.clearTimeout(timer)
    }
  }, [days, dayStarts, events, periodKey])

  const releaseGesture = useCallback(() => {
    const current = gesture.current
    if (!current) return
    gesture.current = null
    const element = scroller.current
    if (element?.hasPointerCapture(current.pointerId)) element.releasePointerCapture(current.pointerId)
  }, [])

  const cancelGesture = useCallback(() => {
    if (!gesture.current) return
    releaseGesture()
    setPreview(null)
  }, [releaseGesture])

  useEffect(() => {
    const escape = (event: KeyboardEvent) => {
      if (event.key === 'Escape') cancelGesture()
    }
    window.addEventListener('blur', cancelGesture)
    window.addEventListener('keydown', escape)
    return () => {
      window.removeEventListener('blur', cancelGesture)
      window.removeEventListener('keydown', escape)
    }
  }, [cancelGesture])

  useEffect(() => cancelGesture(), [periodKey, step, cancelGesture])

  function startGesture(event: ReactPointerEvent, dayIndex: number, action: GestureAction) {
    if (event.button !== 0 || !event.isPrimary || gesture.current || saving.current) return
    const grid = columns.current
    const element = scroller.current
    if (!grid || !element) return
    event.preventDefault()
    element.setPointerCapture(event.pointerId)
    const point = { x: event.clientX, y: event.clientY }
    gesture.current = {
      action, pointerId: event.pointerId, dayIndex, origin: point,
      originYInGrid: point.y - grid.getBoundingClientRect().top,
      point, active: false,
    }
    scrolledFor.current = periodKey
  }

  function previewAt(current: GridGesture): GridPreview | null {
    const grid = columns.current?.getBoundingClientRect()
    const viewport = scroller.current?.getBoundingClientRect()
    const { x, y } = current.point
    if (!grid || !viewport || x < grid.left || x >= grid.right || y < viewport.top || y >= viewport.bottom) return null

    const { action, originYInGrid } = current
    const dayIndex = action.mode === 'move'
      ? Math.floor((x - grid.left) / grid.width * days.length)
      : current.dayIndex
    const dayStart = dayStarts[dayIndex]
    const dayEnd = Math.min(nextDay(days[dayIndex]).getTime(), dayStart + DAY_MINUTES * MINUTE)
    const snap = (pixels: number) => Math.round(pixels / (PX_PER_MINUTE * snapMinutes)) * step
    const yInGrid = y - grid.top

    if (action.mode === 'create') {
      const start = Math.max(dayStart, Math.min(dayEnd - step, dayStart + snap(originYInGrid)))
      const end = Math.max(dayStart, Math.min(dayEnd, dayStart + snap(yInGrid)))
      const startMs = Math.min(start, end)
      return { dayIndex, blockId: null, startMs, endMs: Math.max(start, end, startMs + step) }
    }

    // Recompute from the block at pointer-down, using the current grid origin to include scrolling.
    const block = action.block
    const delta = snap(yInGrid - originYInGrid)
    const duration = block.endMs - block.startMs
    const minimum = Math.min(step, duration)
    let { startMs, endMs } = block
    if (action.mode === 'move') {
      const target = startMs + delta + dayStart - dayStarts[current.dayIndex]
      startMs = Math.max(dayStart, Math.min(dayEnd - MINUTE, target))
      endMs = startMs + duration
    } else if (action.mode === 'start' && delta !== 0) {
      startMs = Math.max(dayStart, Math.min(dayEnd - MINUTE, endMs - minimum, startMs + delta))
    } else if (action.mode === 'end' && delta !== 0) {
      endMs = Math.max(startMs + minimum, Math.min(Math.max(dayEnd, endMs), endMs + delta))
    }
    return { dayIndex, blockId: block.id, startMs, endMs }
  }

  function updatePreview(current: GridGesture) {
    const next = previewAt(current)
    setPreview((previous) => previous?.dayIndex === next?.dayIndex && previous?.blockId === next?.blockId
      && previous?.startMs === next?.startMs && previous?.endMs === next?.endMs ? previous : next)
  }

  function trackPointer(current: GridGesture, event: ReactPointerEvent) {
    current.point = { x: event.clientX, y: event.clientY }
    const threshold = Math.min(3, snapMinutes * PX_PER_MINUTE)
    if (Math.hypot(current.point.x - current.origin.x, current.point.y - current.origin.y) >= threshold) {
      current.active = true
    }
  }

  function pointerMove(event: ReactPointerEvent) {
    const current = gesture.current
    if (current?.pointerId !== event.pointerId) return
    trackPointer(current, event)
    if (current.active) updatePreview(current)
  }

  function pointerUp(event: ReactPointerEvent<HTMLDivElement>) {
    const current = gesture.current
    if (current?.pointerId !== event.pointerId || event.button !== 0) return
    trackPointer(current, event)
    const final = previewAt(current)
    const { action } = current
    releaseGesture()

    if (final && action.mode !== 'create' && current.active
      && (action.block.startMs !== final.startMs || action.block.endMs !== final.endMs)) {
      // The preview stays in place while the ledger saves and refreshes the block.
      saving.current = true
      setPreview(final)
      const finish = () => {
        saving.current = false
        setPreview(null)
      }
      void onMove(action.block, final.startMs, final.endMs).then(finish, finish)
      return
    }

    setPreview(null)
    if (action.mode === 'create') {
      if (final) onCreate(final.startMs, final.endMs, event.currentTarget)
    } else if (!current.active && final) {
      onOpenBlock(action.block, action.anchor)
    }
  }

  function pointerCancel(event: ReactPointerEvent) {
    if (gesture.current?.pointerId === event.pointerId) cancelGesture()
  }

  const hours: number[] = []
  for (let hour = visibleHours.from; hour < visibleHours.to; hour += 1) {
    hours.push(hour)
  }

  const selection = preview?.blockId === null ? preview : null
  return (
    <div
      className="grid-scroller"
      ref={scroller}
      onPointerMove={pointerMove}
      onPointerUp={pointerUp}
      onPointerCancel={pointerCancel}
      onLostPointerCapture={pointerCancel}
      onScroll={() => {
        const current = gesture.current
        if (current?.active) updatePreview(current)
      }}
    >
      <div className="grid-canvas" style={{ height: GRID_HEIGHT }}>
        <div className="grid-axis" aria-hidden="true">
          {hours.map((hour) => (
            <span key={hour} className="grid-axis-label" style={{ transform: `translate3d(0, ${hour * HOUR_HEIGHT}px, 0)` }}>
              {String(hour).padStart(2, '0')}:00
            </span>
          ))}
        </div>
        <div ref={columns} className="grid-columns" style={{ gridTemplateColumns: `repeat(${days.length}, minmax(0, 1fr))` }}>
          {days.map((day, dayIndex) => (
            <div
              key={dayKey(day)}
              className="grid-column"
              data-date={dayKey(day)}
              onPointerDown={(event) => startGesture(event, dayIndex, { mode: 'create' })}
            >
              {hours.map((hour) => (
                <div key={hour} className="grid-line" style={{ transform: `translate3d(0, ${hour * HOUR_HEIGHT}px, 0)` }} />
              ))}
              {selection?.dayIndex === dayIndex && (
                <div
                  className="grid-selection"
                  style={{
                    transform: `translate3d(0, ${(selection.startMs - dayStarts[dayIndex]) / MINUTE * PX_PER_MINUTE}px, 0)`,
                    height: (selection.endMs - selection.startMs) / MINUTE * PX_PER_MINUTE,
                  }}
                />
              )}
            </div>
          ))}
          {events.map((event) => {
            const entry = layout.get(event.block.id)
            const leftFrac = entry?.leftFrac ?? 0
            const widthFrac = entry?.widthFrac ?? 1
            const zIndex = entry?.zIndex ?? 1
            const cascaded = entry?.cascaded ?? false
            const active = preview?.blockId === event.block.id
            const startMs = active ? preview.startMs : event.block.startMs
            const endMs = active ? preview.endMs : event.block.endMs
            const dayIndex = active ? preview.dayIndex : dayStarts.indexOf(localDay(new Date(startMs)).getTime())
            const top = (startMs - dayStarts[dayIndex]) / MINUTE * PX_PER_MINUTE
            const rawHeight = (endMs - startMs) / 60_000 * PX_PER_MINUTE
            // Notion Calendar style: floor very short sessions to an 18px glass pill and
            // trim 1px off the bottom so back-to-back sessions keep a crisp hairline gap.
            const height = Math.max(18, rawHeight - 1)
            const sliver = rawHeight < 21
            const palette = eventPalette(event.color)
            // Under 38px switch to single-line [Title start]; >= 52px allow 2-line title wrap.
            const compact = height < 38
            const tall = height >= 52
            return (
              <div
                key={event.block.id}
                className="grid-event"
                data-block-id={event.block.id}
                data-dragging={active || undefined}
                data-compact={compact || undefined}
                data-tall={tall || undefined}
                data-sliver={sliver || undefined}
                data-cascaded={cascaded || undefined}
                title={`${event.title} ${clock(startMs)}–${clock(endMs)}`}
                role="button"
                tabIndex={0}
                aria-label={`${event.title} ${clock(startMs)}–${clock(endMs)}`}
                style={{
                  left: `calc((100% / ${days.length}) * ${dayIndex + leftFrac} + 2px)`,
                  width: `calc((100% / ${days.length}) * ${widthFrac} - 4px)`,
                  transform: `translate3d(0, ${top}px, 0)`,
                  height,
                  zIndex: active ? 5 : zIndex,
                  // Plain rgba: the relative-colour syntax is unreliable in WebView2.
                  background: cascaded ? `linear-gradient(${palette.tint}, ${palette.tint}), rgb(14 20 18 / 92%)` : palette.tint,
                  borderColor: palette.border,
                  borderLeftColor: palette.accent,
                  ['--event-accent' as string]: palette.accent,
                  ['--event-tint-hover' as string]: cascaded
                    ? `linear-gradient(${palette.tintHover}, ${palette.tintHover}), rgb(14 20 18 / 94%)`
                    : palette.tintHover,
                  ['--event-border-hover' as string]: palette.borderHover,
                } as CSSProperties}
                onPointerDown={(pointerEvent) => {
                  const target = pointerEvent.target
                  const edge = target instanceof HTMLElement ? target.dataset.resize : undefined
                  const mode = edge === 'start' || edge === 'end' ? edge : 'move'
                  startGesture(pointerEvent, dayIndex, { mode, block: event.block, anchor: pointerEvent.currentTarget })
                }}
                onClick={(clickEvent) => {
                  // Pointer clicks are handled on release. Assistive technology can invoke a click directly.
                  if (clickEvent.detail === 0) onOpenBlock(event.block, clickEvent.currentTarget)
                }}
                onKeyDown={(keyEvent) => {
                  if (keyEvent.key === 'Enter' || keyEvent.key === ' ') {
                    keyEvent.preventDefault()
                    onOpenBlock(event.block, keyEvent.currentTarget as HTMLElement)
                  }
                }}
              >
                <span className="grid-event-body">
                  <strong>{event.title}</strong>
                  <span className="grid-event-time">
                    {compact && days.length > 1 ? clock(startMs) : `${clock(startMs)}–${clock(endMs)}`}
                  </span>
                  {event.note && <span className="grid-event-note">{event.note}</span>}
                </span>
                <span className="grid-resizer grid-resizer-start" data-resize="start" />
                <span className="grid-resizer grid-resizer-end" data-resize="end" />
              </div>
            )
          })}
        </div>
      </div>
    </div>
  )
}
