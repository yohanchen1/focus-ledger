import {
  Check, CheckSquare, Coins, Crown, Flame, Gem, Heart, Link2, Minus, Package, PawPrint,
  Plus, RefreshCw, Search, Shield, Sparkles, Swords, Users, Wand2, Zap,
} from 'lucide-react'
import { useMemo, useState, type CSSProperties } from 'react'
import { bridge, native } from './bridge'
import { HABITICA_IMG_BASE, HabiticaAvatar, getClassMeta } from './habitica-avatar'
import {
  errorMessage, type ClassSpellInfo, type CloudTask, type Project, type RpgSnapshot,
  type StatAllocationAdvice, type TaskMatchSuggestion,
} from './ledger'
import { Button, type NoticeData } from './ui'

const PET_SPECIES_ZH: Record<string, string> = {
  Wolf: '灰狼',
  TigerCub: '虎崽',
  PandaCub: '熊猫崽',
  LionCub: '狮崽',
  Fox: '赤狐',
  FlyingPig: '飞天猪',
  Dragon: '幼龙',
  Cactus: '仙人掌',
  BearCub: '熊崽',
  Owl: '猫头鹰',
  Penguin: '企鹅',
  Cat: '小猫',
  Dog: '小狗',
  Bunny: '小兔',
  Deer: '梅花鹿',
  Griffin: '狮鹫',
  Unicorn: '独角兽',
  Hedgehog: '刺猬',
}

const POTION_ZH: Record<string, string> = {
  Base: '原色',
  White: '纯白',
  Desert: '沙漠',
  Red: '绯红',
  Shade: '暗影',
  Skeleton: '骷髅',
  Zombie: '幽灵',
  CottonCandyPink: '粉棉',
  CottonCandyBlue: '蓝棉',
  Golden: '鎏金',
  RoyalPurple: '皇家紫',
  Cupid: '丘比特',
  Spooky: '惊悚',
  Peppermint: '薄荷糖',
  Floral: '繁花',
  Aquatic: '深海',
  Ember: '余烬',
  Thunderstorm: '雷暴',
  Ghost: '幻灵',
  Holly: '冬青',
  Glow: '荧光',
  Frost: '霜冻',
  Silver: '秘银',
  Shadow: '魅影',
  Amber: '琥珀',
  Turquoise: '绿松石',
  Vampire: '血族',
  Rainbow: '虹彩',
  AutumnLeaf: '秋叶',
  SolarSystem: '星系',
  Celestial: '星穹',
  Bronze: '青铜',
  RoseQuartz: '粉晶',
  Fluorite: '萤石',
  Onyx: '黑曜石',
  Ruby: '红宝石',
  Aurora: '极光',
  Fairy: '仙灵',
  Koi: '锦鲤',
  StarryNight: '星夜',
}

const ATTR_META: Record<string, { label: string; short: string; desc: string; tint: string }> = {
  str: { label: '力量 STR', short: 'STR', desc: '暴击率与 Boss 物理伤害', tint: '#df786d' },
  int: { label: '智力 INT', short: 'INT', desc: '经验加成与法力值上限', tint: '#76b4d4' },
  con: { label: '体质 CON', short: 'CON', desc: '降低漏签与 Boss 反击扣血', tint: '#78c298' },
  per: { label: '感知 PER', short: 'PER', desc: '提升宠物蛋掉率与金币收益', tint: '#e4b760' },
}

const STRATEGY_OPTIONS = [
  { id: 'manual', label: '手动确认（AI 推荐）' },
  { id: 'mage_int', label: '自动 · 冲级法师流（主 INT 副 PER）' },
  { id: 'boss_str', label: '自动 · 副本输出流（主 Boss 输出）' },
  { id: 'survivor_con', label: '自动 · 熬夜护肝流（主 CON 防扣血）' },
  { id: 'focus_mirror', label: '自动 · 按本周真实专注比例分配' },
]

const LOCAL_COMPANIONS_META = [
  { key: 'amber-owl', name: '琥珀书枭', title: '夜读守望者', unlockLevel: 1 },
  { key: 'pine-fox', name: '松烟赤狐', title: '林间拾薪者', unlockLevel: 3 },
  { key: 'ink-crane', name: '墨羽松鹤', title: '静水流深客', unlockLevel: 6 },
  { key: 'star-drake', name: '星灯幼龙', title: '破晓巡航者', unlockLevel: 10 },
]

export function formatPetName(key: string): string {
  const [species, potion] = key.split('-')
  const s = PET_SPECIES_ZH[species] ?? species
  if (!potion) return s
  const p = POTION_ZH[potion] ?? potion
  return `${p}${s}`
}

function PixelSprite({ src, alt, className }: { src: string; alt: string; className?: string }) {
  const [failed, setFailed] = useState(false)
  if (failed) return <PawPrint className={className} aria-hidden="true" />
  return (
    <img
      src={src}
      alt={alt}
      className={`pixel-sprite ${className ?? ''}`}
      loading="lazy"
      decoding="async"
      onError={() => setFailed(true)}
    />
  )
}

interface HabiticaPanelProps {
  rpg: RpgSnapshot
  projects: Project[]
  onRefresh: () => Promise<void>
  onNotice: (notice: NoticeData) => void
}

type HabiticaSubTab = 'copilot' | 'tasks' | 'stable'
type TaskColumn = 'daily' | 'habit' | 'todo' | 'reward'

export function HabiticaPanel({ rpg, projects, onRefresh, onNotice }: HabiticaPanelProps) {
  const isCloud = rpg.profile.mode === 'habitica'
  const cloudStats = rpg.cloudStats
  const party = rpg.partyQuest
  const tasks = rpg.cloudTasks ?? []

  const [subTab, setSubTab] = useState<HabiticaSubTab>('copilot')
  const [taskCol, setTaskCol] = useState<TaskColumn>('daily')
  const [onlyDue, setOnlyDue] = useState(true)
  const [taskSearch, setTaskSearch] = useState('')
  const [busy, setBusy] = useState(false)

  // Auth form state (for L1 -> L2 binding)
  const [habUser, setHabUser] = useState('')
  const [habPass, setHabPass] = useState('')
  const [habUid, setHabUid] = useState('')
  const [habToken, setHabToken] = useState('')

  // AI Copilot state
  const [llmAdvice, setLlmAdvice] = useState<StatAllocationAdvice | null>(null)
  const [advising, setAdvising] = useState(false)
  const [spellTargets, setSpellTargets] = useState<Record<string, string>>({})
  const [castingSpellId, setCastingSpellId] = useState<string | null>(null)

  // Task board quick-create & AI daily match state
  const [newTaskText, setNewTaskText] = useState('')
  const [newTaskCost, setNewTaskCost] = useState(10)
  const [matching, setMatching] = useState(false)
  const [matches, setMatches] = useState<TaskMatchSuggestion[] | null>(null)
  const [selectedMatches, setSelectedMatches] = useState<Record<string, boolean>>({})

  const activeAdvice = llmAdvice ?? rpg.statAdvice

  const boundProjectByTaskId = useMemo(() => {
    const map = new Map<string, Project>()
    const projById = new Map(projects.map((p) => [p.id, p]))
    for (const c of rpg.contracts) {
      if (c.boundTaskId) {
        const p = projById.get(c.projectId)
        if (p) map.set(c.boundTaskId, p)
      }
    }
    return map
  }, [projects, rpg.contracts])

  const taskCounts = useMemo(() => {
    let daily = 0
    let dailyDueLeft = 0
    let habit = 0
    let todo = 0
    let reward = 0
    for (const t of tasks) {
      if (t.taskType === 'daily') {
        daily += 1
        if (t.isDue && !t.completed) dailyDueLeft += 1
      } else if (t.taskType === 'habit') habit += 1
      else if (t.taskType === 'todo' && !t.completed) todo += 1
      else if (t.taskType === 'reward') reward += 1
    }
    return { daily, dailyDueLeft, habit, todo, reward }
  }, [tasks])

  const visibleTasks = useMemo(() => {
    const q = taskSearch.trim().toLowerCase()
    return tasks.filter((t) => {
      if (t.taskType !== taskCol) return false
      if (taskCol === 'todo' && t.completed) return false
      if (taskCol === 'daily' && onlyDue && !t.isDue) return false
      if (q && !`${t.text} ${t.notes}`.toLowerCase().includes(q)) return false
      return true
    })
  }, [tasks, taskCol, onlyDue, taskSearch])

  const spellTargetCandidates = useMemo(
    () => [...tasks]
      .filter((t) => t.taskType !== 'reward')
      .sort((a, b) => b.value - a.value)
      .slice(0, 30),
    [tasks],
  )

  async function syncNow() {
    if (busy) return
    setBusy(true)
    try {
      await bridge.rpgSyncNow()
      await onRefresh()
      setLlmAdvice(null)
      onNotice({ text: '已刷新 Habitica 角色、属性、四栏任务与小队状态。' })
    } catch (reason) {
      onNotice({ text: errorMessage(reason), isError: true })
    } finally {
      setBusy(false)
    }
  }

  async function disconnect() {
    if (busy) return
    setBusy(true)
    try {
      await bridge.rpgDisconnect()
      await onRefresh()
      onNotice({ text: '已解绑 Habitica，切回 L1 本地单机模式。' })
    } catch (reason) {
      onNotice({ text: errorMessage(reason), isError: true })
    } finally {
      setBusy(false)
    }
  }

  async function loginPassword() {
    if (busy) return
    setBusy(true)
    try {
      const account = await bridge.rpgLoginPassword(habUser, habPass)
      setHabPass('')
      await onRefresh()
      onNotice({ text: `已绑定 Habitica：${account.username}` })
    } catch (reason) {
      onNotice({ text: errorMessage(reason), isError: true })
    } finally {
      setBusy(false)
    }
  }

  async function bindToken() {
    if (busy) return
    setBusy(true)
    try {
      const account = await bridge.rpgBindToken(habUid, habToken)
      setHabToken('')
      await onRefresh()
      onNotice({ text: `已通过 Token 绑定：${account.username}` })
    } catch (reason) {
      onNotice({ text: errorMessage(reason), isError: true })
    } finally {
      setBusy(false)
    }
  }

  async function changeStrategy(strategy: string) {
    try {
      await bridge.rpgSetAllocStrategy(strategy)
      const advice = await bridge.rpgStatAdvice(strategy, false)
      setLlmAdvice(advice)
      await onRefresh()
    } catch (reason) {
      onNotice({ text: errorMessage(reason), isError: true })
    }
  }

  async function askAiStatAdvice() {
    if (advising) return
    setAdvising(true)
    try {
      const advice = await bridge.rpgStatAdvice(rpg.profile.autoAllocStrategy, true)
      setLlmAdvice(advice)
      onNotice({ text: advice.usedLlm ? 'AI 军师已结合你的专注数据生成加点方案。' : '已使用本地规则引擎生成最优加点方案。' })
    } catch (reason) {
      onNotice({ text: errorMessage(reason), isError: true })
    } finally {
      setAdvising(false)
    }
  }

  async function applyStatAllocation() {
    if (!activeAdvice || activeAdvice.availablePoints <= 0 || busy) return
    setBusy(true)
    try {
      await bridge.rpgAllocateStats(
        activeAdvice.addStr,
        activeAdvice.addInt,
        activeAdvice.addCon,
        activeAdvice.addPer,
      )
      setLlmAdvice(null)
      await onRefresh()
      onNotice({
        text: `已分配 ${activeAdvice.availablePoints} 点属性：STR +${activeAdvice.addStr} · INT +${activeAdvice.addInt} · CON +${activeAdvice.addCon} · PER +${activeAdvice.addPer}`,
      })
    } catch (reason) {
      onNotice({ text: errorMessage(reason), isError: true })
    } finally {
      setBusy(false)
    }
  }

  async function castSpell(spell: ClassSpellInfo) {
    if (castingSpellId || !spell.canCast) return
    setCastingSpellId(spell.id)
    try {
      const targetId = spell.targetType === 'task'
        ? (spellTargets[spell.id] || spell.suggestedTargetId || null)
        : null
      const res = await bridge.rpgCastSpell(spell.id, targetId)
      await onRefresh()
      onNotice({
        text: `已施放「${spell.name}」· 剩余 MP ${Math.round(res.mp)}${res.bossDmg > 0.05 ? ` · 累计 Boss 伤害 ${res.bossDmg.toFixed(1)}` : ''}`,
      })
    } catch (reason) {
      onNotice({ text: errorMessage(reason), isError: true })
    } finally {
      setCastingSpellId(null)
    }
  }

  async function scoreTask(task: CloudTask, direction: 'up' | 'down') {
    if (busy) return
    setBusy(true)
    try {
      const reward = await bridge.rpgScoreCloudTask(task.id, direction)
      await onRefresh()
      const drop = reward.dropDialog ? ` · ${reward.dropDialog}` : ''
      const dmg = reward.questDmg > 0.05 ? ` · Boss 伤害 +${reward.questDmg.toFixed(1)}` : ''
      onNotice({
        text: task.taskType === 'reward'
          ? `已兑换奖励「${task.text}」（剩余 ${reward.gp.toFixed(1)} 金币）`
          : `已同步「${task.text}」${dmg}${drop}`,
      })
    } catch (reason) {
      onNotice({ text: errorMessage(reason), isError: true })
    } finally {
      setBusy(false)
    }
  }

  async function toggleChecklist(taskId: string, itemId: string) {
    if (busy) return
    setBusy(true)
    try {
      await bridge.rpgScoreChecklist(taskId, itemId)
      await onRefresh()
    } catch (reason) {
      onNotice({ text: errorMessage(reason), isError: true })
    } finally {
      setBusy(false)
    }
  }

  async function createTask() {
    const title = newTaskText.trim()
    if (!title || busy) return
    const defaultAttr = cloudStats?.className === 'wizard' || cloudStats?.className === 'mage'
      ? 'int'
      : cloudStats?.className === 'rogue'
        ? 'per'
        : cloudStats?.className === 'healer'
          ? 'con'
          : 'str'
    setBusy(true)
    try {
      await bridge.rpgCreateCloudTask({
        text: title,
        taskType: taskCol,
        notes: '由 Focus Ledger 创建',
        priority: 1.5,
        attribute: defaultAttr,
        weekdaysMask: 127,
        cost: newTaskCost,
      })
      setNewTaskText('')
      await onRefresh()
      onNotice({ text: `已在 Habitica 新建：${title}` })
    } catch (reason) {
      onNotice({ text: errorMessage(reason), isError: true })
    } finally {
      setBusy(false)
    }
  }

  async function runAiMatch() {
    if (matching) return
    setMatching(true)
    try {
      const list = await bridge.rpgAiMatchToday()
      setMatches(list)
      const initSel: Record<string, boolean> = {}
      for (const m of list) {
        initSel[`${m.taskId}:${m.checklistItemId ?? ''}`] = true
      }
      setSelectedMatches(initSel)
      if (list.length === 0) {
        onNotice({ text: '今日专注时段暂未匹配到尚未勾选的云端日常或待办。' })
      }
    } catch (reason) {
      onNotice({ text: errorMessage(reason), isError: true })
    } finally {
      setMatching(false)
    }
  }

  async function applySelectedMatches() {
    if (!matches || busy) return
    const chosen = matches.filter((m) => selectedMatches[`${m.taskId}:${m.checklistItemId ?? ''}`])
    if (chosen.length === 0) return
    setBusy(true)
    let done = 0
    try {
      for (const m of chosen) {
        if (m.checklistItemId) {
          await bridge.rpgScoreChecklist(m.taskId, m.checklistItemId)
        } else {
          await bridge.rpgScoreCloudTask(m.taskId, 'up')
        }
        done += 1
      }
      setMatches(null)
      await onRefresh()
      onNotice({ text: `已一键同步完成 ${done} 项 Habitica 任务！` })
    } catch (reason) {
      onNotice({ text: errorMessage(reason), isError: true })
    } finally {
      setBusy(false)
    }
  }

  const cls = cloudStats ? getClassMeta(cloudStats.className) : null

  return (
    <div className="settings-pane">
      <header className="pane-header pane-header-row">
        <div>
          <h3>Habitica 角色、任务与 AI 军师</h3>
          <p>
            {isCloud
              ? `L2 官方云端模式 · 实时同步 ${cloudStats?.username || rpg.profile.habiticaUsername || 'Habitica'} 的四栏任务、属性技能、宠物与小队`
              : 'L1 本地单机模式 · 无需账号即可升级打 Boss 养伴侣；绑定 Habitica 后解锁完整任务板与 AI 军师'}
          </p>
        </div>
        <div className="inline-actions">
          <select
            className="compact-select"
            aria-label="跨日结算时间"
            title="跨日结算点（熬夜作息对齐）"
            value={rpg.profile.dayStartHour}
            disabled={busy}
            onChange={(event) => {
              const hour = Number(event.target.value)
              void bridge.rpgSetDayStart(hour).then(onRefresh).catch((reason) => onNotice({ text: errorMessage(reason), isError: true }))
            }}
          >
            {[0, 1, 2, 3, 4, 5, 6].map((h) => (
              <option key={h} value={h}>刷新点 {String(h).padStart(2, '0')}:00</option>
            ))}
          </select>
          <Button size="sm" variant="outline" disabled={busy} onClick={() => void syncNow()}>
            <RefreshCw className={busy ? 'spin' : undefined} /> 同步
          </Button>
          {isCloud && (
            <Button size="sm" variant="default" onClick={() => void bridge.openHabiticaWindow(false).catch((reason) => onNotice({ text: errorMessage(reason), isError: true }))}>
              <Swords /> 官网窗
            </Button>
          )}
        </div>
      </header>

      {/* Cloud mode sub-tabs so Copilot, 4-Pillar Task Board, and Pets/Party each breathe */}
      {isCloud && (
        <div className="hab-subtabs" role="tablist" aria-label="Habitica 功能区">
          <button type="button" role="tab" aria-selected={subTab === 'copilot'} onClick={() => setSubTab('copilot')}>
            <Wand2 aria-hidden="true" />
            <span>角色与 AI 军师</span>
            {(cloudStats?.points ?? 0) > 0 && <em className="subtab-alert">+{cloudStats?.points}点</em>}
          </button>
          <button type="button" role="tab" aria-selected={subTab === 'tasks'} onClick={() => setSubTab('tasks')}>
            <CheckSquare aria-hidden="true" />
            <span>四栏任务板</span>
            {taskCounts.dailyDueLeft > 0 && <em className="subtab-count">{taskCounts.dailyDueLeft}</em>}
          </button>
          <button type="button" role="tab" aria-selected={subTab === 'stable'} onClick={() => setSubTab('stable')}>
            <PawPrint aria-hidden="true" />
            <span>宠物与小队</span>
            {party && <em className="subtab-count">{party.memberCount}人</em>}
          </button>
        </div>
      )}

      {/* SUBTAB 1: CHARACTER HERO + AI STAT COPILOT + CLASS SPELLS (also default view in L1) */}
      {(!isCloud || subTab === 'copilot') && (
        <>
          <div className="rpg-hero-card">
            <div className="rpg-hero-identity">
              {cloudStats?.avatar ? (
                <HabiticaAvatar
                  look={cloudStats.avatar}
                  scale={0.78}
                  className="hero-avatar-frame"
                  title={cloudStats.avatar.useCostume ? '当前展示 Habitica 官方装扮穿搭' : '当前展示 Habitica 官方战斗装备'}
                />
              ) : (
                <div className="rpg-avatar-badge">
                  <Crown aria-hidden="true" />
                  <span>Lv.{rpg.profile.lvl}</span>
                </div>
              )}
              <div className="rpg-hero-meta">
                <div className="rpg-hero-name-row">
                  <strong>{isCloud ? (cloudStats?.username || rpg.profile.habiticaUsername || 'Habitica 冒险者') : '专注旅人（本地存档）'}</strong>
                  <span className="rpg-level">Lv.{rpg.profile.lvl}</span>
                  {isCloud && cloudStats && cls ? (
                    <>
                      <span className="rpg-class-pill" style={{ '--cls-tint': cls.tint } as CSSProperties}>{cls.label}</span>
                      <span className="meta-pill">{cloudStats.avatar.useCostume ? '官方装扮' : '战斗装备'}</span>
                    </>
                  ) : (
                    <span className="meta-pill">单机模式</span>
                  )}
                  <span className="meta-pill">逻辑日 {rpg.logicalDate}</span>
                </div>
                <div className="rpg-currency-row">
                  <span><Coins aria-hidden="true" /> {rpg.profile.gp.toFixed(1)} 金币</span>
                  {cloudStats && <span><Gem aria-hidden="true" /> {cloudStats.gems} 宝石</span>}
                  {cloudStats && cloudStats.points > 0 && (
                    <span className="pending-sync-pill">可分配属性点：{cloudStats.points}</span>
                  )}
                  {rpg.pendingCloudSync > 0 && <span className="pending-sync-pill">待补推 {rpg.pendingCloudSync} 条</span>}
                </div>
              </div>
              {isCloud && (
                <Button size="sm" variant="ghost" disabled={busy} onClick={() => void disconnect()}>
                  解绑账号
                </Button>
              )}
            </div>

            <div className="rpg-meters-grid">
              <div className="rpg-meter">
                <div className="rpg-meter-label">
                  <span><Heart aria-hidden="true" /> 生命值 HP</span>
                  <strong>{Math.round(rpg.profile.hp)} / {Math.round(rpg.profile.maxHp)}</strong>
                </div>
                <div className="rpg-track-lg"><div className="rpg-fill rpg-hp" style={{ width: `${Math.min(100, (rpg.profile.hp / Math.max(1, rpg.profile.maxHp)) * 100)}%` }} /></div>
              </div>
              <div className="rpg-meter">
                <div className="rpg-meter-label">
                  <span><Sparkles aria-hidden="true" /> 经验值 XP</span>
                  <strong>{Math.round(rpg.profile.exp)} / {Math.round(rpg.profile.toNextLevel)}</strong>
                </div>
                <div className="rpg-track-lg"><div className="rpg-fill rpg-xp" style={{ width: `${Math.min(100, (rpg.profile.exp / Math.max(1, rpg.profile.toNextLevel)) * 100)}%` }} /></div>
              </div>
              <div className="rpg-meter">
                <div className="rpg-meter-label">
                  <span><Zap aria-hidden="true" /> {cloudStats ? '法力值 MP' : '专注蓄力'}</span>
                  <strong>
                    {cloudStats
                      ? `${Math.round(cloudStats.mp)} / ${Math.round(cloudStats.maxMp)}`
                      : `${rpg.companion.growthPercent}%`}
                  </strong>
                </div>
                <div className="rpg-track-lg">
                  <div
                    className="rpg-fill rpg-mp"
                    style={{
                      width: cloudStats
                        ? `${Math.min(100, (cloudStats.mp / Math.max(1, cloudStats.maxMp)) * 100)}%`
                        : `${rpg.companion.growthPercent}%`,
                    }}
                  />
                </div>
              </div>
            </div>
          </div>

          {isCloud && cloudStats ? (
            <div className="bento-grid-2">
              {/* LEFT: 4-ATTRIBUTES & AI STAT ALLOCATION COPILOT */}
              <div className="setting-card">
                <div className="setting-card-head">
                  <h4><Sparkles aria-hidden="true" /> 四维属性与 AI 加点军师</h4>
                  <span className="meta-pill" data-cloud={cloudStats.points > 0 || undefined}>
                    待分配 {cloudStats.points} 点
                  </span>
                </div>

                <div className="stat-quad-grid">
                  {([
                    ['str', cloudStats.statStr, cloudStats.buffStr, activeAdvice?.addStr ?? 0],
                    ['int', cloudStats.statInt, cloudStats.buffInt, activeAdvice?.addInt ?? 0],
                    ['con', cloudStats.statCon, cloudStats.buffCon, activeAdvice?.addCon ?? 0],
                    ['per', cloudStats.statPer, cloudStats.buffPer, activeAdvice?.addPer ?? 0],
                  ] as const).map(([key, base, buff, add]) => {
                    const meta = ATTR_META[key]
                    const mins = activeAdvice?.focusAttrMinutes?.[key] ?? 0
                    return (
                      <div key={key} className="stat-quad-tile" title={meta.desc} style={{ '--stat-tint': meta.tint } as CSSProperties}>
                        <div className="stat-quad-top">
                          <span>{meta.short}</span>
                          {add > 0 && <em className="stat-add-pill">+{add}</em>}
                        </div>
                        <strong>
                          {base + buff}
                          {buff > 0 && <small> (+{buff})</small>}
                        </strong>
                        <span className="stat-quad-sub">近7日 {mins}m</span>
                      </div>
                    )
                  })}
                </div>

                <label className="field">
                  <span>升级属性点托管策略</span>
                  <select
                    className="compact-select"
                    value={rpg.profile.autoAllocStrategy || 'manual'}
                    onChange={(e) => void changeStrategy(e.target.value)}
                  >
                    {STRATEGY_OPTIONS.map((opt) => (
                      <option key={opt.id} value={opt.id}>{opt.label}</option>
                    ))}
                  </select>
                </label>

                {activeAdvice && (
                  <div className="copilot-advice-box">
                    <p>{activeAdvice.rationale}</p>
                    <div className="inline-actions">
                      <Button size="sm" variant="outline" disabled={advising} onClick={() => void askAiStatAdvice()}>
                        <Sparkles /> {advising ? '分析中…' : 'AI 军师深度分析'}
                      </Button>
                      <Button
                        size="sm"
                        variant="default"
                        disabled={busy || activeAdvice.availablePoints <= 0}
                        onClick={() => void applyStatAllocation()}
                      >
                        <Check /> 采纳并加点 ({activeAdvice.availablePoints})
                      </Button>
                    </div>
                  </div>
                )}
              </div>

              {/* RIGHT: CLASS SKILLS & SPELL CASTING */}
              <div className="setting-card">
                <div className="setting-card-head">
                  <h4><Flame aria-hidden="true" /> {cls?.label ?? '职业'}技能施法台</h4>
                  <span className="meta-pill">MP {Math.round(cloudStats.mp)}/{Math.round(cloudStats.maxMp)}</span>
                </div>

                <div className="spell-list">
                  {(rpg.spells ?? []).map((spell) => (
                    <div
                      key={spell.id}
                      className="spell-card"
                      data-recommended={spell.recommended || undefined}
                      data-locked={!spell.unlocked || undefined}
                    >
                      <div className="spell-card-head">
                        <strong>{spell.name}</strong>
                        <span className="spell-mana-pill">{spell.mana} MP</span>
                        {!spell.unlocked && <span className="meta-pill">Lv.{spell.unlockLevel} 解锁</span>}
                        {spell.recommended && <span className="spell-rec-pill">推荐</span>}
                        <Button
                          size="sm"
                          variant={spell.recommended ? 'default' : 'outline'}
                          className="spell-cast-btn"
                          disabled={!spell.canCast || castingSpellId !== null}
                          onClick={() => void castSpell(spell)}
                        >
                          {castingSpellId === spell.id ? '施法中…' : '施放'}
                        </Button>
                      </div>
                      <p className="spell-desc">{spell.recommendReason ?? spell.description}</p>
                      {spell.targetType === 'task' && spell.unlocked && spellTargetCandidates.length > 0 && (
                        <div className="spell-target-row">
                          <span>目标任务</span>
                          <select
                            className="compact-select"
                            value={spellTargets[spell.id] ?? spell.suggestedTargetId ?? spellTargetCandidates[0]?.id ?? ''}
                            onChange={(e) => setSpellTargets((prev) => ({ ...prev, [spell.id]: e.target.value }))}
                          >
                            {spellTargetCandidates.map((t) => (
                              <option key={t.id} value={t.id}>
                                {t.text.slice(0, 26)} (蓝度 {t.value.toFixed(1)})
                              </option>
                            ))}
                          </select>
                        </div>
                      )}
                    </div>
                  ))}
                </div>
              </div>
            </div>
          ) : (
            /* L1 STANDALONE VIEW: Companions + Boss + Connect Habitica */
            <div className="bento-grid-2">
              <div className="setting-card">
                <div className="setting-card-head">
                  <h4><PawPrint aria-hidden="true" /> 本地伴侣图鉴</h4>
                  <span className="meta-pill">已解锁 {rpg.companion.unlockedCount}/{rpg.companion.totalCount}</span>
                </div>
                <div className="pet-spotlight">
                  <div className="pet-sprite-frame local-pet-frame">
                    <PawPrint className="pet-fallback-icon" aria-hidden="true" />
                  </div>
                  <div className="pet-spotlight-info">
                    <strong>{rpg.companion.name}</strong>
                    <span>{rpg.companion.title} · 升级成长 {rpg.companion.growthPercent}%</span>
                  </div>
                </div>
                <div className="companion-ladder">
                  {LOCAL_COMPANIONS_META.map((c) => {
                    const unlocked = rpg.profile.lvl >= c.unlockLevel
                    const active = rpg.companion.key === c.key
                    return (
                      <div key={c.key} className="companion-row" data-unlocked={unlocked || undefined} data-active={active || undefined}>
                        <PawPrint aria-hidden="true" />
                        <div className="companion-row-text">
                          <strong>{c.name}</strong>
                          <small>{c.title}</small>
                        </div>
                        <span className="meta-pill">{unlocked ? (active ? '出战中' : '已解锁') : `Lv.${c.unlockLevel} 解锁`}</span>
                      </div>
                    )
                  })}
                </div>
              </div>

              <div className="setting-card">
                <div className="setting-card-head">
                  <h4><Shield aria-hidden="true" /> 当前单机 Boss</h4>
                  <span className="meta-pill">HP {Math.round(rpg.profile.bossHp)}/{Math.round(rpg.profile.bossMaxHp)}</span>
                </div>
                <div className="boss-banner">
                  <div className="boss-emblem"><Shield aria-hidden="true" /></div>
                  <div className="boss-banner-info">
                    <strong>{rpg.profile.activeBossName}</strong>
                    <div className="rpg-track-lg">
                      <div className="rpg-fill rpg-boss" style={{ width: `${Math.min(100, (rpg.profile.bossHp / Math.max(1, rpg.profile.bossMaxHp)) * 100)}%` }} />
                    </div>
                    <small>剩余 {Math.round(rpg.profile.bossHp)} / {Math.round(rpg.profile.bossMaxHp)} HP · 击败自动奖励 25 金币并刷新下一只 Boss</small>
                  </div>
                </div>

                <div className="connect-habitica-box">
                  <h5>连接 Habitica 官方账号</h5>
                  <p>绑定后实时同步你的真实穿搭立绘、四栏任务板、四维属性、职业技能、宠物与小队副本，支持 Google / Apple / 邮箱直接登录。</p>
                  <Button size="sm" variant="default" disabled={busy || !native}
                    onClick={() => void bridge.openHabiticaWindow(true)
                      .then(() => onNotice({ text: '已打开 Habitica 登录窗，登录成功后自动抓取凭证绑定。' }))
                      .catch((reason) => onNotice({ text: errorMessage(reason), isError: true }))}>
                    <Swords /> 打开 Habitica 官网登录（自动绑定）
                  </Button>
                  <details className="rpg-token-details">
                    <summary>使用账号密码或 API Token 手动绑定</summary>
                    <div className="llm-config">
                      <label className="field">Habitica 账号 / 邮箱
                        <input value={habUser} placeholder="用户名或注册邮箱" onChange={(e) => setHabUser(e.target.value)} />
                      </label>
                      <label className="field">密码（仅用于换取 Token，绝不落盘）
                        <input type="password" value={habPass} placeholder="输入密码" onChange={(e) => setHabPass(e.target.value)} />
                      </label>
                      <Button size="sm" variant="outline" disabled={busy || !native} onClick={() => void loginPassword()}>
                        {busy ? '正在绑定…' : '账号密码绑定'}
                      </Button>
                      <label className="field">User ID（Habitica 设置 → 站点数据）
                        <input value={habUid} placeholder="UUID" onChange={(e) => setHabUid(e.target.value)} />
                      </label>
                      <label className="field">API Token（存入 Windows 凭据管理器）
                        <input type="password" value={habToken} placeholder="API Token" onChange={(e) => setHabToken(e.target.value)} />
                      </label>
                      <Button size="sm" variant="outline" disabled={busy || !native} onClick={() => void bindToken()}>
                        {busy ? '校验中…' : '校验并绑定 Token'}
                      </Button>
                    </div>
                  </details>
                </div>
              </div>
            </div>
          )}
        </>
      )}

      {/* SUBTAB 2: 4-PILLAR CLOUD TASK BOARD (Habits / Dailies+Checklists / To-Dos / Rewards + AI Match) */}
      {isCloud && subTab === 'tasks' && (
        <div className="taskboard-wrap">
          <div className="taskboard-toolbar">
            <div className="taskboard-pills" role="tablist" aria-label="Habitica 四栏任务">
              {([
                ['daily', '日常', taskCounts.daily],
                ['habit', '习惯', taskCounts.habit],
                ['todo', '待办', taskCounts.todo],
                ['reward', '奖励', taskCounts.reward],
              ] as const).map(([id, label, count]) => (
                <button
                  key={id}
                  type="button"
                  role="tab"
                  aria-selected={taskCol === id}
                  className="taskboard-pill"
                  onClick={() => setTaskCol(id)}
                >
                  <span>{label}</span>
                  <em>{count}</em>
                </button>
              ))}
            </div>

            <div className="taskboard-right-tools">
              {taskCol === 'daily' && (
                <label className="rules-switch">
                  <input type="checkbox" checked={onlyDue} onChange={(e) => setOnlyDue(e.target.checked)} />
                  <span>仅看今日</span>
                </label>
              )}
              <label className="taskboard-search">
                <Search aria-hidden="true" />
                <input
                  type="search"
                  value={taskSearch}
                  placeholder="筛选任务…"
                  onChange={(e) => setTaskSearch(e.target.value)}
                />
              </label>
              <Button size="sm" variant="default" disabled={matching || busy} onClick={() => void runAiMatch()}>
                <Sparkles /> {matching ? '核对中…' : 'AI 核对今日专注'}
              </Button>
            </div>
          </div>

          {/* AI Match Suggestions Banner */}
          {matches && matches.length > 0 && (
            <div className="ai-match-card">
              <div className="setting-card-head">
                <h4><Sparkles aria-hidden="true" /> AI 匹配到 {matches.length} 项今日专注对应的云端任务</h4>
                <div className="inline-actions">
                  <Button size="sm" variant="default" disabled={busy} onClick={() => void applySelectedMatches()}>
                    <Check /> 一键同步勾选
                  </Button>
                  <Button size="sm" variant="ghost" onClick={() => setMatches(null)}>收起</Button>
                </div>
              </div>
              <div className="ai-match-list">
                {matches.map((m) => {
                  const key = `${m.taskId}:${m.checklistItemId ?? ''}`
                  return (
                    <label key={key} className="ai-match-row">
                      <input
                        type="checkbox"
                        checked={Boolean(selectedMatches[key])}
                        onChange={(e) => setSelectedMatches((prev) => ({ ...prev, [key]: e.target.checked }))}
                      />
                      <div className="ai-match-text">
                        <strong>
                          {m.checklistText ? `${m.taskText} → ${m.checklistText}` : m.taskText}
                        </strong>
                        <small>{m.reason}</small>
                      </div>
                      <span className="meta-pill">{Math.round(m.confidence * 100)}%</span>
                    </label>
                  )
                })}
              </div>
            </div>
          )}

          {/* Quick Add Cloud Task */}
          <div className="taskboard-add-row">
            <input
              value={newTaskText}
              placeholder={
                taskCol === 'daily' ? '新建 Habitica 日常任务…'
                  : taskCol === 'habit' ? '新建 Habitica 习惯（支持 +/-）…'
                    : taskCol === 'todo' ? '新建 Habitica 待办事项…'
                      : '新建自定义奖励（金币兑换）…'
              }
              onChange={(e) => setNewTaskText(e.target.value)}
              onKeyDown={(e) => { if (e.key === 'Enter') void createTask() }}
            />
            {taskCol === 'reward' && (
              <label className="contract-num-wrap">
                <input
                  type="number"
                  min={1}
                  max={9999}
                  value={newTaskCost}
                  onChange={(e) => setNewTaskCost(Number(e.target.value) || 10)}
                />
                <span>金币</span>
              </label>
            )}
            <Button size="sm" variant="outline" disabled={busy || !newTaskText.trim()} onClick={() => void createTask()}>
              <Plus /> 新建
            </Button>
          </div>

          {/* Synced Task List */}
          <div className="cloud-task-list">
            {visibleTasks.length === 0 ? (
              <p className="muted">当前栏目暂无符合条件的 Habitica 任务（点击右上角「同步」刷新）。</p>
            ) : (
              visibleTasks.map((task) => {
                const boundProject = boundProjectByTaskId.get(task.id)
                const attrMeta = ATTR_META[task.attribute] ?? ATTR_META.str
                return (
                  <div
                    key={task.id}
                    className="cloud-task-card"
                    data-completed={task.completed || undefined}
                  >
                    <div className="cloud-task-main">
                      {task.taskType === 'habit' ? (
                        <div className="habit-score-btns">
                          {task.up && (
                            <button type="button" className="habit-btn habit-up" title="正面 +1" disabled={busy} onClick={() => void scoreTask(task, 'up')}>
                              <Plus />
                            </button>
                          )}
                          {task.down && (
                            <button type="button" className="habit-btn habit-down" title="负面 -1" disabled={busy} onClick={() => void scoreTask(task, 'down')}>
                              <Minus />
                            </button>
                          )}
                        </div>
                      ) : task.taskType === 'reward' ? (
                        <Button size="sm" variant="outline" className="reward-buy-btn" disabled={busy || rpg.profile.gp < task.cost}
                          onClick={() => void scoreTask(task, 'up')}>
                          <Coins /> {task.cost.toFixed(0)}
                        </Button>
                      ) : (
                        <button
                          type="button"
                          className="task-check-btn"
                          data-checked={task.completed || undefined}
                          aria-label={task.completed ? '取消勾选' : '勾选完成'}
                          disabled={busy}
                          onClick={() => void scoreTask(task, task.completed ? 'down' : 'up')}
                        >
                          {task.completed && <Check />}
                        </button>
                      )}

                      <div className="cloud-task-body">
                        <div className="cloud-task-title-row">
                          <strong>{task.text}</strong>
                          {boundProject && (
                            <span className="bound-proj-pill" title={`已关联 FocusLedger 项目：${boundProject.name}`}>
                              <Link2 aria-hidden="true" /> {boundProject.name}
                            </span>
                          )}
                        </div>
                        {task.notes && <p className="cloud-task-notes">{task.notes}</p>}
                        <div className="cloud-task-meta">
                          {task.taskType !== 'reward' && (
                            <span className="attr-chip" style={{ '--stat-tint': attrMeta.tint } as CSSProperties}>
                              {attrMeta.short}
                            </span>
                          )}
                          {task.taskType === 'daily' && task.streak > 0 && <span>连胜 {task.streak} 天</span>}
                          {task.taskType === 'habit' && <span>+{task.counterUp} / -{task.counterDown}</span>}
                          {task.taskType === 'todo' && task.date && <span>截止 {task.date.slice(0, 10)}</span>}
                        </div>
                      </div>
                    </div>

                    {task.checklist.length > 0 && (
                      <div className="cloud-checklist">
                        {task.checklist.map((item) => (
                          <label key={item.id} className="cloud-check-item" data-done={item.completed || undefined}>
                            <input
                              type="checkbox"
                              checked={item.completed}
                              disabled={busy}
                              onChange={() => void toggleChecklist(task.id, item.id)}
                            />
                            <span>{item.text}</span>
                          </label>
                        ))}
                      </div>
                    )}
                  </div>
                )
              })
            )}
          </div>
        </div>
      )}

      {/* SUBTAB 3: PETS, MOUNTS & PARTY */}
      {isCloud && subTab === 'stable' && cloudStats && (
        <div className="bento-grid-2">
          <div className="setting-card">
            <div className="setting-card-head">
              <h4><PawPrint aria-hidden="true" /> 宠物与坐骑</h4>
              <span className="meta-pill">{cloudStats.petCount} 宠 · {cloudStats.mountCount} 坐骑</span>
            </div>

            <div className="pet-spotlight">
              <div className="pet-sprite-frame">
                {cloudStats.currentPet ? (
                  <PixelSprite
                    src={`${HABITICA_IMG_BASE}/Pet-${cloudStats.currentPet}.png`}
                    alt={cloudStats.currentPet}
                    className="pet-sprite-img"
                  />
                ) : (
                  <PawPrint className="pet-fallback-icon" aria-hidden="true" />
                )}
              </div>
              <div className="pet-spotlight-info">
                <strong>{cloudStats.currentPet ? formatPetName(cloudStats.currentPet) : '未装备出战宠物'}</strong>
                <span>当前坐骑：{cloudStats.currentMount ? formatPetName(cloudStats.currentMount) : '未装备'}</span>
              </div>
            </div>

            <div className="inventory-stats">
              <div><Package aria-hidden="true" /><span>宠物蛋</span><strong>{cloudStats.eggCount}</strong></div>
              <div><Sparkles aria-hidden="true" /><span>孵化药水</span><strong>{cloudStats.potionCount}</strong></div>
              <div><Heart aria-hidden="true" /><span>宠物粮</span><strong>{cloudStats.foodCount}</strong></div>
            </div>

            {cloudStats.ownedPets.length > 0 && (
              <div className="pet-gallery">
                {cloudStats.ownedPets.map((key) => (
                  <div key={key} className="pet-mini-tile" title={formatPetName(key)}>
                    <PixelSprite src={`${HABITICA_IMG_BASE}/Pet-${key}.png`} alt={key} className="pet-mini-img" />
                    <span>{formatPetName(key)}</span>
                  </div>
                ))}
              </div>
            )}

            {cloudStats.eggs.length > 0 && (
              <div className="egg-bag">
                <span className="sub-label">背包宠物蛋</span>
                <div className="tag-cloud">
                  {cloudStats.eggs.map((egg) => (
                    <span key={egg.key} className="tag-chip">{formatPetName(egg.key)} ×{egg.count}</span>
                  ))}
                </div>
              </div>
            )}
          </div>

          <div className="setting-card">
            <div className="setting-card-head">
              <h4><Users aria-hidden="true" /> 小队与副本队友</h4>
              <span className="meta-pill">
                {party ? `${party.partyName} · ${party.memberCount} 人` : '未加入小队'}
              </span>
            </div>

            {party ? (
              <>
                <div className="boss-banner">
                  {party.questKey && (
                    <PixelSprite
                      src={`${HABITICA_IMG_BASE}/quest_${party.questKey}.png`}
                      alt={party.questKey}
                      className="boss-sprite-img"
                    />
                  )}
                  <div className="boss-banner-info">
                    <strong>{party.active ? `进行中副本：${party.questKey ?? 'Boss 讨伐'}` : '小队当前暂无进行中的副本'}</strong>
                    {party.active && party.bossHp !== null && (
                      <div className="boss-metrics">
                        <span>Boss 剩余血量：{party.bossHp.toFixed(1)}</span>
                        {party.bossRage !== null && party.bossRage > 0 && <span>狂暴值：{party.bossRage.toFixed(1)}</span>}
                      </div>
                    )}
                  </div>
                </div>

                {party.members.length > 0 ? (
                  <div className="teammate-list">
                    {party.members.map((member) => {
                      const mcls = getClassMeta(member.className)
                      return (
                        <div key={member.name} className="teammate-card teammate-card-grid">
                          {member.avatar && (
                            <HabiticaAvatar
                              look={member.avatar}
                              scale={0.44}
                              className="teammate-avatar-frame"
                              title={`${member.name} · ${mcls.label} Lv.${member.lvl}`}
                            />
                          )}
                          <div className="teammate-body">
                            <div className="teammate-head">
                              <strong>{member.name}</strong>
                              <span className="rpg-class-pill" style={{ '--cls-tint': mcls.tint } as CSSProperties}>{mcls.label}</span>
                              <span className="teammate-class">Lv.{member.lvl}</span>
                              <span className="teammate-dmg" title="今日待结算 Boss 伤害">+{member.pendingDamage.toFixed(1)} 伤害</span>
                            </div>
                            <div className="teammate-bars">
                              <div className="mini-bar-wrap" title={`HP ${Math.round(member.hp)}/${Math.round(member.maxHp)}`}>
                                <span>HP</span>
                                <div className="rpg-track"><div className="rpg-fill rpg-hp" style={{ width: `${Math.min(100, (member.hp / Math.max(1, member.maxHp)) * 100)}%` }} /></div>
                              </div>
                              <div className="mini-bar-wrap" title={`MP ${Math.round(member.mp)}/${Math.round(member.maxMp)}`}>
                                <span>MP</span>
                                <div className="rpg-track"><div className="rpg-fill rpg-mp" style={{ width: `${Math.min(100, (member.mp / Math.max(1, member.maxMp)) * 100)}%` }} /></div>
                              </div>
                            </div>
                            {member.currentPet && (
                              <div className="teammate-pet">
                                <PixelSprite
                                  src={`${HABITICA_IMG_BASE}/Pet-${member.currentPet}.png`}
                                  alt={member.currentPet}
                                  className="teammate-pet-img"
                                />
                                <span>携带宠物：{formatPetName(member.currentPet)}</span>
                              </div>
                            )}
                          </div>
                        </div>
                      )
                    })}
                  </div>
                ) : (
                  <p className="muted">暂未获取到队友数据，点击上方「同步」刷新。</p>
                )}
              </>
            ) : (
              <div className="empty-party-box">
                <p className="muted">尚未加入 Habitica 小队或暂未拉取到小队信息。打开 Habitica 官网窗即可组队开启 Boss 副本。</p>
                <Button size="sm" variant="outline" onClick={() => void bridge.openHabiticaWindow(false).catch((reason) => onNotice({ text: errorMessage(reason), isError: true }))}>
                  <Swords /> 打开 Habitica 官网窗
                </Button>
              </div>
            )}
          </div>
        </div>
      )}

      <p className="rpg-license-foot">
        透明公示：Habitica API 通信与 Windows 凭据存取逻辑全部收敛于仓库 <code>audit/habitica_bridge.rs</code>。RPG pixel art sprites loaded remotely from Habitica (https://habitica.com), licensed under CC-BY-NC-SA 3.0.
      </p>
    </div>
  )
}
