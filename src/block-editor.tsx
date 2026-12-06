import { GitMerge, Scissors, Trash2 } from 'lucide-react'
import { useEffect, useRef, useState, type FormEvent } from 'react'
import { bridge } from './bridge'
import {
  adjacentBlocks, clock, dateTimeInput, dayKey, durationLabel, errorMessage, MINUTE, minutesBetween,
  parseLocalMinute, type Block, type Pending, type Snapshot,
} from './ledger'
import { Button, type NoticeData } from './ui'
import { t } from './i18n'

export type BlockEditorTarget =
  | { kind: 'existing'; id: number }
  | { kind: 'new'; startMs: number; endMs: number; pending?: Pending }

export type UndoEntry =
  | { kind: 'restore-block'; label: string; before: Block }
  | { kind: 'recreate-block'; label: string; block: Block }
  | { kind: 'unmerge'; label: string; mergedId: number; first: Block; second: Block }

interface BlockEditorProps {
  target: BlockEditorTarget
  snapshot: Snapshot
  onRefresh: () => Promise<void>
  onClose: () => void
  onNotice: (notice: NoticeData) => void
  onPushUndo?: (entry: UndoEntry) => void
}

export function blockTimeRange({ startMs, endMs }: Pick<Block, 'startMs' | 'endMs'>) {
  const nextDate = dayKey(new Date(startMs)) !== dayKey(new Date(endMs))
  return `${clock(startMs)}–${clock(endMs)}${nextDate ? ` (${dayKey(new Date(endMs))})` : ''}`
}

export function BlockEditor({ target, snapshot, onRefresh, onClose, onNotice, onPushUndo }: BlockEditorProps) {
  const block = target.kind === 'existing' ? snapshot.blocks.find((entry) => entry.id === target.id) : undefined
  const pending = target.kind === 'new' ? target.pending : undefined
  const [projectOverride, setProjectOverride] = useState<number | null | undefined>()
  const [nameOverride, setNameOverride] = useState<string>()
  const [noteOverride, setNoteOverride] = useState<string>()
  const [start, setStart] = useState(() => target.kind === 'new' ? dateTimeInput(target.startMs) : '')
  const [end, setEnd] = useState(() => target.kind === 'new' ? dateTimeInput(target.endMs) : '')
  const [action, setAction] = useState<'split' | 'merge' | 'delete' | null>(null)
  const [customSplit, setCustomSplit] = useState<string>()
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const inFlight = useRef(false)
  const cancelDelete = useRef<HTMLButtonElement>(null)
  const projectId = projectOverride === undefined ? block?.projectId ?? null : projectOverride
  const project = snapshot.projects.find((item) => item.id === projectId)
  const note = noteOverride ?? block?.note ?? ''
  const minutes = block ? minutesBetween(block.startMs, block.endMs) : 0
  const midpoint = block ? block.startMs + Math.floor(minutes / 2) * MINUTE : 0
  const neighbors = block ? adjacentBlocks(block, snapshot.blocks) : []
  // Merge is offered for any touching block, but same-project pairs are listed first
  // and labelled, since those are the merges the user actually means.
  const mergeable = neighbors.slice().sort((a, b) => {
    const aSame = a.projectId === block?.projectId ? 0 : 1
    const bSame = b.projectId === block?.projectId ? 0 : 1
    return aSame - bSame || a.startMs - b.startMs
  })

  useEffect(() => {
    if (action === 'delete') cancelDelete.current?.focus()
  }, [action])

  /** The name shown on the block; editable because gogh records none for most saves. */
  const sessionName = nameOverride ?? block?.sourceName ?? ''

  async function run(operation: () => Promise<unknown>, message: string, close = false) {
    if (inFlight.current) return
    inFlight.current = true
    setBusy(true)
    setError('')
    try {
      await operation()
      await onRefresh()
      setAction(null)
      setCustomSplit(undefined)
      onNotice({ text: t(message) })
      if (close) onClose()
    } catch (reason) {
      setError(errorMessage(reason))
    } finally {
      inFlight.current = false
      setBusy(false)
    }
  }

  function save(event: FormEvent) {
    event.preventDefault()
    if (block) {
      const before = { ...block }
      void run(async () => {
        await bridge.saveBlock({ ...block, projectId, note, name: sessionName.trim() || null })
        onPushUndo?.({ kind: 'restore-block', label: '编辑时段', before })
      }, 'Block saved.', true)
      return
    }
    if (target.kind !== 'new') return
    const startMs = start === dateTimeInput(target.startMs) ? target.startMs : parseLocalMinute(start)
    const endMs = end === dateTimeInput(target.endMs) ? target.endMs : parseLocalMinute(end)
    if (startMs === null || endMs === null || endMs <= startMs) {
      setError(t('Enter a valid local start and an end after it.'))
      return
    }
    if (pending) {
      const minutes = minutesBetween(startMs, endMs)
      const duration = minutesBetween(pending.startMs, pending.endMs)
      void run(() => bridge.placePending({
        id: pending.id, startMs, minutes: minutes === duration ? null : minutes, projectId, note,
      }), 'Session placed.', true)
      return
    }
    void run(() => bridge.saveBlock({ id: null, startMs, endMs, projectId, note, name: sessionName.trim() || null }), 'Block added.', true)
  }

  function nudge(block: Block, offset: number) {
    const before = { ...block }
    const delta = offset * MINUTE
    void run(async () => {
      await bridge.saveBlock({ ...block, startMs: block.startMs + delta, endMs: block.endMs + delta })
      onPushUndo?.({ kind: 'restore-block', label: '移动时段', before })
    }, 'Block moved.')
  }

  /** Changes the length, keeping the end anchored exactly as the HUD does. */
  function resize(block: Block, deltaMinutes: number) {
    const current = minutesBetween(block.startMs, block.endMs)
    const next = Math.max(1, current + deltaMinutes)
    if (next === current) return
    const before = { ...block }
    void run(
      async () => {
        await bridge.updateCompletedBlock({ id: block.id, minutes: next })
        onPushUndo?.({ kind: 'restore-block', label: '调整时长', before })
      },
      'Duration updated.',
    )
  }

  function split(block: Block, time: number | null) {
    if (time === null || time <= block.startMs || time >= block.endMs) {
      setError('Choose a local minute inside this block.')
      return
    }
    void run(() => bridge.splitBlock(block.id, time), 'Block split.')
  }

  function toggleAction(next: typeof action) {
    setError('')
    setAction(action === next ? null : next)
  }

  if (target.kind === 'existing' && !block) return <p className="muted">This block is no longer on the calendar.</p>

  return (
    <>
      {block && (
        <>
          {/* The session's real name first; the project is shown as the grouping below. */}
          <div className="editor-name">
            <strong>{block.sourceName?.trim() || (block.isImported ? t('未命名') : t('手动记录'))}</strong>
            <span className="editor-project-tag">
              {project?.emoji} {project?.name ?? t('未分类')}
            </span>
          </div>
          <div className="editor-timing">
            <time dateTime={dateTimeInput(block.startMs)}>{blockTimeRange(block)}</time>
            <span>{durationLabel(minutes)}</span>
          </div>
        </>
      )}
      {block && (
        <div className="nudge-controls" role="group" aria-label={t('调整时长')}>
          <span>{t('调整时长')}</span>
          {[-5, -1, 1, 5].map((delta) => (
            <Button key={delta} variant="outline" size="sm" disabled={busy || (delta < 0 && minutes <= Math.abs(delta))}
              aria-label={`${delta < 0 ? t('Subtract') : t('Add')} ${Math.abs(delta)} ${t('minutes')}`}
              onClick={() => resize(block, delta)}>{delta < 0 ? '−' : '+'}{Math.abs(delta)}m</Button>
          ))}
        </div>
      )}
      {block && (
        <div className="nudge-controls" role="group" aria-label="Move the whole block">
          <span>{t('Move by')}</span>
          {[-5, -1, 1, 5].map((offset) => (
            <Button key={offset} variant="outline" size="sm" disabled={busy}
              aria-label={`Move block ${Math.abs(offset)} minute${Math.abs(offset) === 1 ? '' : 's'} ${offset < 0 ? 'earlier' : 'later'}`}
              onClick={() => nudge(block, offset)}>{offset < 0 ? '−' : '+'}{Math.abs(offset)}m</Button>
          ))}
        </div>
      )}
      <form className="block-form" onSubmit={save}>
        {target.kind === 'new' && (
          <div className="time-fields">
            <label className="field">{t('Start')}
              <input required type="datetime-local" value={start} onChange={(event) => setStart(event.target.value)} />
            </label>
            <label className="field">{t('End')}
              <input required type="datetime-local" value={end} onChange={(event) => setEnd(event.target.value)} />
            </label>
          </div>
        )}
        <label className="field">{t('名称')}
          <input value={sessionName} placeholder={t('给这个时段起个名字（如 p与np）')}
            onChange={(event) => setNameOverride(event.target.value)}
            onKeyDown={(event) => { if (event.key === 'Enter') event.currentTarget.blur() }} />
        </label>
        {(snapshot.goghPresets?.length ?? 0) > 0 && (
          <div className="preset-chips" role="group" aria-label={t('gogh 计时器预设')}>
            <span>{t('gogh 计时器预设')}</span>
            {snapshot.goghPresets?.map((preset) => (
              <button key={preset} type="button" className="preset-chip"
                aria-pressed={sessionName === preset}
                onClick={() => setNameOverride(preset)}>{preset}</button>
            ))}
          </div>
        )}
        <label className="field">{t('Project')}
          <select value={projectId ?? ''} onChange={(event) => setProjectOverride(event.target.value ? Number(event.target.value) : null)}>
            <option value="">{t('Unassigned')}</option>
            {snapshot.projects.map((project) => (
              <option key={project.id} value={project.id}>{project.emoji ? `${project.emoji} ` : ''}{project.name}</option>
            ))}
          </select>
        </label>
        <label className="field">{t('Note')}
          <textarea rows={2} value={note} onChange={(event) => setNoteOverride(event.target.value)} />
        </label>
        <div className="editor-save"><Button size="sm" type="submit" disabled={busy}>{pending ? t('Place session') : t('Save block')}</Button></div>
      </form>
      {block && (
        <>
          <div className="editor-actions">
            <Button variant="ghost" size="sm" disabled={busy || minutes < 2} aria-expanded={action === 'split'} onClick={() => toggleAction('split')}>
              <Scissors /> {t('Split')}
            </Button>
            <Button variant="ghost" size="sm" disabled={busy || neighbors.length === 0} aria-expanded={action === 'merge'}
              title={neighbors.length === 0 ? 'Merge requires a block that shares a boundary.' : undefined}
              onClick={() => toggleAction('merge')}><GitMerge /> {t('Merge')}</Button>
            <Button className="remove-block" variant="ghost" size="sm" disabled={busy} aria-expanded={action === 'delete'}
              onClick={() => toggleAction('delete')}><Trash2 /> {t('Remove')}</Button>
          </div>
          {action === 'split' && (
            <div className="editor-action-detail">
              <Button variant="outline" size="sm" disabled={busy} onClick={() => split(block, midpoint)}>Split at midpoint ({clock(midpoint)})</Button>
              <label className="field">{t('Custom split time')}
                <input type="datetime-local" value={customSplit ?? dateTimeInput(midpoint)} onChange={(event) => setCustomSplit(event.target.value)} />
              </label>
              <Button variant="outline" size="sm" disabled={busy}
                onClick={() => split(block, customSplit === undefined ? midpoint : parseLocalMinute(customSplit))}>{t('Split at this time')}</Button>
            </div>
          )}
          {action === 'merge' && (
            <div className="editor-action-detail" role="group" aria-label="Adjacent blocks">
              {mergeable.map((neighbor) => {
                const project = snapshot.projects.find((item) => item.id === neighbor.projectId)
                const sameProject = neighbor.projectId === block.projectId
                return (
                  <Button key={neighbor.id} variant="outline" size="sm" disabled={busy} className="merge-choice"
                    title={sameProject ? t('同一项目，可直接合并') : t('不同项目，合并后以当前时段的项目为准')}
                    onClick={() => {
                      const first = { ...block }
                      const second = { ...neighbor }
                      void run(async () => {
                        await bridge.mergeBlocks(block.id, neighbor.id)
                        onPushUndo?.({ kind: 'unmerge', label: '合并时段', mergedId: block.id, first, second })
                      }, 'Blocks merged.')
                    }}>
                    <span>{clock(neighbor.startMs)}–{clock(neighbor.endMs)}</span>
                    <span>{project?.name ?? t('Unassigned')}</span>
                    {sameProject && <em className="merge-same">{t('同项目')}</em>}
                  </Button>
                )
              })}
            </div>
          )}
          {action === 'delete' && (
            <div className="editor-action-detail delete-confirmation" role="group" aria-label="Confirm block removal">
              <p>{t('Remove this block?')}</p>
              <div>
                <Button variant="outline" size="sm" ref={cancelDelete} onClick={() => toggleAction(null)}>{t('Cancel')}</Button>
                <Button variant="danger" size="sm" disabled={busy}
                  onClick={() => {
                    const removed = { ...block }
                    void run(async () => {
                      await bridge.deleteBlock(block.id)
                      onPushUndo?.({ kind: 'recreate-block', label: '删除时段', block: removed })
                    }, 'Block removed.', true)
                  }}>{t('Delete')}</Button>
              </div>
            </div>
          )}
        </>
      )}
      {error && <p className="field-error" role="alert">{error}</p>}
    </>
  )
}
