import { Calendar, Clock, Flame, Sparkles, X } from 'lucide-react'
import { useEffect, useState } from 'react'
import { bridge, subscribeNudge } from './bridge'
import { durationLabel, type NudgePayload } from './ledger'
import { Button } from './ui'

export function NudgeApp() {
  const [payload, setPayload] = useState<NudgePayload | null>(null)

  useEffect(() => {
    document.documentElement.style.background = 'transparent'
    let stop: (() => void) | undefined
    void subscribeNudge(
      (next) => setPayload(next),
      () => setPayload(null),
    ).then((unsub) => { stop = unsub })

    const syncLatest = () => {
      void bridge.getSnapshot().then((snap) => {
        if (snap.latestNudge) setPayload(snap.latestNudge)
      }).catch(() => {})
    }
    syncLatest()
    window.addEventListener('focus', syncLatest)
    document.addEventListener('visibilitychange', syncLatest)

    return () => {
      stop?.()
      window.removeEventListener('focus', syncLatest)
      document.removeEventListener('visibilitychange', syncLatest)
    }
  }, [])

  // Auto-dismiss after 24s if left untouched so it never permanently obstructs the screen.
  useEffect(() => {
    if (!payload) return
    const timer = window.setTimeout(() => {
      void bridge.dismissNudge()
    }, 24_000)
    return () => window.clearTimeout(timer)
  }, [payload])

  if (!payload) return null

  return (
    <div className="app quick-app">
      <main className="nudge-stage">
        <section className="nudge-card" data-persona={payload.persona} role="dialog" aria-label="AI 督学提醒">
          <header className="nudge-head">
            <div className="nudge-badge-row">
              <span className="nudge-persona-pill">
                <Flame aria-hidden="true" /> {payload.personaLabel}
              </span>
              <span className="nudge-gogh-pill" data-online={payload.goghRunning || undefined}>
                <i aria-hidden="true" />
                {payload.goghRunning ? 'gogh 运行中' : 'gogh 未开机'}
              </span>
              {payload.usedLlm && <span className="nudge-ai-pill"><Sparkles aria-hidden="true" /> AI</span>}
            </div>
            <button
              type="button"
              className="nudge-close-btn"
              aria-label="关闭督学提醒"
              onClick={() => void bridge.dismissNudge()}
            >
              <X />
            </button>
          </header>

          <div className="nudge-body">
            <h1>{payload.title}</h1>
            <p>{payload.message}</p>
          </div>

          {payload.targetGaps.length > 0 && (
            <div className="nudge-gaps">
              {payload.targetGaps.slice(0, 2).map((gap) => (
                <span key={gap.projectId} className="nudge-gap-chip">
                  <strong>{gap.projectName}</strong>
                  <em>还差 {durationLabel(gap.remainingMinutes)}</em>
                </span>
              ))}
            </div>
          )}

          <footer className="nudge-actions">
            <Button
              size="sm"
              variant="default"
              onClick={() => {
                void bridge.showCalendar()
                void bridge.dismissNudge()
              }}
            >
              <Calendar /> 马上学习
            </Button>
            <Button size="sm" variant="outline" onClick={() => void bridge.dismissNudge(15)}>
              <Clock /> 再摸 15 分钟
            </Button>
            <Button size="sm" variant="ghost" onClick={() => void bridge.dismissNudge()}>
              知道了
            </Button>
          </footer>
        </section>
      </main>
    </div>
  )
}
