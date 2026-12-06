import { CalendarCheck, CalendarDays, Check, Pencil, Sparkles, Timer, X } from 'lucide-react'
import { useEffect, useEffectEvent, useRef, useState, type CSSProperties, type FormEvent } from 'react'
import { bridge } from './bridge'
import { t } from './i18n'
import { clock, errorMessage, MINUTE, minuteNow, minutesBetween, normalizeHex, projectColor, type Block, type Project, type RpgRewardNotice, type Snapshot } from './ledger'
import { Button } from './ui'
import './quick.css'

/** Six seconds of grace to adjust a session that is already on the calendar. */
const AUTO_DISMISS_MS = 6000
const DEFAULT_MINUTES = 25
const editorSelector = 'input, textarea, select, [contenteditable="true"]'
/** The pill shows at most this many project chips before collapsing to a select. */
const CHIP_LIMIT = 5

type CompletionPatch = Omit<Parameters<typeof bridge.updateCompletedBlock>[0], 'id'>

export function QuickCard({ snapshot, reward }: { snapshot: Snapshot; reward?: RpgRewardNotice | null }) {
  const completionId = snapshot.completionBlockId ?? null
  const completion = snapshot.blocks.find((block) => block.id === completionId)
  return <QuickHud key={completionId ?? 'manual'} completionId={completionId} completion={completion} projects={snapshot.projects} reward={reward} />
}

function QuickHud({ completionId, completion, projects, reward }: {
  completionId: number | null
  completion?: Block
  projects: Project[]
  reward?: RpgRewardNotice | null
}) {
  const card = useRef<HTMLElement>(null)
  const noteInput = useRef<HTMLInputElement>(null)
  const progress = useRef<HTMLDivElement>(null)
  const remaining = useRef(AUTO_DISMISS_MS)
  const mounted = useRef(false)
  const closing = useRef(false)
  const creating = useRef(false)
  const writeTail = useRef(Promise.resolve())
  const latestSaved = useRef<Block>(undefined)
  const projectRequest = useRef(0)
  const [savedBlock, setSavedBlock] = useState<Block>()
  const [writes, setWrites] = useState(0)
  const [dismissing, setDismissing] = useState(false)
  const [hovered, setHovered] = useState(false)
  const [choosingProject, setChoosingProject] = useState(false)
  const [projectOverride, setProjectOverride] = useState<number | null>()
  const [noteDraft, setNoteDraft] = useState<string | null>(null)
  const [savingNote, setSavingNote] = useState(false)
  const [error, setError] = useState('')
  const [manualEnd] = useState(minuteNow)
  const [manualMinutes, setManualMinutes] = useState(DEFAULT_MINUTES)
  const [bannerReward, setBannerReward] = useState<RpgRewardNotice | null>(null)
  const seenRewardId = useRef<number | null>(reward?.id ?? null)

  useEffect(() => {
    if (!reward || reward.id === seenRewardId.current) return
    seenRewardId.current = reward.id
    setBannerReward(reward)
    const timer = window.setTimeout(() => setBannerReward(null), 2600)
    return () => window.clearTimeout(timer)
  }, [reward])

  const block = completionId === null ? savedBlock : completion && (savedBlock ?? completion)
  const manual = completionId === null && !block
  const hasInterval = Boolean(block) || manual
  const noteOpen = noteDraft !== null && hasInterval
  const busy = writes > 0
  const locked = dismissing || (manual && busy)
  const paused = hovered || noteOpen || choosingProject || busy || dismissing || Boolean(error)
  const showCountdown = completionId !== null && Boolean(block)
  const minutes = block ? minutesBetween(block.startMs, block.endMs) : manualMinutes
  const end = block?.endMs ?? manualEnd
  const start = block?.startMs ?? end - minutes * MINUTE
  const range = `${clock(start)}–${clock(end)}`
  const projectId = projectOverride === undefined ? block?.projectId ?? null : projectOverride
  const project = projects.find((item) => item.id === projectId)
  const sourceName = block?.sourceName?.trim()
  const accent = (block?.sourceColor && normalizeHex(block.sourceColor)) || (project && projectColor(project))
  const title = block ? sourceName || (block.isImported ? t('未命名') : t('Focus session'))
    : manual ? t('Manual entry') : t('时段已不可用')

  async function close(openCalendar = false) {
    if (closing.current) return
    closing.current = true
    setDismissing(true)
    await writeTail.current
    if (!mounted.current) return
    // Reconcile RPG contracts right after user confirms/dismisses so any triggered
    // daily completion or 25m combo slides out its 2.2s battle banner before hiding.
    if (block) {
      try {
        const settled = await bridge.rpgReconcile()
        if (settled && mounted.current) {
          seenRewardId.current = settled.id
          setBannerReward(settled)
          await new Promise((resolve) => window.setTimeout(resolve, 2200))
        }
      } catch {
        // Ignore offline/transient errors when closing the HUD.
      }
    }
    if (!mounted.current) return
    try {
      await bridge.hideCard()
      if (openCalendar) await bridge.showCalendar()
    } catch (reason) {
      setError(t(errorMessage(reason)))
      closing.current = false
      setDismissing(false)
    }
  }

  function queueWrite(write: () => Promise<Block | undefined>) {
    if (closing.current) return Promise.resolve(false)
    setWrites((count) => count + 1)
    setError('')
    const result = writeTail.current.then(async () => {
      try {
        const updated = await write()
        if (updated) {
          latestSaved.current = updated
          setSavedBlock(updated)
        }
        return true
      } catch (reason) {
        setError(t(errorMessage(reason)))
        return false
      } finally {
        setWrites((count) => count - 1)
      }
    })
    writeTail.current = result.then(() => undefined)
    return result
  }

  function editCompleted(target: Block, change: (current: Block) => CompletionPatch | undefined) {
    return queueWrite(async () => {
      const patch = change(latestSaved.current ?? target)
      if (patch) return bridge.updateCompletedBlock({ id: target.id, ...patch })
    })
  }

  function adjust(delta: number) {
    if (closing.current || creating.current) return
    if (manual) {
      setManualMinutes((value) => Math.max(1, value + delta))
    } else if (block) {
      void editCompleted(block, (current) => {
        const length = minutesBetween(current.startMs, current.endMs)
        const next = Math.max(1, length + delta)
        if (next !== length) return { minutes: next }
      })
    }
  }

  function chooseProject(id: number | null) {
    if (closing.current || creating.current) return
    setProjectOverride(id)
    if (!block) return
    const request = ++projectRequest.current
    void editCompleted(block, (current) => current.projectId === id ? undefined : { projectId: id }).then(() => {
      if (request === projectRequest.current) setProjectOverride(undefined)
    })
  }

  async function createManual(note = '') {
    if (closing.current || creating.current || !manual) return
    creating.current = true
    const saved = await queueWrite(() => bridge.saveBlock({ id: null, startMs: start, endMs: end, projectId, note }))
    if (saved) {
      setNoteDraft(null)
      void close()
    }
    creating.current = false
  }

  function openNote() {
    if (!hasInterval || locked || noteOpen) return
    setError('')
    setNoteDraft(block?.note ?? '')
  }

  async function submitNote(event: FormEvent) {
    event.preventDefault()
    if (noteDraft === null || locked || savingNote) return
    if (manual) {
      void createManual(noteDraft)
    } else if (block) {
      setSavingNote(true)
      const saved = await editCompleted(block, (current) => current.note === noteDraft ? undefined : { note: noteDraft })
      setSavingNote(false)
      if (saved) setNoteDraft(null)
    }
  }

  const onKey = useEffectEvent((event: KeyboardEvent) => {
    if (event.isComposing || event.keyCode === 229 || event.defaultPrevented) return
    if (event.key === 'Escape') {
      event.preventDefault()
      void close()
      return
    }
    if (!hasInterval || event.ctrlKey || event.metaKey || event.altKey) return
    if (event.target instanceof HTMLElement && event.target.closest(editorSelector)) return
    const key = event.key.toLowerCase()
    if (key === ' ' || key === 'n') {
      event.preventDefault()
      openNote()
      return
    }
    // Arrow keys trim the duration: left/down one minute, right/up one minute,
    // and Shift turns any of them into five minutes.
    if (event.key === 'ArrowLeft' || event.key === 'ArrowDown') {
      event.preventDefault()
      adjust(event.shiftKey ? -5 : -1)
      return
    }
    if (event.key === 'ArrowRight' || event.key === 'ArrowUp') {
      event.preventDefault()
      adjust(event.shiftKey ? 5 : 1)
      return
    }
    const match = projects.find((item) => item.shortcut.toLowerCase() === key)
    if (match) {
      event.preventDefault()
      chooseProject(match.id)
    }
  })

  const onWheel = useEffectEvent((event: WheelEvent) => {
    if (!hasInterval || event.ctrlKey || event.metaKey || event.altKey) return
    if (event.target instanceof Element && event.target.closest(editorSelector)) return
    const delta = event.deltaY || event.deltaX
    if (delta === 0) return
    event.preventDefault()
    adjust((delta < 0 ? 1 : -1) * (event.shiftKey ? 5 : 1))
  })

  useEffect(() => {
    mounted.current = true
    const element = card.current
    const keyListener = (event: KeyboardEvent) => onKey(event)
    const wheelListener = (event: WheelEvent) => onWheel(event)
    window.addEventListener('keydown', keyListener)
    element?.addEventListener('wheel', wheelListener, { passive: false })
    return () => {
      mounted.current = false
      window.removeEventListener('keydown', keyListener)
      element?.removeEventListener('wheel', wheelListener)
    }
  }, [])

  useEffect(() => {
    if (noteOpen) noteInput.current?.focus()
  }, [noteOpen])

  const finishCountdown = useEffectEvent(() => {
    if (!paused) void close()
  })

  useEffect(() => {
    if (!showCountdown || paused || !progress.current) return
    const line = progress.current
    const started = performance.now()
    const initial = remaining.current
    let frame: number
    function draw(now: number) {
      remaining.current = Math.max(0, initial - (now - started))
      line.style.transform = `scaleX(${remaining.current / AUTO_DISMISS_MS})`
    }
    function tick(now: number) {
      draw(now)
      if (remaining.current > 0) frame = window.requestAnimationFrame(tick)
      else finishCountdown()
    }
    frame = window.requestAnimationFrame(tick)
    return () => {
      window.cancelAnimationFrame(frame)
      draw(performance.now())
    }
  }, [showCountdown, paused])

  /** Chips for the first few projects, keyed 1-9, with the rest behind a select. */
  const chips = projects.filter((item) => item.shortcut && item.shortcut.length === 1).slice(0, CHIP_LIMIT)
  const overflow = projects.length > chips.length

  return (
    <main className="quick-hud-stage">
      <section
        ref={card}
        className="quick-hud"
        style={accent ? { '--hud-accent': accent } as CSSProperties : undefined}
        aria-label={t('Focus card')}
        onPointerEnter={() => setHovered(true)}
        onPointerLeave={() => setHovered(false)}
        onPointerDownCapture={() => {
          if (!document.hasFocus()) void bridge.focusCard().catch(() => undefined)
        }}
      >
        {/* Row 1: identity, then the duration micro-adjust cluster, then close. */}
        <div className="quick-hud-primary">
          <div className="quick-hud-identity">
            <span className="quick-hud-mark" aria-hidden="true">{project?.emoji.trim() || <Timer />}</span>
            <span className="quick-hud-label">
              <strong title={title}>{title}</strong>
              {noteOpen && error
                ? <span className="quick-hud-error" role="alert" title={error}>{error}</span>
                : hasInterval && <span className="quick-hud-range">{range}</span>}
            </span>
          </div>
          {hasInterval && (
            <div className="quick-hud-nudges" role="group" aria-label={t('Adjust duration')}>
              <Button size="icon" variant="ghost" aria-label={t('Subtract 5 minutes')} title={t('Subtract 5 minutes')}
                disabled={locked || (minutes <= 1 && !busy)} onClick={() => adjust(-5)}>-5</Button>
              <Button size="icon" variant="ghost" aria-label={t('Subtract 1 minute')} title={t('Subtract 1 minute')}
                disabled={locked || (minutes <= 1 && !busy)} onClick={() => adjust(-1)}>-1</Button>
              <output className="quick-hud-duration" aria-label={t('Duration in minutes')}>{minutes}<small>m</small></output>
              <Button size="icon" variant="ghost" aria-label={t('Add 1 minute')} title={t('Add 1 minute')}
                disabled={locked} onClick={() => adjust(1)}>+1</Button>
              <Button size="icon" variant="ghost" aria-label={t('Add 5 minutes')} title={t('Add 5 minutes')}
                disabled={locked} onClick={() => adjust(5)}>+5</Button>
            </div>
          )}
          <Button size="icon" variant="ghost" className="quick-hud-close" aria-label={t('关闭')} title={t('关闭（Esc）')}
            aria-keyshortcuts="Escape" disabled={dismissing} onClick={() => void close()}>
            <X />
          </Button>
        </div>

        {/* Row 2: project chips on the left, note trigger on the right. */}
        <div className="quick-hud-secondary">
          {noteOpen ? (
            <form className="quick-hud-note" onSubmit={(event) => void submitNote(event)}>
              <input ref={noteInput} data-quick-note aria-label={t('Note')} placeholder={t('补一句备注…')}
                value={noteDraft} readOnly={locked || savingNote} onChange={(event) => setNoteDraft(event.target.value)} />
              <Button type="submit" size="icon" variant="ghost" aria-label={manual ? t('Save block') : t('保存备注')}
                title={manual ? t('Save block') : t('保存备注（Enter）')} disabled={locked || savingNote}>
                <Check />
              </Button>
            </form>
          ) : (
            <div className="quick-hud-feedback">
              {error ? <span className="quick-hud-error" role="alert" title={error}>{error}</span>
                : busy ? <span role="status">{t('正在保存…')}</span>
                  : block && <span className="quick-hud-saved" role="status"><CalendarCheck aria-hidden="true" /> {t('已记入日历')}</span>}
            </div>
          )}
          {hasInterval && !noteOpen && chips.length > 0 && (
            <div className="quick-hud-chips" role="group" aria-label={t('项目归类')}>
              {chips.map((item) => (
                <button key={item.id} type="button" className="quick-hud-chip" data-active={item.id === projectId || undefined}
                  style={{ '--chip-color': projectColor(item) } as CSSProperties}
                  aria-pressed={item.id === projectId} title={`${item.name}（${item.shortcut}）`} disabled={locked}
                  onClick={() => chooseProject(item.id)}>
                  <kbd>{item.shortcut}</kbd>
                </button>
              ))}
              {overflow && (
                <select className="quick-hud-more" aria-label={t('更多项目')} value={projectId ?? ''} disabled={locked}
                  onFocus={() => setChoosingProject(true)} onBlur={() => setChoosingProject(false)}
                  onChange={(event) => chooseProject(event.target.value ? Number(event.target.value) : null)}>
                  <option value="">…</option>
                  {projects.map((item) => <option key={item.id} value={item.id}>{item.name}</option>)}
                </select>
              )}
            </div>
          )}
          {hasInterval && !noteOpen && chips.length === 0 && (
            <label className="quick-hud-project" title={project?.name || t('Project')}>
              <select aria-label={t('项目归类')} value={project?.id ?? ''} disabled={locked}
                onFocus={() => setChoosingProject(true)} onBlur={() => setChoosingProject(false)}
                onChange={(event) => chooseProject(event.target.value ? Number(event.target.value) : null)}>
                <option value="">{t('Unassigned')}</option>
                {projects.map((item) => <option key={item.id} value={item.id}>{item.name}</option>)}
              </select>
            </label>
          )}
          {hasInterval && !noteOpen && (
            <Button size="icon" variant="ghost" className="quick-hud-pencil" aria-label={block?.note ? t('编辑备注') : t('添加备注')}
              title={t('备注（Space / N）')} aria-keyshortcuts="Space N"
              disabled={locked} onClick={openNote}>
              <Pencil />
            </Button>
          )}
          {manual && !noteOpen && <Button size="sm" className="quick-hud-save" disabled={locked} onClick={() => void createManual()}>{t('Save')}</Button>}
          {!hasInterval && <Button size="sm" variant="ghost" onClick={() => void close(true)} disabled={dismissing}><CalendarDays /> {t('打开日历')}</Button>}
        </div>

        {bannerReward && (
          <div className="quick-hud-reward" role="status">
            <Sparkles aria-hidden="true" />
            <span><strong>{bannerReward.headline}</strong> {bannerReward.detail}</span>
          </div>
        )}
        {showCountdown && <div className="quick-hud-progress" aria-hidden="true"><div ref={progress} /></div>}
      </section>
    </main>
  )
}
