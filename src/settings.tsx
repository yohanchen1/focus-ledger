import { ImagePlus, Plus, Settings2, Trash2 } from 'lucide-react'
import { useEffect, useRef, useState, type FormEvent } from 'react'
import { getVersion } from '@tauri-apps/api/app'
import { check } from '@tauri-apps/plugin-updater'
import { relaunch } from '@tauri-apps/plugin-process'
import { bridge, native } from './bridge'
import { errorMessage, normalizeHex, projectColor, type Appearance, type LlmEndpointInfo, type Project, type Snapshot, type TimeRules } from './ledger'
import { Button, Dialog, DialogContent, DialogTrigger, type NoticeData } from './ui'
import { t } from './i18n'

/** Ids that contain these fragments are reasoning ("thinking") models; annotation only. */
const THINKING_FRAGMENTS = ['reasoner', 'thinking', 'think', '-r1', 'qwq', 'o1', 'o3', 'o4']

function isThinkingModel(id: string) {
  const lowered = id.toLowerCase()
  return THINKING_FRAGMENTS.some((fragment) => lowered.includes(fragment))
}

/** The four time-of-day buckets, in the order the day runs. */
/** Generic templates the user can paste into any AI to draft their own rules. */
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

interface SettingsProps {
  snapshot: Snapshot
  onPreview: (appearance: Appearance | null) => void
  onRefresh: () => Promise<void>
  onNotice: (notice: NoticeData) => void
}

export function Settings(props: SettingsProps) {
  const [open, setOpen] = useState(false)

  return (
    <Dialog open={open} onOpenChange={(next) => {
      setOpen(next)
      if (!next) props.onPreview(null)
    }}>
      <DialogTrigger asChild>
        <Button variant="outline" className="settings-trigger" aria-label={t('Settings')}><Settings2 /> <span>{t('Settings')}</span></Button>
      </DialogTrigger>
      <DialogContent title={t('Settings')} description="Customize your calendar and project shortcuts." className="settings-panel">
        {open && <SettingsForm {...props} />}
      </DialogContent>
    </Dialog>
  )
}

function SettingsForm({ snapshot, onPreview, onRefresh, onNotice }: SettingsProps) {
  const { preferences, projects } = snapshot
  const [appearance, setAppearance] = useState<Appearance>(() => ({
    snapMinutes: preferences.snapMinutes,
    blurPixels: preferences.blurPixels,
    glassOpacity: preferences.glassOpacity,
  }))
  const [working, setWorking] = useState(false)
  const [error, setError] = useState('')
  const [modelBusy, setModelBusy] = useState(false)
  const [rulesBusy, setRulesBusy] = useState(false)
  const [llmBusy, setLlmBusy] = useState(false)
  // Hybrid mode shows one prompt kind at a time; the capsule switches the table.
  const [promptView, setPromptView] = useState<'bge' | 'llm'>('bge')
  const [llm, setLlm] = useState(() => ({
    baseUrl: preferences.llmBaseUrl,
    apiKey: preferences.llmApiKey,
    model: preferences.llmModel,
  }))
  // What the endpoint reported the last time the user asked: model chips + balance.
  const [llmProbe, setLlmProbe] = useState<LlmEndpointInfo | null>(null)
  const [probing, setProbing] = useState(false)
  const [probeNote, setProbeNote] = useState('')
  // Self-update: the version is read from the running bundle; the updater compares it
  // against the GitHub release manifest.
  const [appVersion, setAppVersion] = useState(native ? '…' : '0.1.0（预览）')
  const [updateBusy, setUpdateBusy] = useState(false)
  const [updateStatus, setUpdateStatus] = useState('')
  useEffect(() => {
    if (!native) return
    getVersion().then(setAppVersion).catch(() => setAppVersion('—'))
  }, [])
  const model = snapshot.model ?? { state: 'off' as const }
  const modelEnabled = preferences.semanticModelEnabled
  const llmEnabled = preferences.llmEnabled
  const bothEngines = modelEnabled && llmEnabled
  // Which prompt column the project rows edit.
  const activePrompt: 'bge' | 'llm' = bothEngines ? promptView : llmEnabled ? 'llm' : 'bge'
  const [rules, setRules] = useState<TimeRules>(() => snapshot.timeRules ?? {
    enabled: false, night: null, morning: null, afternoon: null, evening: null,
  })
  const wallpaperName = preferences.wallpaperPath?.startsWith('data:')
    ? 'Local image'
    : preferences.wallpaperPath?.split(/[\\/]/).pop()
  const changed = appearance.snapMinutes !== preferences.snapMinutes
    || appearance.blurPixels !== preferences.blurPixels || appearance.glassOpacity !== preferences.glassOpacity

  function changePreview(next: Appearance) {
    setAppearance(next)
    onPreview(next)
  }

  async function run(action: () => Promise<unknown>, message?: string) {
    setWorking(true)
    setError('')
    try {
      await action()
      await onRefresh()
      if (message) onNotice({ text: message })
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

  /** Copies a generic template. It contains only placeholders, never user data. */
  const [style, setStyle] = useState(() => ({
    accent: preferences.accentColor || '#E8B15C',
    eventTint: preferences.eventTint ?? 22,
    blockRadius: preferences.blockRadius ?? 6,
  }))
  const styleSave = useRef<number | undefined>(undefined)

  /** Applies instantly via CSS variables, then persists after the drag settles. */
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

  /** Checks GitHub Releases for a newer build and, if found, installs and restarts. */
  async function checkForUpdate() {
    if (updateBusy) return
    setUpdateBusy(true)
    setUpdateStatus(t('正在检查更新…'))
    try {
      const update = await check()
      if (!update) {
        setUpdateStatus(t('已是最新版本。'))
        onNotice({ text: t('已是最新版本。') })
        return
      }
      setUpdateStatus(t('发现新版本 v{version}，正在下载并安装…', { version: update.version }))
      onNotice({ text: t('发现新版本 v{version}，正在下载并安装…', { version: update.version }) })
      await update.downloadAndInstall()
      setUpdateStatus(t('更新完成，正在重启…'))
      onNotice({ text: t('更新完成，正在重启…') })
      await relaunch()
    } catch (reason) {
      const detail = errorMessage(reason)
      setUpdateStatus(t('检查更新失败：{detail}', { detail }))
      onNotice({ text: detail, isError: true })
    } finally {
      setUpdateBusy(false)
    }
  }

  /** Asks the endpoint for its model list and balance, using the form's current values. */
  async function probeLlm() {    if (probing) return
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

  /** Optimistic patch, then persist; a rejection restores the previous rules. */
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

  function saveAppearance(event: FormEvent) {
    event.preventDefault()
    void run(async () => {
      await bridge.savePreferences(appearance)
      onPreview(null)
    }, 'Appearance saved.')
  }

  async function addProject() {
    const used = new Set(projects.map((item) => item.shortcut.toLowerCase()))
    const shortcut = '123456789'.split('').find((key) => !used.has(key)) ?? ''
    try {
      await bridge.saveProject({ id: null, name: t('新项目'), emoji: '📌', shortcut, color: '#7C9CBF', bgeKeywords: '', llmPrompt: '' })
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

  return (
    <div className="settings-body">
      <form className="settings-section appearance-form" onSubmit={saveAppearance}>
        <h3>{t('Calendar & appearance')}</h3>
        <div className="settings-line">
          <span id="snap-label">{t('Calendar snap')}</span>
          <div className="segmented" role="group" aria-labelledby="snap-label">
            {[5, 1].map((minutes) => (
              <Button key={minutes} variant="ghost" size="sm" aria-pressed={appearance.snapMinutes === minutes}
                onClick={() => changePreview({ ...appearance, snapMinutes: minutes })}>{minutes} min</Button>
            ))}
          </div>
        </div>
        <label className="range-field">
          <span>{t('Wallpaper blur')} <output>{appearance.blurPixels} px</output></span>
          <input aria-label={t('Wallpaper blur')} type="range" min={0} max={40} value={appearance.blurPixels}
            onChange={(event) => changePreview({ ...appearance, blurPixels: event.currentTarget.valueAsNumber })} />
        </label>
        <label className="range-field">
          <span>{t('Glass opacity')} <output>{appearance.glassOpacity}%</output></span>
          <input aria-label={t('Glass opacity')} type="range" min={20} max={95} value={appearance.glassOpacity}
            onChange={(event) => changePreview({ ...appearance, glassOpacity: event.currentTarget.valueAsNumber })} />
        </label>
        <div className="style-controls">
          <label className="style-color">
            <span>{t('强调色')}</span>
            <input type="color" aria-label={t('强调色')} value={style.accent}
              onChange={(event) => updateStyle({ accent: event.target.value })} />
          </label>
          <label className="range-field">
            <span>{t('时间块着色')} <output>{style.eventTint}%</output></span>
            <input aria-label={t('时间块着色')} type="range" min={8} max={60} value={style.eventTint}
              onChange={(event) => updateStyle({ eventTint: event.currentTarget.valueAsNumber })} />
          </label>
          <label className="range-field">
            <span>{t('圆角')} <output>{style.blockRadius}px</output></span>
            <input aria-label={t('圆角')} type="range" min={0} max={16} value={style.blockRadius}
              onChange={(event) => updateStyle({ blockRadius: event.currentTarget.valueAsNumber })} />
          </label>
        </div>
        {(snapshot.goghPresets?.length ?? 0) > 0 && (
          <p className="preset-readout">
            {t('gogh 计时器预设')}：{snapshot.goghPresets?.join(' · ')}
          </p>
        )}
        <div className="wallpaper-setting">
          <div>
            <span className="field-label">{t('Wallpaper')}</span>
            <p title={wallpaperName}>{wallpaperName || 'Built-in background'}</p>
          </div>
          <Button variant="outline" size="sm" disabled={working} onClick={() => void run(bridge.chooseWallpaper)}>
            <ImagePlus /> {t('Choose image')}
          </Button>
          {wallpaperName && <Button variant="ghost" size="sm" disabled={working} onClick={() => void run(bridge.clearWallpaper)}>{t('Clear')}</Button>}
        </div>
        {error && <p className="field-error" role="alert">{error}</p>}
        <div className="settings-actions"><Button type="submit" size="sm" disabled={working || !changed}>{t('Save appearance')}</Button></div>
        <div className="engine-block">
          <h3 className="engine-title">{t('AI 自动归类引擎')}</h3>

          <div className="model-setting" data-state={model.state}>
            <div className="settings-line">
              <span id="model-label">{t('启用本地 BGE 语义模型')}</span>
              <label className="rules-switch">
                <input type="checkbox" checked={modelEnabled} disabled={modelBusy}
                  aria-labelledby="model-label" onChange={() => void toggleModel()} />
                <span>{modelLabel[model.state]}</span>
              </label>
            </div>
            <p className="project-hint">{t('95 MB 纯离线，毫秒级。用项目名与「BGE 锚点词」做向量匹配；匹配不到或未命名时归入「其他」。')}</p>
            <button type="button" className="template-copy" onClick={() => void copyTemplate(TEMPLATE_BGE, 'BGE')}>
              {t('复制 BGE 提示词模板给 AI')}
            </button>
            {model.state === 'failed' && modelEnabled && (
              <div className="settings-actions">
                <Button size="sm" variant="outline" disabled={modelBusy} onClick={() => void toggleModel()}>{t('重试加载')}</Button>
              </div>
            )}
          </div>

          <div className="model-setting" data-state={llmEnabled ? 'ready' : 'off'}>
            <div className="settings-line">
              <span id="llm-label">{t('启用 LLM 大模型接口')}</span>
              <label className="rules-switch">
                <input type="checkbox" checked={llmEnabled} disabled={llmBusy}
                  aria-labelledby="llm-label" onChange={(event) => void saveLlm({ enabled: event.target.checked })} />
                <span>{llmEnabled ? t('已开启') : t('已关闭')}</span>
              </label>
            </div>
            <p className="project-hint">{t('支持 DeepSeek / OpenAI / 本地 Ollama（OpenAI 兼容接口）。BGE 拿不准或时段未命名时，用「LLM 分类规则提示词」判断；结果会写入本地记忆。')}</p>
            <button type="button" className="template-copy" onClick={() => void copyTemplate(TEMPLATE_LLM, 'LLM')}>
              {t('复制 LLM 提示词模板给 AI')}
            </button>
            {llmEnabled && (
              <div className="llm-config">
                <label className="field">{t('接口地址')}
                  <input value={llm.baseUrl} placeholder="https://api.deepseek.com/v1"
                    onChange={(event) => setLlm({ ...llm, baseUrl: event.target.value })}
                    onBlur={() => void saveLlm({})} />
                </label>
                <label className="field">{t('模型')}
                  <input value={llm.model} placeholder="deepseek-chat"
                    onChange={(event) => setLlm({ ...llm, model: event.target.value })}
                    onBlur={() => void saveLlm({})} />
                </label>
                <label className="field">{t('API Key')}
                  <input type="password" value={llm.apiKey} placeholder={t('本地 Ollama 可留空')}
                    onChange={(event) => setLlm({ ...llm, apiKey: event.target.value })}
                    onBlur={() => void saveLlm({})} />
                </label>
                <div className="llm-probe">
                  <Button size="sm" variant="outline" disabled={probing} onClick={() => void probeLlm()}>
                    {probing ? t('正在获取…') : t('获取模型与额度')}
                  </Button>
                  {llmProbe?.balance && <span className="llm-balance">{llmProbe.balance}</span>}
                </div>
                {probeNote && <p className="project-hint">{probeNote}</p>}
                {llmProbe && llmProbe.models.length > 0 && (
                  <div className="llm-models" role="listbox" aria-label={t('可用模型')}>
                    {llmProbe.models.map((id) => (
                      <button key={id} type="button" className="llm-model-chip"
                        data-active={llm.model === id || undefined}
                        title={t('点击使用此模型')}
                        onClick={() => void saveLlm({ model: id })}>
                        {id}
                        {isThinkingModel(id) && <em>{t('思考')}</em>}
                      </button>
                    ))}
                  </div>
                )}
              </div>
            )}
          </div>

          {bothEngines && (
            <div className="engine-capsule" role="group" aria-label={t('混合双擎')}>
              <span>{t('混合双擎')}</span>
              <div className="segmented">
                <Button size="sm" variant="ghost" aria-pressed={promptView === 'bge'}
                  onClick={() => setPromptView('bge')}>{t('⚡ BGE 锚点词')}</Button>
                <Button size="sm" variant="ghost" aria-pressed={promptView === 'llm'}
                  onClick={() => setPromptView('llm')}>{t('🧠 LLM 规则')}</Button>
              </div>
            </div>
          )}
        </div>
        <div className="model-setting time-rules" data-enabled={rules.enabled}>
          <div className="settings-line">
            <span id="rules-label">{t('时段兜底规则')}</span>
            <label className="rules-switch">
              <input type="checkbox" checked={rules.enabled} disabled={rulesBusy}
                aria-labelledby="rules-label" onChange={(event) => void updateRules({ enabled: event.target.checked })} />
              <span>{rules.enabled ? t('已开启') : t('已关闭')}</span>
            </label>
          </div>
          <p className="project-hint">{t('仅对 gogh 没有记录名称的时段生效：按开始时间把未命名时段归入指定项目。默认关闭，未命名时段一律进入“其他”。')}</p>
          <div className="rules-grid">
            {RULE_SLOTS.map(([key, label]) => (
              <label key={key} className="rule-slot">
                <span>{label}</span>
                <select value={rules[key] ?? ''} disabled={rulesBusy || !rules.enabled}
                  onChange={(event) => void updateRules({ [key]: event.target.value ? Number(event.target.value) : null })}>
                  <option value="">{t('归入“其他”')}</option>
                  {projects.map((project) => (
                    <option key={project.id} value={project.id}>{project.emoji} {project.name}</option>
                  ))}
                </select>
              </label>
            ))}
          </div>
          <div className="about-section">
            <div className="settings-line">
              <span>{t('应用版本')}</span>
              <span className="about-version">{appVersion}</span>
            </div>
            <Button size="sm" variant="outline" disabled={updateBusy || !native}
              onClick={() => void checkForUpdate()}>{updateBusy ? t('正在检查更新…') : t('检查更新')}</Button>
            {updateStatus && <p className="about-status" role="status">{updateStatus}</p>}
            <p className="project-hint">{t('连接 GitHub Releases 检查新版本；发现新版会自动下载安装并重启。')}</p>
          </div>
        </div>
      </form>
      <section className="settings-section projects-settings">
        <h3>{t('Projects')}</h3>
        {projects.length === 0 && <p className="muted">No projects available.</p>}
        <div className="project-table">
          <div className="project-row project-row-head" aria-hidden="true">
            <span />
            <span>{t('图标')}</span>
            <span>{t('名称')}</span>
            <span>{activePrompt === 'llm' ? t('LLM 分类规则') : t('BGE 语义锚点词')}</span>
            <span>{t('快捷键')}</span>
            <span />
          </div>
          {projects.map((project) => (
            <ProjectEditor key={project.id} project={project} projects={projects}
              fallback={project.id === snapshot.fallbackProjectId} prompt={activePrompt}
              onRefresh={onRefresh} onNotice={onNotice} />
          ))}
        </div>
        <button type="button" className="project-add" onClick={() => void addProject()}>
          <Plus /> {t('新增项目类型')}
        </button>
        <p className="project-hint">{t('两种提示词各自独立存储：BGE 用锚点词做向量匹配，LLM 用自然语言规则推理。未命名的时段只交给 LLM 与你设的时段规则判断。')}</p>
      </section>
    </div>
  )
}

function ProjectEditor({ project, projects, fallback, prompt, onRefresh, onNotice }: Pick<SettingsProps, 'onRefresh' | 'onNotice'> & {
  project: Project
  projects: Project[]
  /** The default 其他 project receives unmatched imports and cannot be deleted. */
  fallback: boolean
  /** Which prompt field the table is editing: BGE anchors or the LLM rule. */
  prompt: 'bge' | 'llm'
}) {
  const [draft, setDraft] = useState(project)
  const [error, setError] = useState('')
  const [saving, setSaving] = useState(false)
  const [confirmingDelete, setConfirmingDelete] = useState(false)

  /** Saves on blur or Enter; the row has no save button. */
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

  return (
    <div className="project-row" aria-label={`${t('Project')} ${project.name}`}>
      <input type="color" className="project-swatch" aria-label={t('Choose project color')}
        value={normalizeHex(draft.color) ?? projectColor(project)}
        onChange={(event) => { setDraft({ ...draft, color: event.target.value }); void commit({ color: event.target.value }) }} />
      <input className="project-emoji" aria-label={t('Emoji')} value={draft.emoji} maxLength={4}
        onChange={(event) => setDraft({ ...draft, emoji: event.target.value })}
        onBlur={() => void commit()} />
      <input className="project-name" aria-label={t('Project name')} value={draft.name}
        onChange={(event) => setDraft({ ...draft, name: event.target.value })}
        onBlur={() => void commit()}
        onKeyDown={(event) => { if (event.key === 'Enter') event.currentTarget.blur() }} />
      {prompt === 'llm' ? (
        <input className="project-keywords" aria-label={t('LLM 分类规则')} value={draft.llmPrompt ?? ''}
          placeholder={t('用自然语言描述该项目，例如「上午的数学复习」')}
          onChange={(event) => setDraft({ ...draft, llmPrompt: event.target.value })}
          onBlur={() => void commit()}
          onKeyDown={(event) => { if (event.key === 'Enter') event.currentTarget.blur() }} />
      ) : (
        <input className="project-keywords" aria-label={t('BGE 语义锚点词')} value={draft.bgeKeywords ?? ''}
          placeholder={t('逗号分隔短语，如 线性代数,矩阵特征值')}
          onChange={(event) => setDraft({ ...draft, bgeKeywords: event.target.value })}
          onBlur={() => void commit()}
          onKeyDown={(event) => { if (event.key === 'Enter') event.currentTarget.blur() }} />
      )}
      <input className="project-shortcut" aria-label={t('Shortcut')} value={draft.shortcut} maxLength={1}
        placeholder={fallback ? '—' : undefined}
        onChange={(event) => setDraft({ ...draft, shortcut: event.target.value })}
        onBlur={() => void commit()}
        onKeyDown={(event) => { if (event.key === 'Enter') event.currentTarget.blur() }} />
      <div className="project-row-actions">
        {saving && <span className="project-saving" aria-hidden="true" />}
        {!fallback && (confirmingDelete ? (
          <span className="project-delete-confirm">
            <span>{t('删除项目？')}</span>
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
              }}>{t('删除')}</Button>
            <Button size="sm" variant="ghost" onClick={() => setConfirmingDelete(false)}>{t('取消')}</Button>
          </span>
        ) : (
          <Button size="icon" variant="ghost" className="project-delete" aria-label={`${t('删除项目')} ${project.name}`}
            title={t('删除项目（保留已有记录）')} onClick={() => setConfirmingDelete(true)}>
            <Trash2 />
          </Button>
        ))}
      </div>
      {error && <p className="field-error project-error" role="alert">{error}</p>}
    </div>
  )
}
