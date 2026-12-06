import {
  ArrowDownToLine, BellRing, Copy, Cpu, Download, Flame, FolderKanban, FolderOpen, HardDriveDownload,
  ImagePlus, Link2, Plus, Power, RefreshCw, Settings2, Sliders, Swords, Trash2, Upload,
} from 'lucide-react'
import { useEffect, useMemo, useRef, useState } from 'react'
import { bridge, native } from './bridge'
import { HabiticaPanel } from './habitica-panel'
import {
  durationLabel, errorMessage, normalizeHex, projectColor, type Appearance, type CloudTask,
  type LlmEndpointInfo, type NudgeConfig, type Project, type ProjectContract, type Snapshot,
  type TimeRules, type UpdaterController,
} from './ledger'
import { Button, Dialog, DialogContent, DialogTrigger, type NoticeData } from './ui'
import { t } from './i18n'

export type SettingsTab = 'appearance' | 'projects' | 'habitica' | 'ai' | 'backup'

const THINKING_FRAGMENTS = ['reasoner', 'thinking', 'think', '-r1', 'qwq', 'o1', 'o3', 'o4']

function isThinkingModel(id: string) {
  const lowered = id.toLowerCase()
  return THINKING_FRAGMENTS.some((fragment) => lowered.includes(fragment))
}

const TEMPLATE_BGE = `请帮我为「项目名称」生成用于本地向量检索的锚点短语列表。
要求：
1. 输出 8–15 个短语，用中文逗号分隔，只输出这一行，不要编号或解释。
2. 每个短语是 2–8 个字的名词或动名词，覆盖这个项目的核心主题、常见任务别名和易混说法。
3. 包含协作方、工具名、教材名等专有名词（如有），不要写完整句子。
4. 不要包含其他项目的内容。`

const TEMPLATE_LLM = `请帮我为「项目名称」写一条自动归类规则，用于判断一条专注记录是否属于该项目。
要求：
1. 用 2–4 句自然语言描述：这个项目包含哪些任务、活动、专有名词。
2. 说明哪些模糊说法（如「看资料」「整理」）在什么时间或语境下应归入本项目。
3. 明确写出不该归入本项目的边界，避免与其他项目混用。
4. 只输出规则正文，不要标题、编号或解释。`

const RULE_SLOTS = [
  ['night', '凌晨 00–06'],
  ['morning', '上午 06–12'],
  ['afternoon', '下午 12–18'],
  ['evening', '晚上 18–24'],
] as const satisfies readonly (readonly [keyof TimeRules, string])[]

const PERSONA_PRESETS = [
  { id: 'sarcastic', label: '毒舌嘲讽', hint: '杂鱼快去学习，专戳摸鱼与 gogh 未开机' },
  { id: 'drill', label: '魔鬼教官', hint: '铁血硬核报欠账分钟数，立刻归队' },
  { id: 'gentle', label: '温柔学姐', hint: '暖心鼓励陪伴，先开一个 25 分钟番茄' },
  { id: 'tactician', label: '战术军师', hint: '结合 Habitica 血量、Boss 与目标缺口' },
  { id: 'custom', label: '自定义人设', hint: '在下方自由编写任意角色语气与设定' },
] as const

interface SettingsProps {
  snapshot: Snapshot
  updater: UpdaterController
  open?: boolean
  initialTab?: SettingsTab
  onOpenChange?: (open: boolean) => void
  onPreview: (appearance: Appearance | null) => void
  onRefresh: () => Promise<void>
  onNotice: (notice: NoticeData) => void
}

export function Settings(props: SettingsProps) {
  const [internalOpen, setInternalOpen] = useState(false)
  const open = props.open ?? internalOpen
  const setOpen = (next: boolean) => {
    setInternalOpen(next)
    props.onOpenChange?.(next)
    if (!next) props.onPreview(null)
  }

  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger asChild>
        <Button variant="outline" className="settings-trigger" aria-label={t('Settings')}>
          <Settings2 /> <span>{t('Settings')}</span>
        </Button>
      </DialogTrigger>
      <DialogContent title={t('Settings')} description="自定义外观、项目契约、Habitica 任务与 AI 军师" className="settings-modal">
        {open && <SettingsForm {...props} />}
      </DialogContent>
    </Dialog>
  )
}

function SettingsForm({ snapshot, updater, initialTab, onPreview, onRefresh, onNotice }: SettingsProps) {
  const { preferences, projects, rpg } = snapshot
  const [tab, setTab] = useState<SettingsTab>(initialTab ?? 'appearance')
  useEffect(() => {
    if (initialTab) setTab(initialTab)
  }, [initialTab])

  const [appearance, setAppearance] = useState<Appearance>(() => ({
    snapMinutes: preferences.snapMinutes,
    blurPixels: preferences.blurPixels,
    glassOpacity: preferences.glassOpacity,
  }))
  const appearanceSave = useRef<number | undefined>(undefined)

  useEffect(() => {
    setAppearance({
      snapMinutes: preferences.snapMinutes,
      blurPixels: preferences.blurPixels,
      glassOpacity: preferences.glassOpacity,
    })
  }, [preferences.snapMinutes, preferences.blurPixels, preferences.glassOpacity])

  const [working, setWorking] = useState(false)
  const [error, setError] = useState('')
  const [modelBusy, setModelBusy] = useState(false)
  const [rulesBusy, setRulesBusy] = useState(false)
  const [llmBusy, setLlmBusy] = useState(false)
  const [promptView, setPromptView] = useState<'bge' | 'llm'>('bge')
  const [llm, setLlm] = useState(() => ({
    baseUrl: preferences.llmBaseUrl,
    apiKey: preferences.llmApiKey,
    model: preferences.llmModel,
  }))
  const [llmProbe, setLlmProbe] = useState<LlmEndpointInfo | null>(null)
  const [probing, setProbing] = useState(false)
  const [probeNote, setProbeNote] = useState('')
  const [backupBusy, setBackupBusy] = useState(false)
  const [autostartBusy, setAutostartBusy] = useState(false)
  const [nudgeBusy, setNudgeBusy] = useState(false)
  const [nudgeTesting, setNudgeTesting] = useState(false)
  const [nudgeDraft, setNudgeDraft] = useState<NudgeConfig>(() => snapshot.nudgeConfig ?? {
    enabled: false,
    persona: 'sarcastic',
    customPrompt: '',
    idleMinutes: 45,
    goghOfflineMinutes: 60,
    quietStart: 23,
    quietEnd: 8,
  })
  useEffect(() => {
    if (snapshot.nudgeConfig) setNudgeDraft(snapshot.nudgeConfig)
  }, [snapshot.nudgeConfig])

  const model = snapshot.model ?? { state: 'off' as const }
  const modelEnabled = preferences.semanticModelEnabled
  const llmEnabled = preferences.llmEnabled
  const bothEngines = modelEnabled && llmEnabled
  const activePrompt: 'bge' | 'llm' = bothEngines ? promptView : llmEnabled ? 'llm' : 'bge'
  const [rules, setRules] = useState<TimeRules>(() => snapshot.timeRules ?? {
    enabled: false, night: null, morning: null, afternoon: null, evening: null,
  })
  const wallpaperName = preferences.wallpaperPath?.startsWith('data:')
    ? t('Local image')
    : preferences.wallpaperPath?.split(/[\\/]/).pop()

  const contractsByProject = useMemo(() => {
    const map = new Map<number, ProjectContract>()
    for (const c of rpg?.contracts ?? []) map.set(c.projectId, c)
    return map
  }, [rpg?.contracts])

  function updateAppearance(patch: Partial<Appearance>, immediate = false) {
    const next = { ...appearance, ...patch }
    setAppearance(next)
    onPreview(next)
    window.clearTimeout(appearanceSave.current)
    const commit = () => {
      bridge.savePreferences(next)
        .then(async () => {
          onPreview(null)
          await onRefresh()
        })
        .catch((reason) => onNotice({ text: errorMessage(reason), isError: true }))
    }
    if (immediate) commit()
    else appearanceSave.current = window.setTimeout(commit, 380)
  }

  async function run(action: () => Promise<unknown>, message?: string) {
    setWorking(true)
    setError('')
    try {
      await action()
      await onRefresh()
      if (message) onNotice({ text: t(message) })
    } catch (reason) {
      setError(errorMessage(reason))
    } finally {
      setWorking(false)
    }
  }

  async function toggleModel() {
    if (modelBusy) return
    setModelBusy(true)
    try {
      await bridge.setSemanticModel(!modelEnabled)
      await onRefresh()
    } catch (reason) {
      onNotice({ text: errorMessage(reason), isError: true })
    } finally {
      setModelBusy(false)
    }
  }

  const [style, setStyle] = useState(() => ({
    accent: preferences.accentColor || '#E8B15C',
    eventTint: preferences.eventTint ?? 22,
    blockRadius: preferences.blockRadius ?? 6,
  }))
  const styleSave = useRef<number | undefined>(undefined)

  function updateStyle(patch: Partial<typeof style>) {
    const next = { ...style, ...patch }
    setStyle(next)
    window.clearTimeout(styleSave.current)
    styleSave.current = window.setTimeout(() => {
      bridge.saveStyle(next).then(onRefresh).catch((reason) => onNotice({ text: errorMessage(reason), isError: true }))
    }, 350)
  }

  async function copyTemplate(text: string, kind: 'BGE' | 'LLM') {
    try {
      await bridge.copySummary(text)
      onNotice({ text: t('已复制 {kind} 提示词模板（不含你的任何内容）', { kind }) })
    } catch (reason) {
      onNotice({ text: errorMessage(reason), isError: true })
    }
  }

  async function saveLlm(patch: Partial<{ enabled: boolean; baseUrl: string; apiKey: string; model: string }>) {
    if (llmBusy) return
    const next = {
      enabled: llmEnabled,
      baseUrl: llm.baseUrl,
      apiKey: llm.apiKey,
      model: llm.model,
      ...patch,
    }
    setLlm({ baseUrl: next.baseUrl, apiKey: next.apiKey, model: next.model })
    setLlmBusy(true)
    try {
      await bridge.saveLlmConfig(next)
      await onRefresh()
    } catch (reason) {
      onNotice({ text: errorMessage(reason), isError: true })
    } finally {
      setLlmBusy(false)
    }
  }

  async function probeLlm() {
    if (probing) return
    if (!llm.baseUrl.trim()) {
      setProbeNote(t('请先填写接口地址。'))
      return
    }
    setProbing(true)
    setProbeNote('')
    try {
      const info = await bridge.fetchLlmInfo(llm.baseUrl, llm.apiKey)
      setLlmProbe(info)
      setProbeNote(info.models.length ? '' : t('接口在线，但没有返回任何模型。'))
    } catch (reason) {
      setLlmProbe(null)
      setProbeNote(errorMessage(reason))
    } finally {
      setProbing(false)
    }
  }

  async function updateRules(patch: Partial<TimeRules>) {
    if (rulesBusy) return
    const previous = rules
    const next = { ...rules, ...patch }
    setRules(next)
    setRulesBusy(true)
    try {
      const saved = await bridge.saveTimeRules(next)
      setRules(saved)
      await onRefresh()
    } catch (reason) {
      setRules(previous)
      onNotice({ text: errorMessage(reason), isError: true })
    } finally {
      setRulesBusy(false)
    }
  }

  async function toggleAutostart(next: boolean) {
    if (autostartBusy) return
    setAutostartBusy(true)
    try {
      const enabled = await bridge.setAutostart(next)
      await onRefresh()
      onNotice({ text: enabled ? '已开启开机自启（静默驻留托盘，不写注册表）。' : '已关闭开机自启。' })
    } catch (reason) {
      onNotice({ text: errorMessage(reason), isError: true })
    } finally {
      setAutostartBusy(false)
    }
  }

  async function saveNudge(patch: Partial<NudgeConfig>) {
    if (nudgeBusy) return
    const next: NudgeConfig = { ...nudgeDraft, ...patch }
    setNudgeDraft(next)
    setNudgeBusy(true)
    try {
      const saved = await bridge.saveNudgeConfig(next)
      setNudgeDraft(saved)
      await onRefresh()
    } catch (reason) {
      onNotice({ text: errorMessage(reason), isError: true })
    } finally {
      setNudgeBusy(false)
    }
  }

  async function testNudgeNow() {
    if (nudgeTesting) return
    setNudgeTesting(true)
    try {
      await bridge.triggerNudgeTest()
    } catch (reason) {
      onNotice({ text: errorMessage(reason), isError: true })
    } finally {
      setNudgeTesting(false)
    }
  }

  async function handleExportJson() {
    if (backupBusy) return
    setBackupBusy(true)
    try {
      const path = await bridge.exportBackupJson()
      if (path) onNotice({ text: `已导出 JSON 备份：${path}` })
    } catch (reason) {
      onNotice({ text: errorMessage(reason), isError: true })
    } finally {
      setBackupBusy(false)
    }
  }

  async function handleExportCsv() {
    if (backupBusy) return
    setBackupBusy(true)
    try {
      const path = await bridge.exportBlocksCsv()
      if (path) onNotice({ text: `已导出 CSV：${path}` })
    } catch (reason) {
      onNotice({ text: errorMessage(reason), isError: true })
    } finally {
      setBackupBusy(false)
    }
  }

  async function handleImportJson() {
    if (backupBusy) return
    setBackupBusy(true)
    try {
      const report = await bridge.importBackupJson()
      if (report) {
        await onRefresh()
        onNotice({ text: `已导入备份：新增 ${report.projects} 个项目、${report.blocks} 个专注时段。` })
      }
    } catch (reason) {
      onNotice({ text: errorMessage(reason), isError: true })
    } finally {
      setBackupBusy(false)
    }
  }

  async function addProject() {
    const used = new Set(projects.map((item) => item.shortcut.toLowerCase()))
    const shortcut = '123456789'.split('').find((key) => !used.has(key)) ?? ''
    try {
      await bridge.saveProject({ id: null, name: t('新项目'), emoji: '•', shortcut, color: '#7C9CBF', bgeKeywords: '', llmPrompt: '' })
      await onRefresh()
    } catch (reason) {
      onNotice({ text: errorMessage(reason), isError: true })
    }
  }

  const modelLabel: Record<typeof model.state, string> = {
    off: t('已关闭'),
    loading: t('正在准备本地模型…'),
    ready: t('本地模型已就绪'),
    failed: t('模型加载失败'),
  }

  const isUpdateBusy = updater.status === 'checking' || updater.status === 'downloading' || updater.status === 'installing'
  const isCloud = rpg?.profile.mode === 'habitica'

  const navItems: { id: SettingsTab; label: string; badge?: string; icon: typeof Sliders }[] = [
    { id: 'appearance', label: '外观与日历', icon: Sliders },
    { id: 'projects', label: '项目与契约', badge: String(projects.length), icon: FolderKanban },
    {
      id: 'habitica',
      label: 'Habitica 与角色',
      badge: isCloud
        ? ((rpg?.cloudStats?.points ?? 0) > 0 ? `+${rpg?.cloudStats?.points}点` : '云端')
        : `Lv.${rpg?.profile.lvl ?? 1}`,
      icon: Swords,
    },
    { id: 'ai', label: 'AI 归类与督学', badge: nudgeDraft.enabled ? '督学中' : undefined, icon: Cpu },
    { id: 'backup', label: '备份与更新', badge: updater.status === 'available' ? '新版' : undefined, icon: HardDriveDownload },
  ]

  return (
    <div className="settings-shell">
      <nav className="settings-nav" aria-label="设置分类">
        <div className="settings-nav-list">
          {navItems.map(({ id, label, badge, icon: Icon }) => (
            <button
              key={id}
              type="button"
              className="settings-nav-item"
              data-active={tab === id || undefined}
              onClick={() => setTab(id)}
            >
              <Icon aria-hidden="true" />
              <span>{label}</span>
              {badge && <em className="settings-nav-badge">{badge}</em>}
            </button>
          ))}
        </div>
        <div className="settings-nav-foot">
          <span>Focus Ledger</span>
          <small>v{updater.appVersion}</small>
        </div>
      </nav>

      <div className="settings-canvas">
        {/* TAB 1: APPEARANCE & CALENDAR */}
        {tab === 'appearance' && (
          <div className="settings-pane">
            <header className="pane-header">
              <h3>外观与日历</h3>
              <p>所有调整均实时预览并自动保存，与侧边栏滑块双向同步。</p>
            </header>

            <div className="bento-grid-2">
              <div className="setting-card">
                <div className="setting-card-head">
                  <h4>交互与吸附</h4>
                </div>
                <div className="settings-line">
                  <span id="snap-label">时间轴拖拽吸附精度</span>
                  <div className="segmented" role="group" aria-labelledby="snap-label">
                    {[5, 1].map((minutes) => (
                      <Button key={minutes} variant="ghost" size="sm" aria-pressed={appearance.snapMinutes === minutes}
                        onClick={() => updateAppearance({ snapMinutes: minutes }, true)}>{minutes} 分钟</Button>
                    ))}
                  </div>
                </div>
                <div className="style-row-grid">
                  <label className="style-color-tile">
                    <span>主强调色</span>
                    <div className="color-pick-row">
                      <input type="color" aria-label={t('强调色')} value={style.accent}
                        onChange={(event) => updateStyle({ accent: event.target.value })} />
                      <code>{style.accent.toUpperCase()}</code>
                    </div>
                  </label>
                  <label className="range-field compact-range">
                    <span>时间块着色 <output>{style.eventTint}%</output></span>
                    <input aria-label={t('时间块着色')} type="range" min={8} max={60} value={style.eventTint}
                      onChange={(event) => updateStyle({ eventTint: event.currentTarget.valueAsNumber })} />
                  </label>
                  <label className="range-field compact-range">
                    <span>时间块圆角 <output>{style.blockRadius}px</output></span>
                    <input aria-label={t('圆角')} type="range" min={0} max={16} value={style.blockRadius}
                      onChange={(event) => updateStyle({ blockRadius: event.currentTarget.valueAsNumber })} />
                  </label>
                </div>
              </div>

              <div className="setting-card">
                <div className="setting-card-head">
                  <h4>壁纸与毛玻璃</h4>
                </div>
                <div className="wallpaper-setting">
                  <div>
                    <span className="field-label">当前背景</span>
                    <p title={wallpaperName}>{wallpaperName || t('Built-in background')}</p>
                  </div>
                  <div className="inline-actions">
                    <Button variant="outline" size="sm" disabled={working} onClick={() => void run(bridge.chooseWallpaper)}>
                      <ImagePlus /> 选择图片
                    </Button>
                    {wallpaperName && (
                      <Button variant="ghost" size="sm" disabled={working} onClick={() => void run(bridge.clearWallpaper)}>清除</Button>
                    )}
                  </div>
                </div>
                <label className="range-field">
                  <span>壁纸模糊（离线预烘焙，零掉帧）<output>{appearance.blurPixels} px</output></span>
                  <input aria-label={t('Wallpaper blur')} type="range" min={0} max={40} value={appearance.blurPixels}
                    onChange={(event) => updateAppearance({ blurPixels: event.currentTarget.valueAsNumber })} />
                </label>
                <label className="range-field">
                  <span>面板毛玻璃浓度 <output>{appearance.glassOpacity}%</output></span>
                  <input aria-label={t('Glass opacity')} type="range" min={20} max={95} value={appearance.glassOpacity}
                    onChange={(event) => updateAppearance({ glassOpacity: event.currentTarget.valueAsNumber })} />
                </label>
              </div>
            </div>

            <div className="setting-card">
              <div className="setting-card-head">
                <h4><Power aria-hidden="true" /> 启动与托盘运行</h4>
                <span className="meta-pill" data-cloud={snapshot.goghRunning || undefined}>
                  {snapshot.goghRunning ? 'gogh 运行中' : 'gogh 未启动'}
                </span>
              </div>
              <div className="settings-line">
                <div>
                  <span id="autostart-label">开机自动启动 Focus Ledger</span>
                  <p className="project-hint">在当前用户启动目录创建快捷方式（不写系统注册表），开机后静默驻留托盘并后台守护 gogh 同步与督学提醒。</p>
                </div>
                <label className="rules-switch">
                  <input
                    type="checkbox"
                    aria-labelledby="autostart-label"
                    checked={Boolean(snapshot.autostartEnabled)}
                    disabled={autostartBusy || !native}
                    onChange={(event) => void toggleAutostart(event.target.checked)}
                  />
                  <span>{snapshot.autostartEnabled ? '已开启' : '已关闭'}</span>
                </label>
              </div>
            </div>

            {(snapshot.goghPresets?.length ?? 0) > 0 && (
              <div className="setting-card">
                <div className="setting-card-head">
                  <h4>已识别的 gogh 计时器预设</h4>
                  <span className="meta-pill">{snapshot.goghPresets?.length} 项</span>
                </div>
                <div className="tag-cloud">
                  {snapshot.goghPresets?.map((preset) => (
                    <span key={preset} className="tag-chip">{preset}</span>
                  ))}
                </div>
              </div>
            )}
            {error && <p className="field-error" role="alert">{error}</p>}
          </div>
        )}

        {/* TAB 2: PROJECTS & 3-PILLAR HABITICA CONTRACTS */}
        {tab === 'projects' && (
          <div className="settings-pane">
            <header className="pane-header pane-header-row">
              <div>
                <h3>项目与 Habitica 契约映射</h3>
                <p>将专注项目映射为官方「日常 / 习惯 / 待办」三类契约，可直接绑定你已有的 Habitica 任务，绝不重复建项。</p>
              </div>
              <div className="inline-actions">
                {bothEngines && (
                  <div className="segmented">
                    <Button size="sm" variant="ghost" aria-pressed={promptView === 'bge'} onClick={() => setPromptView('bge')}>BGE 锚点</Button>
                    <Button size="sm" variant="ghost" aria-pressed={promptView === 'llm'} onClick={() => setPromptView('llm')}>LLM 规则</Button>
                  </div>
                )}
                <Button
                  size="sm"
                  variant="outline"
                  title="复制提示词模板发给 AI，快速批量生成本项目所需的分类规则"
                  onClick={() => void copyTemplate(activePrompt === 'llm' ? TEMPLATE_LLM : TEMPLATE_BGE, activePrompt === 'llm' ? 'LLM' : 'BGE')}
                >
                  <Copy /> {activePrompt === 'llm' ? '复制 LLM 模板' : '复制 BGE 模板'}
                </Button>
                <Button size="sm" variant="default" onClick={() => void addProject()}>
                  <Plus /> 新增项目
                </Button>
              </div>
            </header>

            {projects.length === 0 && <p className="muted">暂无项目，点击右上角新增项目。</p>}
            <div className="project-card-list">
              {projects.map((project) => (
                <ProjectEditorCard
                  key={project.id}
                  project={project}
                  projects={projects}
                  contract={contractsByProject.get(project.id)}
                  totalMinutes={rpg?.totalMinutes?.[String(project.id)] ?? 0}
                  cloudTasks={isCloud ? (rpg?.cloudTasks ?? []) : []}
                  isCloud={isCloud}
                  fallback={project.id === snapshot.fallbackProjectId}
                  prompt={activePrompt}
                  onRefresh={onRefresh}
                  onNotice={onNotice}
                />
              ))}
            </div>
          </div>
        )}

        {/* TAB 3: HABITICA CHARACTER, AI COPILOT, 4-PILLAR TASK BOARD, PETS & PARTY */}
        {tab === 'habitica' && rpg && (
          <HabiticaPanel
            rpg={rpg}
            projects={projects}
            onRefresh={onRefresh}
            onNotice={onNotice}
          />
        )}

        {/* TAB 4: AI CLASSIFICATION & PERSONA STUDY NUDGE */}
        {tab === 'ai' && (
          <div className="settings-pane">
            <header className="pane-header">
              <h3>AI 自动归类与督学人设</h3>
              <p>既负责把 gogh 时段精准归类、给 Habitica 军师出谋划策，也能按你设定的人设在久未学习或 gogh 未开机时弹窗催你学习。</p>
            </header>

            {/* AI STUDY PERSONA NUDGE CARD */}
            <div className="setting-card nudge-setting-card">
              <div className="settings-line">
                <h4><BellRing aria-hidden="true" /> AI 督学人设弹窗</h4>
                <div className="inline-actions">
                  <Button size="sm" variant="default" disabled={nudgeTesting || !native} onClick={() => void testNudgeNow()}>
                    <Flame /> {nudgeTesting ? '生成中…' : '立即试弹一条提醒'}
                  </Button>
                  <label className="rules-switch">
                    <input
                      type="checkbox"
                      checked={nudgeDraft.enabled}
                      disabled={nudgeBusy}
                      onChange={(e) => void saveNudge({ enabled: e.target.checked })}
                    />
                    <span>{nudgeDraft.enabled ? '已开启' : '已关闭'}</span>
                  </label>
                </div>
              </div>
              <p className="project-hint">
                察觉久未学习、检测到 gogh 长时间未启动、或今日日常/待办目标仍有缺口时，在桌面右下角弹出人设督学卡（开启下方 LLM 时按实时目标缺口生成定制台词，离线自动使用内置人设台词）。
              </p>

              <div className="persona-grid" role="radiogroup" aria-label="督学人设风格">
                {PERSONA_PRESETS.map((p) => (
                  <button
                    key={p.id}
                    type="button"
                    className="persona-chip"
                    data-active={nudgeDraft.persona === p.id || undefined}
                    onClick={() => void saveNudge({ persona: p.id })}
                  >
                    <strong>{p.label}</strong>
                    <small>{p.hint}</small>
                  </button>
                ))}
              </div>

              {nudgeDraft.persona === 'custom' && (
                <label className="field">
                  <span>自定义人设 Prompt（决定弹窗的称呼、口吻与吐槽方式）</span>
                  <textarea
                    rows={2}
                    value={nudgeDraft.customPrompt}
                    placeholder="例如：你是毒舌傲娇的暗黑系督学猫娘，喊我笨蛋杂鱼，专门吐槽我数学还没做完和 gogh 不开机…"
                    onChange={(e) => setNudgeDraft({ ...nudgeDraft, customPrompt: e.target.value })}
                    onBlur={() => void saveNudge({})}
                  />
                </label>
              )}

              <div className="nudge-params-grid">
                <label className="field">
                  <span>久未专注触发（分钟）</span>
                  <input
                    type="number"
                    min={10}
                    max={360}
                    step={5}
                    value={nudgeDraft.idleMinutes}
                    onChange={(e) => setNudgeDraft({ ...nudgeDraft, idleMinutes: Number(e.target.value) || 45 })}
                    onBlur={() => void saveNudge({})}
                  />
                </label>
                <label className="field">
                  <span>gogh 未开机触发（分钟）</span>
                  <input
                    type="number"
                    min={10}
                    max={480}
                    step={5}
                    value={nudgeDraft.goghOfflineMinutes}
                    onChange={(e) => setNudgeDraft({ ...nudgeDraft, goghOfflineMinutes: Number(e.target.value) || 60 })}
                    onBlur={() => void saveNudge({})}
                  />
                </label>
                <label className="field">
                  <span>免打扰开始（时）</span>
                  <select
                    value={nudgeDraft.quietStart}
                    onChange={(e) => void saveNudge({ quietStart: Number(e.target.value) })}
                  >
                    {Array.from({ length: 24 }, (_, h) => (
                      <option key={h} value={h}>{String(h).padStart(2, '0')}:00</option>
                    ))}
                  </select>
                </label>
                <label className="field">
                  <span>免打扰结束（时）</span>
                  <select
                    value={nudgeDraft.quietEnd}
                    onChange={(e) => void saveNudge({ quietEnd: Number(e.target.value) })}
                  >
                    {Array.from({ length: 24 }, (_, h) => (
                      <option key={h} value={h}>{String(h).padStart(2, '0')}:00</option>
                    ))}
                  </select>
                </label>
              </div>
            </div>

            <div className="bento-grid-2">
              <div className="setting-card" data-state={model.state}>
                <div className="settings-line">
                  <h4 id="model-label">本地 BGE 语义模型</h4>
                  <label className="rules-switch">
                    <input type="checkbox" checked={modelEnabled} disabled={modelBusy}
                      aria-labelledby="model-label" onChange={() => void toggleModel()} />
                    <span>{modelLabel[model.state]}</span>
                  </label>
                </div>
                <p className="project-hint">95 MB 纯离线，毫秒级。用项目名与「BGE 锚点词」做向量匹配；匹配不到或未命名时归入「其他」。</p>
                <div className="inline-actions">
                  <Button size="sm" variant="outline" onClick={() => void copyTemplate(TEMPLATE_BGE, 'BGE')}>
                    复制 BGE 提示词模板
                  </Button>
                  {model.state === 'failed' && modelEnabled && (
                    <Button size="sm" variant="outline" disabled={modelBusy} onClick={() => void toggleModel()}>重试加载</Button>
                  )}
                </div>
              </div>

              <div className="setting-card" data-state={llmEnabled ? 'ready' : 'off'}>
                <div className="settings-line">
                  <h4 id="llm-label">LLM 大模型接口</h4>
                  <label className="rules-switch">
                    <input type="checkbox" checked={llmEnabled} disabled={llmBusy}
                      aria-labelledby="llm-label" onChange={(event) => void saveLlm({ enabled: event.target.checked })} />
                    <span>{llmEnabled ? '已开启' : '已关闭'}</span>
                  </label>
                </div>
                <p className="project-hint">支持 DeepSeek / OpenAI / 本地 Ollama。同时用于时段归类与 Habitica AI 军师（加点分析与每日任务核对）。</p>
                <div className="inline-actions">
                  <Button size="sm" variant="outline" onClick={() => void copyTemplate(TEMPLATE_LLM, 'LLM')}>
                    复制 LLM 提示词模板
                  </Button>
                </div>
              </div>
            </div>

            {llmEnabled && (
              <div className="setting-card">
                <div className="setting-card-head">
                  <h4>LLM 接口连接配置</h4>
                  {llmProbe?.balance && <span className="llm-balance">{llmProbe.balance}</span>}
                </div>
                <div className="llm-form-grid">
                  <label className="field">接口地址
                    <input value={llm.baseUrl} placeholder="https://api.deepseek.com/v1"
                      onChange={(event) => setLlm({ ...llm, baseUrl: event.target.value })}
                      onBlur={() => void saveLlm({})} />
                  </label>
                  <label className="field">模型
                    <input value={llm.model} placeholder="deepseek-chat"
                      onChange={(event) => setLlm({ ...llm, model: event.target.value })}
                      onBlur={() => void saveLlm({})} />
                  </label>
                  <label className="field">API Key
                    <input type="password" value={llm.apiKey} placeholder="本地 Ollama 可留空"
                      onChange={(event) => setLlm({ ...llm, apiKey: event.target.value })}
                      onBlur={() => void saveLlm({})} />
                  </label>
                </div>
                <div className="llm-probe">
                  <Button size="sm" variant="outline" disabled={probing} onClick={() => void probeLlm()}>
                    {probing ? t('正在获取…') : t('获取模型与额度')}
                  </Button>
                  {probeNote && <span className="project-hint">{probeNote}</span>}
                </div>
                {llmProbe && llmProbe.models.length > 0 && (
                  <div className="llm-models" role="listbox" aria-label={t('可用模型')}>
                    {llmProbe.models.map((id) => (
                      <button key={id} type="button" className="llm-model-chip"
                        data-active={llm.model === id || undefined}
                        title={t('点击使用此模型')}
                        onClick={() => void saveLlm({ model: id })}>
                        {id}
                        {isThinkingModel(id) && <em>思考</em>}
                      </button>
                    ))}
                  </div>
                )}
              </div>
            )}

            <div className="setting-card time-rules" data-enabled={rules.enabled}>
              <div className="settings-line">
                <h4 id="rules-label">时段兜底规则（仅未命名时段）</h4>
                <label className="rules-switch">
                  <input type="checkbox" checked={rules.enabled} disabled={rulesBusy}
                    aria-labelledby="rules-label" onChange={(event) => void updateRules({ enabled: event.target.checked })} />
                  <span>{rules.enabled ? '已开启' : '已关闭'}</span>
                </label>
              </div>
              <p className="project-hint">仅对 gogh 没有记录名称的时段生效，按开始时间归入指定项目；关闭时一律归入「其他」。</p>
              <div className="rules-grid-4">
                {RULE_SLOTS.map(([key, label]) => (
                  <label key={key} className="rule-slot">
                    <span>{label}</span>
                    <select value={rules[key] ?? ''} disabled={rulesBusy || !rules.enabled}
                      onChange={(event) => void updateRules({ [key]: event.target.value ? Number(event.target.value) : null })}>
                      <option value="">归入“其他”</option>
                      {projects.map((project) => (
                        <option key={project.id} value={project.id}>{project.name}</option>
                      ))}
                    </select>
                  </label>
                ))}
              </div>
            </div>
          </div>
        )}

        {/* TAB 5: BACKUP & UPDATES */}
        {tab === 'backup' && (
          <div className="settings-pane">
            <header className="pane-header">
              <h3>数据备份与应用更新</h3>
              <p>所有专注记录保存在本机 SQLite 数据库中，随时可导出备份或一键检查 GitHub Releases 更新。</p>
            </header>

            <div className="bento-grid-2">
              <div className="setting-card">
                <div className="setting-card-head">
                  <h4>数据备份与导出</h4>
                  <span className="meta-pill">SQLite 本地账本</span>
                </div>
                <p className="project-hint">JSON 备份包含全部项目、专注时段与契约配置；导入时按起止时间自动去重合并，不会覆盖现有记录。</p>
                <div className="backup-grid">
                  <Button size="sm" variant="outline" disabled={backupBusy} onClick={() => void handleExportJson()}>
                    <Download /> 导出 JSON 备份
                  </Button>
                  <Button size="sm" variant="outline" disabled={backupBusy || !native} onClick={() => void handleExportCsv()}>
                    <Download /> 导出 CSV 表格
                  </Button>
                  <Button size="sm" variant="outline" disabled={backupBusy || !native} onClick={() => void handleImportJson()}>
                    <Upload /> 导入 JSON 备份
                  </Button>
                  <Button size="sm" variant="ghost" disabled={!native} onClick={() => void bridge.openDataDir().catch((reason) => onNotice({ text: errorMessage(reason), isError: true }))}>
                    <FolderOpen /> 打开数据目录
                  </Button>
                </div>
              </div>

              <div className="setting-card">
                <div className="setting-card-head">
                  <h4>应用更新</h4>
                  <span className="about-version">v{updater.appVersion}</span>
                </div>
                <p className="project-hint">应用启动后自动静默检测 GitHub Releases 新版本，也可随时手动检查并自动下载签名安装包后重启。</p>
                <div className="about-actions">
                  <Button size="sm" variant="outline" disabled={isUpdateBusy || !native}
                    onClick={() => void updater.checkNow(false)}>
                    <RefreshCw className={updater.status === 'checking' ? 'spin' : undefined} />
                    {updater.status === 'checking' ? '正在检查更新…' : '检查更新'}
                  </Button>
                  {updater.status === 'available' && (
                    <Button size="sm" variant="default" onClick={() => void updater.installNow()}>
                      <ArrowDownToLine /> 立即更新 v{updater.availableVersion}
                    </Button>
                  )}
                </div>
                {updater.status === 'downloading' && (
                  <div className="update-progress-track" role="progressbar" aria-valuenow={updater.progress ?? 0} aria-valuemin={0} aria-valuemax={100}>
                    <div className="update-progress-fill" style={{ width: `${updater.progress ?? 15}%` }} />
                  </div>
                )}
                {updater.message && <p className="about-status" role="status">{updater.message}</p>}
              </div>
            </div>
          </div>
        )}
      </div>
    </div>
  )
}

function ProjectEditorCard({
  project,
  projects,
  contract,
  totalMinutes,
  cloudTasks,
  isCloud,
  fallback,
  prompt,
  onRefresh,
  onNotice,
}: Pick<SettingsProps, 'onRefresh' | 'onNotice'> & {
  project: Project
  projects: Project[]
  contract?: ProjectContract
  totalMinutes: number
  cloudTasks: CloudTask[]
  isCloud: boolean
  fallback: boolean
  prompt: 'bge' | 'llm'
}) {
  const [draft, setDraft] = useState(project)
  const [contractDraft, setContractDraft] = useState<ProjectContract>(() => contract ?? {
    projectId: project.id,
    contractType: fallback ? 'none' : 'habit',
    targetMinutes: 60,
    difficulty: 1.5,
    weekdaysMask: 127,
    attribute: 'int',
    boundTaskId: null,
    boundTaskText: null,
    chunkMinutes: 25,
  })
  const [error, setError] = useState('')
  const [saving, setSaving] = useState(false)
  const [confirmingDelete, setConfirmingDelete] = useState(false)

  useEffect(() => {
    if (contract) setContractDraft(contract)
  }, [contract])

  const normalizedType = contractDraft.contractType === 'elective' ? 'habit' : contractDraft.contractType
  const matchingCloudTasks = useMemo(
    () => cloudTasks.filter((t) => t.taskType === normalizedType && !(normalizedType === 'todo' && t.completed)),
    [cloudTasks, normalizedType],
  )

  async function commit(patch: Partial<Project> = {}) {
    const next = { ...draft, ...patch }
    const name = next.name.trim()
    const shortcut = next.shortcut.trim()
    const color = normalizeHex(next.color)
    if (!name || Array.from(name).length > 60 || !color) {
      setError(t('Enter a name of 1 to 60 characters and a valid HEX color.'))
      return
    }
    if (!fallback && !/^[a-z0-9]$/i.test(shortcut)) {
      setError(t('Use a single letter or digit as the shortcut.'))
      return
    }
    if (projects.some((item) => item.id !== project.id && item.shortcut.toLowerCase() === shortcut.toLowerCase())) {
      setError(t('Another project already uses this shortcut.'))
      return
    }
    if (['name', 'emoji', 'shortcut', 'color', 'bgeKeywords', 'llmPrompt'].every((key) => next[key as keyof Project] === project[key as keyof Project])) {
      return
    }
    setSaving(true)
    setError('')
    try {
      await bridge.saveProject({ ...next, name, shortcut, color })
      setDraft({ ...next, name, shortcut, color })
      await onRefresh()
    } catch (reason) {
      setError(errorMessage(reason))
    } finally {
      setSaving(false)
    }
  }

  async function saveContract(patch: Partial<ProjectContract>) {
    const nextType = patch.contractType ?? normalizedType
    const typeChanged = patch.contractType !== undefined && patch.contractType !== normalizedType
    const next: ProjectContract = {
      ...contractDraft,
      ...patch,
      projectId: project.id,
      contractType: nextType,
      targetMinutes: Math.max(5, Math.min(60_000, Math.round(patch.targetMinutes ?? contractDraft.targetMinutes))),
      chunkMinutes: Math.max(5, Math.min(240, Math.round(patch.chunkMinutes ?? contractDraft.chunkMinutes ?? 25))),
      boundTaskId: typeChanged ? null : (patch.boundTaskId !== undefined ? patch.boundTaskId : contractDraft.boundTaskId),
      boundTaskText: typeChanged ? null : (patch.boundTaskText !== undefined ? patch.boundTaskText : contractDraft.boundTaskText),
    }
    setContractDraft(next)
    setSaving(true)
    try {
      await bridge.saveProjectContract(next)
      await onRefresh()
    } catch (reason) {
      onNotice({ text: errorMessage(reason), isError: true })
    } finally {
      setSaving(false)
    }
  }

  return (
    <div className="project-card" aria-label={`项目 ${project.name}`}>
      <div className="project-card-top">
        <input type="color" className="project-swatch" aria-label="选择项目颜色"
          value={normalizeHex(draft.color) ?? projectColor(project)}
          onChange={(event) => { setDraft({ ...draft, color: event.target.value }); void commit({ color: event.target.value }) }} />
        <input className="project-emoji" aria-label="图标" value={draft.emoji} maxLength={4}
          onChange={(event) => setDraft({ ...draft, emoji: event.target.value })}
          onBlur={() => void commit()} />
        <input className="project-name-wide" aria-label="项目名称" value={draft.name}
          onChange={(event) => setDraft({ ...draft, name: event.target.value })}
          onBlur={() => void commit()}
          onKeyDown={(event) => { if (event.key === 'Enter') event.currentTarget.blur() }} />

        <div className="project-contract-bar">
          <select
            aria-label="Habitica 契约类型"
            value={normalizedType}
            onChange={(event) => void saveContract({ contractType: event.target.value as ProjectContract['contractType'] })}
          >
            <option value="none">不计契约</option>
            <option value="daily">日常项目 (Daily)</option>
            <option value="habit">习惯项目 (Habit)</option>
            <option value="todo">待办项目 (To-Do)</option>
          </select>

          {normalizedType === 'daily' && (
            <>
              <label className="contract-num-wrap" title="每日达标分钟数">
                <input
                  type="number"
                  min={5}
                  max={720}
                  step={5}
                  aria-label="每日目标分钟"
                  value={contractDraft.targetMinutes}
                  onChange={(event) => setContractDraft({ ...contractDraft, targetMinutes: Number(event.target.value) || 60 })}
                  onBlur={() => void saveContract({})}
                  onKeyDown={(event) => { if (event.key === 'Enter') event.currentTarget.blur() }}
                />
                <span>分/日</span>
              </label>
              <select
                aria-label="契约难度"
                value={String(contractDraft.difficulty)}
                onChange={(event) => void saveContract({ difficulty: Number(event.target.value) })}
              >
                <option value="0.1">琐碎</option>
                <option value="1">简单</option>
                <option value="1.5">普通</option>
                <option value="2">困难</option>
              </select>
              <select
                aria-label="生效周期"
                value={String(contractDraft.weekdaysMask)}
                onChange={(event) => void saveContract({ weekdaysMask: Number(event.target.value) })}
              >
                <option value="127">每天</option>
                <option value="31">工作日</option>
                <option value="63">周一至六</option>
                <option value="96">仅周末</option>
              </select>
            </>
          )}

          {normalizedType === 'habit' && (
            <label className="contract-num-wrap" title="每累计满多少分钟触发一次习惯 +1">
              <span>每</span>
              <input
                type="number"
                min={5}
                max={240}
                step={5}
                aria-label="习惯连击分钟步长"
                value={contractDraft.chunkMinutes ?? 25}
                onChange={(event) => setContractDraft({ ...contractDraft, chunkMinutes: Number(event.target.value) || 25 })}
                onBlur={() => void saveContract({})}
                onKeyDown={(event) => { if (event.key === 'Enter') event.currentTarget.blur() }}
              />
              <span>分 +1</span>
            </label>
          )}

          {normalizedType === 'todo' && (
            <>
              <label className="contract-num-wrap" title="累计专注达标后自动完成该待办">
                <span>目标</span>
                <input
                  type="number"
                  min={15}
                  max={60000}
                  step={30}
                  aria-label="待办累计目标分钟"
                  value={contractDraft.targetMinutes}
                  onChange={(event) => setContractDraft({ ...contractDraft, targetMinutes: Number(event.target.value) || 120 })}
                  onBlur={() => void saveContract({})}
                  onKeyDown={(event) => { if (event.key === 'Enter') event.currentTarget.blur() }}
                />
                <span>分</span>
              </label>
              <span className="meta-pill" title={`累计已专注 ${totalMinutes} 分钟`}>
                进度 {durationLabel(totalMinutes)}
              </span>
            </>
          )}
        </div>

        <label className="shortcut-pill" title="快速归类快捷键">
          <span>键</span>
          <input className="project-shortcut" aria-label="快捷键" value={draft.shortcut} maxLength={1}
            placeholder={fallback ? '—' : ''}
            onChange={(event) => setDraft({ ...draft, shortcut: event.target.value })}
            onBlur={() => void commit()}
            onKeyDown={(event) => { if (event.key === 'Enter') event.currentTarget.blur() }} />
        </label>

        <div className="project-row-actions">
          {saving && <span className="project-saving" aria-hidden="true" />}
          {!fallback && (confirmingDelete ? (
            <span className="project-delete-confirm">
              <Button size="sm" variant="danger" disabled={saving}
                onClick={() => {
                  setSaving(true)
                  bridge.deleteProject(project.id)
                    .then(async () => {
                      await onRefresh()
                      onNotice({ text: t('已删除项目，记录保留') })
                    })
                    .catch((reason) => onNotice({ text: errorMessage(reason), isError: true }))
                    .finally(() => setSaving(false))
                }}>确认删</Button>
              <Button size="sm" variant="ghost" onClick={() => setConfirmingDelete(false)}>取消</Button>
            </span>
          ) : (
            <Button size="icon" variant="ghost" className="project-delete" aria-label={`删除项目 ${project.name}`}
              title="删除项目（保留已有记录）" onClick={() => setConfirmingDelete(true)}>
              <Trash2 />
            </Button>
          ))}
        </div>
      </div>

      {/* Bind directly to an existing Habitica cloud task (zero duplicate `[FL]` tasks!) */}
      {isCloud && normalizedType !== 'none' && (
        <div className="project-bind-row">
          <span className="bind-tag"><Link2 aria-hidden="true" /> 关联官网任务</span>
          <select
            className="project-bind-select"
            aria-label="绑定已有 Habitica 云端任务"
            value={contractDraft.boundTaskId ?? ''}
            onChange={(event) => {
              const id = event.target.value || null
              const chosen = matchingCloudTasks.find((t) => t.id === id)
              void saveContract({ boundTaskId: id, boundTaskText: chosen?.text ?? null })
            }}
          >
            <option value="">自动托管新建 [FL] 任务（不绑定已有项）</option>
            {matchingCloudTasks.map((task) => (
              <option key={task.id} value={task.id}>
                {task.text}
              </option>
            ))}
            {contractDraft.boundTaskId && !matchingCloudTasks.some((t) => t.id === contractDraft.boundTaskId) && (
              <option value={contractDraft.boundTaskId}>
                {contractDraft.boundTaskText || contractDraft.boundTaskId}（已绑定）
              </option>
            )}
          </select>
        </div>
      )}

      <div className="project-card-prompt">
        <span className="prompt-tag">{prompt === 'llm' ? 'LLM 规则' : 'BGE 锚点'}</span>
        {prompt === 'llm' ? (
          <input className="project-prompt-input" aria-label="LLM 分类规则" value={draft.llmPrompt ?? ''}
            placeholder="用自然语言描述该项目，例如「上午的数学复习与真题推导」"
            onChange={(event) => setDraft({ ...draft, llmPrompt: event.target.value })}
            onBlur={() => void commit()}
            onKeyDown={(event) => { if (event.key === 'Enter') event.currentTarget.blur() }} />
        ) : (
          <input className="project-prompt-input" aria-label="BGE 语义锚点词" value={draft.bgeKeywords ?? ''}
            placeholder="逗号分隔短语，如 线性代数, 矩阵特征值, 习题复盘"
            onChange={(event) => setDraft({ ...draft, bgeKeywords: event.target.value })}
            onBlur={() => void commit()}
            onKeyDown={(event) => { if (event.key === 'Enter') event.currentTarget.blur() }} />
        )}
      </div>

      {error && <p className="field-error" role="alert">{error}</p>}
    </div>
  )
}
