import { Component, StrictMode, useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { createRoot } from 'react-dom/client'
import { getVersion } from '@tauri-apps/api/app'
import { check, type Update } from '@tauri-apps/plugin-updater'
import { relaunch } from '@tauri-apps/plugin-process'
import { bridge, demoSnapshot, native, subscribeLedger, windowLabel } from './bridge'
import { Calendar } from './calendar'
import { errorMessage, type Appearance, type RpgRewardNotice, type Snapshot, type UpdaterController } from './ledger'
import { NudgeApp } from './nudge'
import { QuickCard } from './quick'
import { Atmosphere, Brand, Button, glassStyle, Notice, type NoticeData } from './ui'
import './styles.css'
import { t } from './i18n'

const quick = windowLabel === 'quick'
const isNudge = windowLabel === 'nudge'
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
  const [promptVersion, setPromptVersion] = useState(0)
  const [loadError, setLoadError] = useState('')
  const [notice, setNotice] = useState<NoticeData | null>(null)
  const [cardHidden, setCardHidden] = useState(false)
  const [latestReward, setLatestReward] = useState<RpgRewardNotice | null>(null)
  const appRef = useRef<HTMLDivElement>(null)
  const cardHiddenRef = useRef(false)
  const lastRefreshAt = useRef(0)
  const refreshRequest = useRef(0)
  const resetPrompt = useRef(false)

  // Apply live glass-opacity preview via non-inherited --pane-opacity on .calendar-pane
  // so dragging sliders invalidates 1 element instead of cascading style recalc across 550+ nodes.
  const handlePreview = useCallback((next: Appearance | null) => {
    const pane = appRef.current?.querySelector<HTMLElement>('.calendar-pane')
    if (!pane) return
    if (!next) {
      pane.style.removeProperty('--pane-opacity')
      return
    }
    pane.style.setProperty('--pane-opacity', String(Math.min(95, Math.max(20, next.glassOpacity)) / 100))
  }, [])

  // App-level updater state: survives closing Settings and supports startup auto-check + progress.
  const pendingUpdate = useRef<Update | null>(null)
  const updateBusy = useRef(false)
  const [appVersion, setAppVersion] = useState(native ? '…' : '0.1.4（预览）')
  const [updateState, setUpdateState] = useState<Pick<UpdaterController, 'status' | 'availableVersion' | 'notes' | 'progress' | 'message'>>({
    status: 'idle',
    availableVersion: null,
    notes: null,
    progress: null,
    message: '',
  })

  useEffect(() => {
    if (!native || quick) return
    getVersion().then(setAppVersion).catch(() => setAppVersion('—'))
  }, [])

  const checkForUpdate = useCallback(async (silent = false) => {
    if (!native || updateBusy.current) return
    updateBusy.current = true
    if (!silent) {
      setUpdateState((prev) => ({ ...prev, status: 'checking', progress: null, message: t('正在检查更新…') }))
    }
    try {
      const update = await check({ timeout: 15000 })
      if (pendingUpdate.current && pendingUpdate.current !== update) {
        void pendingUpdate.current.close().catch(() => undefined)
      }
      if (!update) {
        pendingUpdate.current = null
        setUpdateState({
          status: 'up-to-date',
          availableVersion: null,
          notes: null,
          progress: null,
          message: silent ? '' : t('已是最新版本。'),
        })
        if (!silent) setNotice({ text: t('已是最新版本。') })
        return
      }
      pendingUpdate.current = update
      const msg = t('发现新版本 v{version}，点击立即更新。', { version: update.version })
      setUpdateState({
        status: 'available',
        availableVersion: update.version,
        notes: update.body ?? null,
        progress: null,
        message: msg,
      })
      setNotice({ text: msg })
    } catch (reason) {
      if (!silent) {
        const detail = errorMessage(reason)
        const friendly = detail.includes('timed out') || detail.includes('timeout')
          ? '连接 GitHub Releases 超时，请检查网络或代理后重试。'
          : detail
        setUpdateState({
          status: 'error',
          availableVersion: null,
          notes: null,
          progress: null,
          message: t('检查更新失败：{detail}', { detail: friendly }),
        })
        setNotice({ text: friendly, isError: true })
      }
    } finally {
      updateBusy.current = false
    }
  }, [])

  const installUpdate = useCallback(async () => {
    if (!native || updateBusy.current) return
    updateBusy.current = true
    try {
      const update = pendingUpdate.current ?? await check({ timeout: 15000 })
      if (!update) {
        setUpdateState({ status: 'up-to-date', availableVersion: null, notes: null, progress: null, message: t('已是最新版本。') })
        setNotice({ text: t('已是最新版本。') })
        return
      }
      pendingUpdate.current = update
      let totalBytes = 0
      let downloadedBytes = 0
      setUpdateState({
        status: 'downloading',
        availableVersion: update.version,
        notes: update.body ?? null,
        progress: 0,
        message: t('正在下载新版本 v{version}…', { version: update.version }),
      })
      await update.downloadAndInstall((event) => {
        if (event.event === 'Started') {
          totalBytes = event.data.contentLength ?? 0
          downloadedBytes = 0
          setUpdateState((prev) => ({ ...prev, status: 'downloading', progress: 0 }))
        } else if (event.event === 'Progress') {
          downloadedBytes += event.data.chunkLength
          const pct = totalBytes > 0 ? Math.min(99, Math.round((downloadedBytes / totalBytes) * 100)) : null
          setUpdateState((prev) => ({
            ...prev,
            status: 'downloading',
            progress: pct,
            message: pct !== null ? `正在下载 v${update.version}（${pct}%）…` : `正在下载 v${update.version}…`,
          }))
        } else if (event.event === 'Finished') {
          setUpdateState((prev) => ({
            ...prev,
            status: 'installing',
            progress: 100,
            message: t('更新完成，正在重启…'),
          }))
        }
      })
      setNotice({ text: t('更新完成，正在重启…') })
      await relaunch()
    } catch (reason) {
      const detail = errorMessage(reason)
      setUpdateState((prev) => ({
        ...prev,
        status: 'error',
        progress: null,
        message: t('更新安装失败：{detail}', { detail }),
      }))
      setNotice({ text: detail, isError: true })
    } finally {
      updateBusy.current = false
    }
  }, [])

  // Silent startup update check in main window so new releases surface automatically.
  useEffect(() => {
    if (!native || quick || demo) return
    const timer = window.setTimeout(() => { void checkForUpdate(true) }, 3500)
    return () => window.clearTimeout(timer)
  }, [checkForUpdate])

  const updater: UpdaterController = useMemo(() => ({
    appVersion,
    ...updateState,
    checkNow: checkForUpdate,
    installNow: installUpdate,
  }), [appVersion, updateState, checkForUpdate, installUpdate])

  const refresh = useCallback(async () => {
    if (demo) {
      setSnapshot(demoSnapshot())
      setLoadError('')
      lastRefreshAt.current = Date.now()
      return
    }
    const request = ++refreshRequest.current
    try {
      const next = await bridge.getSnapshot()
      if (request !== refreshRequest.current) return
      lastRefreshAt.current = Date.now()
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
    const update = () => {
      if (disposed) return
      // A hidden quick card never fetches snapshots until opened again.
      if (quick && cardHiddenRef.current) return
      void refresh()
    }
    const onFocus = () => {
      if (disposed || (quick && cardHiddenRef.current)) return
      if (Date.now() - lastRefreshAt.current < 2500) return
      void refresh()
    }
    const opened = () => {
      if (disposed) return
      cardHiddenRef.current = false
      setCardHidden(false)
      resetPrompt.current = true
      void refresh()
    }
    // Unmounting the tree and muting IPC keeps a hidden quick card at ~0% idle cost.
    const hidden = () => {
      if (disposed) return
      cardHiddenRef.current = true
      setCardHidden(true)
    }
    const onReward = (reward: RpgRewardNotice) => {
      if (disposed) return
      setLatestReward(reward)
      if (!quick) {
        setNotice({ text: `${reward.headline} ${reward.detail}` })
      }
    }
    update()
    void subscribeLedger(update, quick ? opened : undefined, quick ? hidden : undefined, onReward).then((stop) => {
      if (disposed) stop()
      else unsubscribe = stop
    }).catch((reason) => {
      if (!disposed) setNotice({ text: errorMessage(reason), isError: true })
    })
    window.addEventListener('focus', onFocus)
    return () => {
      disposed = true
      refreshRequest.current += 1
      unsubscribe?.()
      window.removeEventListener('focus', onFocus)
    }
  }, [refresh])

  useEffect(() => {
    if (!notice) return
    const timer = window.setTimeout(() => setNotice(null), notice.isError ? 6000 : 3500)
    return () => window.clearTimeout(timer)
  }, [notice])

  const preferences = snapshot?.preferences
  const style = useMemo(
    () => glassStyle({ ...preferences, glassOpacity: preferences?.glassOpacity ?? 72 }),
    [preferences],
  )
  const wallpaperPath = native ? preferences?.bakedWallpaperPath : preferences?.wallpaperPath
  useEffect(() => {
    document.documentElement.style.background = quick ? 'transparent' : '#070b0a'
  }, [])

  return (
    <div ref={appRef} className={quick ? 'app quick-app' : 'app'} style={style}>
      {/* The quick card shares the calendar's wallpaper behind its glass tint, so the
          two windows read as one app. */}
      {(!quick || !cardHidden) && <Atmosphere wallpaperPath={wallpaperPath ?? null} />}
      {snapshot ? (
        quick
          ? (cardHidden ? null : <QuickCard key={promptVersion} snapshot={snapshot} reward={latestReward} />)
          : <Calendar snapshot={snapshot} updater={updater} onRefresh={refresh} onPreview={handlePreview} onNotice={setNotice} />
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
      {isNudge ? <NudgeApp /> : <App />}
    </ErrorBoundary>
  </StrictMode>,
)

