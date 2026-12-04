import { Component, StrictMode, useCallback, useEffect, useRef, useState, type ReactNode } from 'react'
import { createRoot } from 'react-dom/client'
import { bridge, demoSnapshot, native, subscribeLedger, windowLabel } from './bridge'
import { Calendar } from './calendar'
import { errorMessage, type Appearance, type Snapshot } from './ledger'
import { QuickCard } from './quick'
import { Atmosphere, Brand, Button, glassStyle, Notice, type NoticeData } from './ui'
import './styles.css'
import { t } from './i18n'

const quick = windowLabel === 'quick'
// `?demo=1` renders the generic student-day fixture instead of the real ledger, in the
// browser preview and (via FOCUS_LEDGER_DEMO) in the native window — used only for
// screenshots, never mixed with real data.
const demo = new URLSearchParams(location.search).has('demo')

// A render crash must never leave a blank window: surface it on screen instead.
function CrashNotice({ message }: { message: string }) {
  return (
    <main className="loading-stage">
      <section className="glass loading-panel" role="alert">
        <Brand compact />
        <p>{message}</p>
      </section>
    </main>
  )
}

class ErrorBoundary extends Component<{ children: ReactNode }, { message: string }> {
  state = { message: '' }

  static getDerivedStateFromError(error: unknown) {
    return { message: error instanceof Error ? error.message : String(error) }
  }

  render() {
    if (this.state.message) return <CrashNotice message={this.state.message} />
    return this.props.children
  }
}

function App() {
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null)
  const [preview, setPreview] = useState<Appearance | null>(null)
  const [promptVersion, setPromptVersion] = useState(0)
  const [loadError, setLoadError] = useState('')
  const [notice, setNotice] = useState<NoticeData | null>(null)
  const [cardHidden, setCardHidden] = useState(false)
  const refreshRequest = useRef(0)
  const resetPrompt = useRef(false)

  const refresh = useCallback(async () => {
    if (demo) {
      setSnapshot(demoSnapshot())
      setLoadError('')
      return
    }
    const request = ++refreshRequest.current
    try {
      const next = await bridge.getSnapshot()
      if (request !== refreshRequest.current) return
      setSnapshot(next)
      setLoadError('')
      if (resetPrompt.current) {
        resetPrompt.current = false
        setPromptVersion((version) => version + 1)
      }
    } catch (reason) {
      if (request === refreshRequest.current) setLoadError(errorMessage(reason))
    }
  }, [])

  useEffect(() => {
    let disposed = false
    let unsubscribe: (() => void) | undefined
    const update = () => { if (!disposed) void refresh() }
    const opened = () => {
      if (disposed) return
      setCardHidden(false)
      resetPrompt.current = true
      update()
    }
    // Unmounting the tree is what actually frees the renderer: a hidden window that
    // keeps its DOM still costs a webview process.
    const hidden = () => { if (!disposed) setCardHidden(true) }
    update()
    void subscribeLedger(update, quick ? opened : undefined, quick ? hidden : undefined).then((stop) => {
      if (disposed) stop()
      else {
        unsubscribe = stop
        update()
      }
    }).catch((reason) => {
      if (!disposed) setNotice({ text: errorMessage(reason), isError: true })
    })
    window.addEventListener('focus', update)
    return () => {
      disposed = true
      refreshRequest.current += 1
      unsubscribe?.()
      window.removeEventListener('focus', update)
    }
  }, [refresh])

  useEffect(() => {
    if (!notice) return
    const timer = window.setTimeout(() => setNotice(null), notice.isError ? 6000 : 3500)
    return () => window.clearTimeout(timer)
  }, [notice])

  const preferences = snapshot?.preferences
  const style = glassStyle({ ...preferences, glassOpacity: preview?.glassOpacity ?? preferences?.glassOpacity ?? 72 })
  const wallpaperPath = native ? preferences?.bakedWallpaperPath : preferences?.wallpaperPath
  document.documentElement.style.background = quick ? 'transparent' : '#070b0a'

  return (
    <div className={quick ? 'app quick-app' : 'app'} style={style}>
      {/* The quick card shares the calendar's wallpaper behind its glass tint, so the
          two windows read as one app. */}
      <Atmosphere wallpaperPath={wallpaperPath ?? null} />
      {snapshot ? (
        quick
          ? (cardHidden ? null : <QuickCard key={promptVersion} snapshot={snapshot} />)
          : <Calendar snapshot={snapshot} onRefresh={refresh} onPreview={setPreview} onNotice={setNotice} />
      ) : (
        <main className="loading-stage">
          <section className="glass loading-panel">
            <Brand compact />
            <p role={loadError ? 'alert' : 'status'}>{loadError || 'Opening your ledger…'}</p>
            {loadError && <Button size="sm" variant="outline" onClick={() => void refresh()}>{t('Try again')}</Button>}
            {quick && <Button size="sm" variant="ghost" onClick={() => void bridge.hideCard().catch((reason) => setLoadError(errorMessage(reason)))}>{t('Hide card')}</Button>}
          </section>
        </main>
      )}
      <Notice data={loadError && snapshot ? { text: loadError, isError: true } : notice} />
    </div>
  )
}

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <ErrorBoundary>
      <App />
    </ErrorBoundary>
  </StrictMode>,
)

