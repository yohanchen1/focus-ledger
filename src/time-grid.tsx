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
import { clock, dayKey, localDay, minutesBetween, type Block, type Project } from './ledger'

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
  onMove: (block: Block, startMs: number, endMs: number) => void
  /** Resolves the display title for a block; kept out of the grid so it stays generic. */
  describe: (block: Block) => { title: string; color: string; unnamed: boolean }
}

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
const LABEL_FOOTPRINT_MS = 15 * 60_000

function occupiedEnd(event: GridEvent) {
  const duration = event.block.endMs - event.block.startMs
  return duration < LABEL_FOOTPRINT_MS
    ? event.block.endMs + (LABEL_FOOTPRINT_MS - duration)
    : event.block.endMs
}

function layoutOverlaps(events: GridEvent[]) {
  const sorted = events.slice().sort((a, b) => a.block.startMs - b.block.startMs || a.block.id - b.block.id)
  const placed = new Map<number, { column: number; total: number }>()
  let cluster: GridEvent[] = []
  let clusterEnd = Number.NEGATIVE_INFINITY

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
    for (const event of cluster) {
      placed.set(event.block.id, { column: columnOf.get(event.block.id) ?? 0, total: columns.length })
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
  const [creating, setCreating] = useState<{ dayIndex: number; originMs: number; currentMs: number } | null>(null)
  const [visibleHours, setVisibleHours] = useState({ from: 6, to: 22 })
  /**
   * Live drag state, kept in a ref as well as React state.
   *
   * The pointer handlers must see the newest position, and a `useEffect` that depends on
   * the drag state re-registers `pointermove`/`pointerup` on every frame — each re-run
   * closes over a stale `dragging`, so the block lagged behind the cursor and the commit
   * on release used a stale interval. The ref is the source of truth; the state only
   * exists so the block re-renders at its new position.
   */
  const drag = useRef<{
    block: Block
    mode: 'move' | 'start' | 'end'
    originY: number
    originX: number
    startMs: number
    endMs: number
    moved: boolean
  } | null>(null)
  const [dragView, setDragView] = useState<{ block: Block; startMs: number; endMs: number } | null>(null)

  const dayStarts = useMemo(() => days.map((day) => localDay(day).getTime()), [days])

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
    const signature = `${dayKey(days[0])}:${days.length}`
    if (scrolledFor.current === signature) return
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
      if (element.scrollHeight > element.clientHeight) element.scrollTop = wanted
      tries += 1
      if (tries < 6) {
        timer = window.setTimeout(apply, 80)
      } else {
        scrolledFor.current = signature
      }
    }
    const frame = window.requestAnimationFrame(apply)
    return () => {
      window.cancelAnimationFrame(frame)
      window.clearTimeout(timer)
    }
  }, [days, dayStarts, events])

  /** Converts a pointer position into a snapped local minute on the given day. */
  const minuteAt = useCallback((clientY: number, dayIndex: number, rect: DOMRect) => {
    const raw = (clientY - rect.top) / PX_PER_MINUTE
    const snapped = Math.round(raw / snapMinutes) * snapMinutes
    return dayStarts[dayIndex] + Math.max(0, Math.min(DAY_MINUTES, snapped)) * 60_000
  }, [dayStarts, snapMinutes])

  /** Registers the create-by-drag listeners once, so the selection tracks the cursor. */
  const beginCreate = useCallback((dayIndex: number, originMs: number, clientY: number) => {
    setCreating({ dayIndex, originMs, currentMs: originMs })
    const move = (event: PointerEvent) => {
      const element = scroller.current
      if (!element) return
      const column = element.querySelectorAll<HTMLElement>('.grid-column')[dayIndex]
      const rect = (column ?? element).getBoundingClientRect()
      const currentMs = minuteAt(event.clientY, dayIndex, rect)
      setCreating((current) => (current ? { ...current, currentMs } : null))
    }
    const finish = () => {
      window.removeEventListener('pointermove', move)
      window.removeEventListener('pointerup', finish)
      window.removeEventListener('pointercancel', finish)
      setCreating((final) => {
        if (final) {
          const startMs = Math.min(final.originMs, final.currentMs)
          const endMs = Math.max(final.originMs, final.currentMs)
          const target = scroller.current
          if (target) onCreate(startMs, Math.max(endMs, startMs + snapMinutes * 60_000), target)
        }
        return null
      })
    }
    window.addEventListener('pointermove', move)
    window.addEventListener('pointerup', finish)
    window.addEventListener('pointercancel', finish)
  }, [minuteAt, onCreate, snapMinutes])

  /** Applies a pointer position to the live drag, snapping to the grid. */
  const applyDrag = useCallback((clientX: number, clientY: number) => {
    const current = drag.current
    const element = scroller.current
    if (!current || !element) return
    const rect = element.getBoundingClientRect()
    const deltaMinutes = Math.round(((clientY - current.originY) / PX_PER_MINUTE) / snapMinutes) * snapMinutes
    // Day columns are the scroller's width minus the time axis; measure the real column
    // pitch from the rendered columns so a drag lands in the column under the cursor.
    const column = element.querySelector<HTMLElement>('.grid-column')
    const pitch = column?.getBoundingClientRect().width || rect.width / days.length
    const deltaDays = Math.round((clientX - current.originX) / pitch)
    const dayShift = deltaDays * 86_400_000
    let startMs = current.startMs
    let endMs = current.endMs
    if (current.mode === 'move') {
      startMs += deltaMinutes * 60_000 + dayShift
      endMs += deltaMinutes * 60_000 + dayShift
    } else if (current.mode === 'end') {
      endMs = Math.max(startMs + snapMinutes * 60_000, endMs + deltaMinutes * 60_000)
    } else {
      startMs = Math.min(endMs - snapMinutes * 60_000, startMs + deltaMinutes * 60_000)
    }
    current.startMs = startMs
    current.endMs = endMs
    current.moved = true
    setDragView({ block: current.block, startMs, endMs })
  }, [days.length, snapMinutes])

  /** Registers the drag listeners once per drag, reading the ref for live values. */
  const beginDrag = useCallback((block: Block, mode: 'move' | 'start' | 'end', clientX: number, clientY: number) => {
    drag.current = {
      block, mode, originY: clientY, originX: clientX,
      startMs: block.startMs, endMs: block.endMs, moved: false,
    }
    setDragView({ block, startMs: block.startMs, endMs: block.endMs })
    const move = (event: PointerEvent) => applyDrag(event.clientX, event.clientY)
    const finish = () => {
      window.removeEventListener('pointermove', move)
      window.removeEventListener('pointerup', finish)
      window.removeEventListener('pointercancel', finish)
      const final = drag.current
      drag.current = null
      setDragView(null)
      if (final?.moved && (final.startMs !== final.block.startMs || final.endMs !== final.block.endMs)) {
        onMove(final.block, final.startMs, final.endMs)
      }
    }
    window.addEventListener('pointermove', move)
    window.addEventListener('pointerup', finish)
    window.addEventListener('pointercancel', finish)
  }, [applyDrag, onMove])

  function startDrag(event: ReactPointerEvent, block: Block, mode: 'move' | 'start' | 'end') {
    event.stopPropagation()
    event.preventDefault()
    ;(event.currentTarget as HTMLElement).setPointerCapture?.(event.pointerId)
    beginDrag(block, mode, event.clientX, event.clientY)
  }

  const hours: number[] = []
  for (let hour = visibleHours.from; hour < visibleHours.to; hour += 1) {
    hours.push(hour)
  }

  return (
    <div className="grid-scroller" ref={scroller}>
      <div className="grid-canvas" style={{ height: GRID_HEIGHT }}>
        <div className="grid-axis" aria-hidden="true">
          {hours.map((hour) => (
            <span key={hour} className="grid-axis-label" style={{ transform: `translate3d(0, ${hour * HOUR_HEIGHT}px, 0)` }}>
              {String(hour).padStart(2, '0')}:00
            </span>
          ))}
        </div>
        <div className="grid-columns" style={{ gridTemplateColumns: `repeat(${days.length}, minmax(0, 1fr))` }}>
          {days.map((day, dayIndex) => (
            <div
              key={dayKey(day)}
              className="grid-column"
              data-date={dayKey(day)}
              onPointerDown={(event) => {
                if (event.button !== 0) return
                if (drag.current) return
                const rect = event.currentTarget.getBoundingClientRect()
                const origin = minuteAt(event.clientY, dayIndex, rect)
                beginCreate(dayIndex, origin, event.clientY)
              }}
            >
              {hours.map((hour) => (
                <div key={hour} className="grid-line" style={{ transform: `translate3d(0, ${hour * HOUR_HEIGHT}px, 0)` }} />
              ))}
              {creating?.dayIndex === dayIndex && (
                <div
                  className="grid-selection"
                  style={{
                    transform: `translate3d(0, ${(Math.min(creating.originMs, creating.currentMs) - dayStarts[dayIndex]) / 60_000 * PX_PER_MINUTE}px, 0)`,
                    height: Math.max(snapMinutes, minutesBetween(Math.min(creating.originMs, creating.currentMs), Math.max(creating.originMs, creating.currentMs))) * PX_PER_MINUTE,
                  }}
                />
              )}
            </div>
          ))}
          {events.map((event) => {
            const entry = layout.get(event.block.id)
            const column = entry?.column ?? 0
            const total = entry?.total ?? 1
            const active = dragView?.block.id === event.block.id
            const startMs = active ? dragView.startMs : event.block.startMs
            const endMs = active ? dragView.endMs : event.block.endMs
            const dayIndex = Math.max(0, dayStarts.indexOf(localDay(new Date(startMs)).getTime()))
            const top = (startMs - dayStarts[dayIndex]) / 60_000 * PX_PER_MINUTE
            // Keep the block proportional. A tall minimum made several one-minute
            // sessions in the same half hour overlap each other, so the floor is small;
            // the name still shows on a label that overflows the sliver, and the
            // cluster layout keeps neighbouring short labels apart.
            const rawHeight = (endMs - startMs) / 60_000 * PX_PER_MINUTE
            const height = Math.max(7, rawHeight)
            const sliver = height < 16
            const palette = eventPalette(event.color)
            // Under ~40px there is no room for two lines, so the block goes single-line.
            const compact = height < 40
            return (
              <div
                key={event.block.id}
                className="grid-event"
                data-block-id={event.block.id}
                data-dragging={active || undefined}
                data-compact={compact || undefined}
                data-sliver={sliver || undefined}
                title={`${event.title} ${clock(startMs)}–${clock(endMs)}`}
                role="button"
                tabIndex={0}
                aria-label={`${event.title} ${clock(startMs)}–${clock(endMs)}`}
                style={{
                  left: `calc((100% / ${days.length}) * ${dayIndex + column / total} + 2px)`,
                  width: `calc((100% / ${days.length}) / ${total} - 4px)`,
                  transform: `translate3d(0, ${top}px, 0)`,
                  height,
                  // Plain rgba: the relative-colour syntax is unreliable in WebView2.
                  background: palette.tint,
                  borderColor: palette.border,
                  borderLeftColor: palette.accent,
                  ['--event-accent' as string]: palette.accent,
                  ['--event-tint-hover' as string]: palette.tintHover,
                  ['--event-border-hover' as string]: palette.borderHover,
                } as CSSProperties}
                onPointerDown={(pointerEvent) => startDrag(pointerEvent, event.block, 'move')}
                onClick={(clickEvent) => {
                  clickEvent.stopPropagation()
                  // A drag that actually moved must not also open the editor.
                  if (drag.current?.moved) return
                  onOpenBlock(event.block, clickEvent.currentTarget as HTMLElement)
                }}
                onKeyDown={(keyEvent) => {
                  if (keyEvent.key === 'Enter' || keyEvent.key === ' ') {
                    keyEvent.preventDefault()
                    onOpenBlock(event.block, keyEvent.currentTarget as HTMLElement)
                  }
                }}
              >
                <span className="grid-event-time">{clock(startMs)}–{clock(endMs)}</span>
                <strong>{event.title}</strong>
                {event.note && <span className="grid-event-note">{event.note}</span>}
                <span
                  className="grid-resizer grid-resizer-start"
                  onPointerDown={(pointerEvent) => startDrag(pointerEvent, event.block, 'start')}
                />
                <span
                  className="grid-resizer grid-resizer-end"
                  onPointerDown={(pointerEvent) => startDrag(pointerEvent, event.block, 'end')}
                />
              </div>
            )
          })}
        </div>
      </div>
    </div>
  )
}
