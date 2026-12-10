import { useEffect, useRef, useState } from 'react'
import { open } from '@tauri-apps/plugin-dialog'
import { version as appVersion } from '../../package.json'
import { useStore } from '../store'
import { IS_ANDROID } from '../api/tauri'
import { ViewHeader, ThemeSwitcher, Icon } from './Common'
import type { AiMode, ArchiveCheckResult, ArchiveProgressEvent, LlmConfig, PerfResult, ProviderProfile, SnapshotInfo } from '../shared/types'

const PROVIDERS = [
  { key: 'deepseek', name: 'DeepSeek', baseUrl: 'https://api.deepseek.com/v1', model: 'deepseek-chat', desc: '性价比高，中文创作能力强' },
  { key: 'kimi', name: 'Kimi · 月之暗面', baseUrl: 'https://api.moonshot.cn/v1', model: 'moonshot-v1-32k', desc: '超长上下文，适合整卷喂入' },
  { key: 'glm', name: '智谱 GLM', baseUrl: 'https://open.bigmodel.cn/api/paas/v4', model: 'glm-4.7-flash', desc: 'glm-4.7-flash 免费，高峰期可能限流' },
  { key: 'qwen', name: '通义千问', baseUrl: 'https://dashscope.aliyuncs.com/compatible-mode/v1', model: 'qwen-plus', desc: '阿里系，生态齐全' },
  { key: 'custom', name: '自定义', baseUrl: '', model: '', desc: '任意 OpenAI 兼容接口' }
]

/** 设置视图：主题 / AI 接入（M2 已解锁）/ 数据 / 关于 */
export default function SettingsView() {
  const config = useStore((s) => s.config)
  const saveConfig = useStore((s) => s.saveConfig)
  const loadConfig = useStore((s) => s.loadConfig)
  /* v2.10：预算 / 自动归档 */
  const setBudget = useStore((s) => s.setBudget)
  const autoArchiveNow = useStore((s) => s.autoArchiveNow)
  const [autoDays, setAutoDays] = useState(7)
  const [autoKeep, setAutoKeep] = useState(8)
  const [autoMsg, setAutoMsg] = useState<string | null>(null)
  /* ----- v2.4：全局每日写作目标（config.json dailyGoal） ----- */
  const dailyGoal = useStore((s) => s.dailyGoal)
  const saveDailyGoal = useStore((s) => s.saveDailyGoal)
  const [goalDraft, setGoalDraft] = useState<number | null>(null)

  // v4.3：首次进入且没有配置时，直接用默认服务商预填地址与模型，不需要先切换一次
  const [provider, setProvider] = useState(PROVIDERS[0].key)
  const [baseUrl, setBaseUrl] = useState(PROVIDERS[0].baseUrl)
  const [apiKey, setApiKey] = useState('')
  const [model, setModel] = useState(PROVIDERS[0].model)
  /* v4.4.2：每个服务商各自保存的凭据；切换时先把当前表单存进本表，再读目标服务商 */
  const [providerProfiles, setProviderProfiles] = useState<Record<string, ProviderProfile>>({})
  /* v4.4.2：从服务商 /models 拉到的可选模型列表（输入框下拉用） */
  const [modelOptions, setModelOptions] = useState<string[]>([])
  const [loadingModels, setLoadingModels] = useState(false)
  const [modelMsg, setModelMsg] = useState<string | null>(null)
  /* v4.4.2：可用模型单独做成一个全屏列表页，点选后回填模型名 */
  const [modelPickerOpen, setModelPickerOpen] = useState(false)
  const [modelFilter, setModelFilter] = useState('')
  /* ----- v2：毒舌编辑预设 ----- */
  const [useEditor, setUseEditor] = useState(false)
  const [edBaseUrl, setEdBaseUrl] = useState('')
  const [edApiKey, setEdApiKey] = useState('')
  const [edModel, setEdModel] = useState('')
  /* ----- v2.10：写作模型预设（初稿/摘要/伏笔/续写/润色/扩写） ----- */
  const [useDrafter, setUseDrafter] = useState(false)
  const [drBaseUrl, setDrBaseUrl] = useState('')
  const [drApiKey, setDrApiKey] = useState('')
  const [drModel, setDrModel] = useState('')
  /* ----- v2.10：单价 / 预算 ----- */
  const [priceInput, setPriceInput] = useState('')
  const [priceOutput, setPriceOutput] = useState('')
  const [maxOut, setMaxOut] = useState('')
  const [budgetVal, setBudgetVal] = useState('')
  const [budgetUnit, setBudgetUnit] = useState<'cny' | 'token'>('cny')
  const [budgetBlock, setBudgetBlock] = useState(false)
  const [budgetSaved, setBudgetSaved] = useState(false)
  const [dataDir, setDataDir] = useState('')
  /* v4.1.1：更改数据目录（复制到空目录并切换；旧目录保留） */
  const [dirBusy, setDirBusy] = useState(false)
  const [dirMsg, setDirMsg] = useState<string | null>(null)
  const [saved, setSaved] = useState(false)
  const [testing, setTesting] = useState(false)
  const [testResult, setTestResult] = useState<string | null>(null)
  /* v2.9.4：连接测试的监听/定时器句柄（卸载清理 + 超时兜底，防"永久测试中"与泄漏） */
  const testDoneUnsubRef = useRef<(() => void) | null>(null)
  const testChunkUnsubRef = useRef<(() => void) | null>(null)
  const testTimerRef = useRef<number | null>(null)
  const testReqRef = useRef<string | null>(null)

  // 载入已保存配置
  useEffect(() => {
    void loadConfig()
    void window.api.getDataDir().then(setDataDir).catch(() => {})
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  useEffect(() => {
    if (config) {
      const providerKey = config.provider || PROVIDERS[0].key
      const preset = PROVIDERS.find((p) => p.key === providerKey) ?? PROVIDERS[0]
      setProvider(providerKey)
      // 旧配置可能只存了 provider，没有地址/模型：用该服务商预设补齐，避免空白表单
      setBaseUrl(config.baseUrl || preset.baseUrl)
      setApiKey(config.apiKey || '')
      setModel(config.model || preset.model)
      if (config.editor) {
        setUseEditor(true)
        setEdBaseUrl(config.editor.baseUrl || '')
        setEdApiKey(config.editor.apiKey || '')
        setEdModel(config.editor.model || '')
      }
      // v2.10：写作模型预设 / 单价 / 输出上限
      if (config.drafter) {
        setUseDrafter(true)
        setDrBaseUrl(config.drafter.baseUrl || '')
        setDrApiKey(config.drafter.apiKey || '')
        setDrModel(config.drafter.model || '')
      }
      setPriceInput(config.priceInput ? String(config.priceInput) : '')
      setPriceOutput(config.priceOutput ? String(config.priceOutput) : '')
      setMaxOut(config.maxOutputTokens ? String(config.maxOutputTokens) : '')
      // v4.4.2：载入各服务商独立凭据；当前激活的服务商也写一份进表，保证切走再切回原样
      const seeded: Record<string, ProviderProfile> = { ...(config.providerProfiles ?? {}) }
      seeded[providerKey] = {
        baseUrl: config.baseUrl || preset.baseUrl,
        apiKey: config.apiKey || '',
        model: config.model || preset.model
      }
      setProviderProfiles(seeded)
    }
  }, [config])

  // v2.10：预算（独立命令，随 config 之外单独加载）
  const budget = useStore((s) => s.budget)
  useEffect(() => {
    if (budget) {
      if (budget.budget > 0 && budgetVal === '') setBudgetVal(String(budget.budget))
      setBudgetUnit(budget.unit === 'token' ? 'token' : 'cny')
      setBudgetBlock(budget.blockEnabled)
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [budget?.monthLabel])

  /**
   * v4.4.2：组装完整 LlmConfig（主模型 + 各服务商独立凭据 + 编辑/写作预设 + 单价）。
   * 保存配置与切换服务商共用，保证 providerProfiles 始终与主模型一致落盘。
   */
  const buildFullConfig = (
    overrides: {
      provider?: string
      baseUrl?: string
      apiKey?: string
      model?: string
      providerProfiles?: Record<string, ProviderProfile>
    } = {}
  ): LlmConfig => {
    const prov = overrides.provider ?? provider
    const bu = overrides.baseUrl ?? baseUrl
    const ak = overrides.apiKey ?? apiKey
    const md = overrides.model ?? model
    const profiles =
      overrides.providerProfiles ?? { ...providerProfiles, [prov]: { baseUrl: bu, apiKey: ak, model: md } }
    return {
      provider: prov,
      baseUrl: bu.trim(),
      apiKey: ak.trim(),
      model: md.trim(),
      providerProfiles: profiles,
      editor:
        useEditor && edModel.trim()
          ? {
              provider: 'custom',
              baseUrl: edBaseUrl.trim() || bu.trim(),
              apiKey: edApiKey.trim() || ak.trim(),
              model: edModel.trim()
            }
          : undefined,
      drafter:
        useDrafter && drModel.trim()
          ? {
              provider: 'custom',
              baseUrl: drBaseUrl.trim() || bu.trim(),
              apiKey: drApiKey.trim() || ak.trim(),
              model: drModel.trim()
            }
          : undefined,
      priceInput: Math.max(0, Number(priceInput) || 0),
      priceOutput: Math.max(0, Number(priceOutput) || 0),
      maxOutputTokens: Number(maxOut) > 0 ? Math.round(Number(maxOut)) : null
    }
  }

  /**
   * v4.4.2：切换服务商时，把当前表单存进该服务商的独立槽位并落盘，
   * 再读出目标服务商上次保存的配置；未保存过则用预设地址/模型、密钥留空。
   */
  const pickProvider = async (p: (typeof PROVIDERS)[number]) => {
    if (p.key === provider) return
    const next: Record<string, ProviderProfile> = {
      ...providerProfiles,
      [provider]: { baseUrl, apiKey, model }
    }
    const saved = next[p.key]
    const t = saved ? saved : { baseUrl: p.baseUrl, apiKey: '', model: p.model }
    try {
      await saveConfig(
        buildFullConfig({ provider: p.key, baseUrl: t.baseUrl, apiKey: t.apiKey, model: t.model, providerProfiles: next })
      )
    } catch {
      /* 落盘失败不阻断表单切换，下次点保存会再写 */
    }
    setProvider(p.key)
    setBaseUrl(t.baseUrl)
    setApiKey(t.apiKey)
    setModel(t.model)
    setProviderProfiles(next)
    setModelOptions([])
    setModelMsg(null)
  }

  /**
   * v4.1.1：更改数据目录。
   * 先保存并关闭当前书籍，再让 Rust 把旧目录完整复制到所选空目录并持久化指针；
   * 成功后刷新书架/配置，旧目录保留作为备份。
   */
  const handleChangeDataDir = async () => {
    if (dirBusy) return
    const picked = await open({
      directory: true,
      multiple: false,
      title: '选择新的数据目录（必须为空文件夹）'
    })
    if (!picked || Array.isArray(picked)) return
    if (
      !window.confirm(
        `将把当前数据复制到：\n${picked}\n\n旧目录会保留作为备份；切换前会先保存并关闭当前书籍。确定继续吗？`
      )
    ) {
      return
    }
    setDirBusy(true)
    setDirMsg(null)
    try {
      const st = useStore.getState()
      const hadBook = !!st.story
      if (hadBook) await st.closeBook({ skipAutoSync: true })
      await window.api.setDataDir(picked)
      await st.refreshBooks()
      await st.loadConfig()
      await st.loadBudget()
      await st.loadDailyGoal()
      await st.loadBackupSettings()
      setDataDir(picked)
      setDirMsg('已切换数据目录（旧目录已保留）')
      if (hadBook) {
        useStore.getState().setView('settings')
        window.alert('数据目录已切换，当前书籍已关闭，请从书架重新打开。')
      }
    } catch (e) {
      setDirMsg(`切换失败：${typeof e === 'string' ? e : String(e)}`)
    } finally {
      setDirBusy(false)
    }
  }

  const handleSave = async () => {
    if (!baseUrl.trim() || !model.trim()) return
    // v4.4.2：buildFullConfig 统一组装（含各服务商独立凭据与编辑/写作预设回填）
    await saveConfig(buildFullConfig())
    // v2.10：预算与单价一起保存（单价变了，口径可能从 token 切回 cny）
    if (budgetVal.trim() && Number(budgetVal) >= 0) {
      await setBudget(Number(budgetVal), budgetUnit, budgetBlock)
    }
    setSaved(true)
    setTimeout(() => setSaved(false), 2000)
  }

  /** v4.4.2：拉取当前服务商的模型列表（GET /models），供输入框下拉选择 */
  const handleFetchModels = async () => {
    if (!baseUrl.trim() || !apiKey.trim() || loadingModels) return
    setLoadingModels(true)
    setModelMsg(null)
    try {
      const list = await window.api.listModels(baseUrl.trim(), apiKey.trim())
      setModelOptions(list)
      setModelFilter('')
      setModelPickerOpen(true)
      setModelMsg(`已获取 ${list.length} 个模型，在列表页点选即可`)
    } catch (e) {
      setModelOptions([])
      setModelPickerOpen(false)
      setModelMsg(`❌ 获取失败：${typeof e === 'string' ? e : String(e)}`)
    } finally {
      setLoadingModels(false)
    }
  }

  /** v2.9.4：清理测试监听与超时定时器（卸载时也执行，防泄漏） */
  const cleanupTestListeners = () => {
    testDoneUnsubRef.current?.()
    testDoneUnsubRef.current = null
    testChunkUnsubRef.current?.()
    testChunkUnsubRef.current = null
    if (testTimerRef.current !== null) {
      window.clearTimeout(testTimerRef.current)
      testTimerRef.current = null
    }
    testReqRef.current = null
  }

  useEffect(() => cleanupTestListeners, [])

  const handleTest = async () => {
    if (!baseUrl.trim() || !apiKey.trim() || !model.trim() || testing) return
    setTesting(true)
    setTestResult(null)
    const requestId = crypto.randomUUID()
    testReqRef.current = requestId
    testChunkUnsubRef.current = window.api.onAiChunk((id, delta) => {
      if (id === requestId && delta) setTestResult((r) => (r ?? '') + delta)
    })
    testDoneUnsubRef.current = window.api.onAiDone((id, error) => {
      if (id !== requestId) return
      cleanupTestListeners()
      setTesting(false)
      setTestResult(error ? `❌ ${error}` : '✅ 连接成功，模型已就绪')
    })
    // v2.9.4：30s 兜底——后端不回 done（地址不通/断流）时不再永久"测试中"
    testTimerRef.current = window.setTimeout(() => {
      if (testReqRef.current !== requestId) return
      cleanupTestListeners()
      setTesting(false)
      setTestResult('❌ 连接超时（30 秒无响应），请检查地址与网络')
    }, 30000)
    try {
      await window.api.aiStart({
        requestId,
        mode: 'test' as AiMode,
        config: { provider, baseUrl: baseUrl.trim(), apiKey: apiKey.trim(), model: model.trim() },
        title: '',
        text: ''
      })
    } catch (e) {
      cleanupTestListeners()
      setTesting(false)
      setTestResult(`❌ ${String(e)}`)
    }
  }

  const formOk = baseUrl.trim() !== '' && model.trim() !== '' && apiKey.trim() !== ''

  return (
    <div className="mx-auto max-w-3xl px-4 py-6 md:px-10 md:py-8">
      <ViewHeader title="设置" desc="外观、AI 接入与本地数据" />

      {/* 主题 */}
      <section className="animate-rise mb-6 rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-4 md:p-6">
        <h3 className="mb-4 flex items-center gap-2 text-sm font-bold">
          <Icon name="spark" size={15} className="text-[var(--accent)]" /> 外观
        </h3>
        <div className="flex items-center justify-between">
          <span className="text-sm text-[var(--dim)]">编辑器主题</span>
          <ThemeSwitcher />
        </div>
      </section>

      {/* AI 接入 */}
      <section
        className="animate-rise mb-6 rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-4 md:p-6"
        style={{ animationDelay: '0.08s' }}
      >
        <div className="mb-1 flex items-center justify-between">
          <h3 className="flex items-center gap-2 text-sm font-bold">
            <Icon name="write" size={15} className="text-[var(--accent)]" /> AI 模型接入
          </h3>
          <span className="flex items-center gap-1 rounded-full bg-emerald-400/10 px-2 py-0.5 text-[10px] font-medium text-emerald-500">
            ✓ M2 已解锁
          </span>
        </div>
        <p className="mb-4 text-xs leading-relaxed text-[var(--dim)]">
          自带 API Key 模式：密钥只保存在你电脑的 data/config.json，请求直连服务商，不经任何第三方服务器。
        </p>

        {/* 服务商选择 */}
        <div className="mb-4 grid grid-cols-3 gap-2.5">
          {PROVIDERS.map((p) => {
            const active = provider === p.key
            return (
              <button
                key={p.key}
                onClick={() => pickProvider(p)}
                title={p.desc}
                className={`relative rounded-xl border p-3 text-left transition-all duration-300 ${
                  active
                    ? 'border-[var(--accent)] bg-[var(--accent-soft)] shadow-[0_0_0_3px_var(--accent-soft)]'
                    : 'border-[var(--border)] hover:border-[var(--accent)]'
                }`}
              >
                <div className="text-sm font-semibold">{p.name}</div>
                <div className="mt-0.5 truncate text-[10px] text-[var(--dim)]">{p.desc}</div>
                {active && (
                  <span className="absolute right-2 top-2 flex h-4 w-4 items-center justify-center rounded-full bg-[var(--accent)] text-[9px] text-white">
                    ✓
                  </span>
                )}
              </button>
            )
          })}
        </div>

        {/* 表单 */}
        <div className="space-y-3">
          <label className="block">
            <span className="mb-1 block text-xs text-[var(--dim)]">API Key</span>
            <input
              type="password"
              value={apiKey}
              onChange={(e) => {
                setApiKey(e.target.value)
                setSaved(false)
              }}
              placeholder="sk-…（在服务商官网的控制台创建）"
              className="h-10 w-full rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-4 text-sm outline-none transition-all focus:border-[var(--accent)] focus:shadow-[0_0_0_4px_var(--accent-soft)]"
            />
          </label>
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <label className="block">
              <span className="mb-1 block text-xs text-[var(--dim)]">
                Base URL{provider === 'custom' ? '' : '（已自动填充）'}
              </span>
              <input
                value={baseUrl}
                onChange={(e) => {
                  setBaseUrl(e.target.value)
                  setSaved(false)
                }}
                placeholder="https://…/v1"
                className="h-10 w-full rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-4 text-xs outline-none transition-all focus:border-[var(--accent)]"
              />
            </label>
            <label className="block">
              <span className="mb-1 flex items-center justify-between text-xs text-[var(--dim)]">
                <span>模型名</span>
                <span className="flex items-center gap-1.5">
                  <button
                    type="button"
                    onClick={() => {
                      setModelFilter('')
                      setModelPickerOpen(true)
                    }}
                    disabled={modelOptions.length === 0}
                    className="rounded-md px-1.5 py-0.5 text-[10px] text-[var(--dim)] transition-colors hover:bg-[var(--accent-soft)] hover:text-[var(--accent)] disabled:cursor-not-allowed disabled:opacity-40"
                  >
                    列表
                  </button>
                  <button
                    type="button"
                    onClick={() => void handleFetchModels()}
                    disabled={!baseUrl.trim() || !apiKey.trim() || loadingModels}
                    className="rounded-md px-1.5 py-0.5 text-[10px] text-[var(--accent)] transition-colors hover:bg-[var(--accent-soft)] disabled:cursor-not-allowed disabled:opacity-40"
                  >
                    {loadingModels ? '获取中…' : '获取模型'}
                  </button>
                </span>
              </span>
              <input
                value={model}
                onChange={(e) => {
                  setModel(e.target.value)
                  setSaved(false)
                }}
                placeholder="可手输，或点「获取模型」后在列表里选"
                className="h-10 w-full rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-4 text-xs outline-none transition-all focus:border-[var(--accent)]"
              />
            </label>
          </div>
          {modelMsg && (
            <p
              className={`text-xs leading-relaxed ${
                modelMsg.startsWith('❌') ? 'rounded-lg bg-red-500/10 px-3 py-2 text-red-400' : 'text-[var(--dim)]'
              }`}
            >
              {modelMsg}
            </p>
          )}
        </div>

        {/* 操作 */}
        <div className="mt-4 flex items-center gap-3">
          <button
            onClick={() => void handleSave()}
            disabled={!formOk}
            className="btn-grad h-10 rounded-xl px-5 text-sm font-semibold text-white disabled:opacity-40"
          >
            {saved ? '✓ 已保存' : '保存配置'}
          </button>
          <button
            onClick={() => void handleTest()}
            disabled={!formOk || testing}
            className="flex h-10 w-32 items-center justify-center gap-2 rounded-xl border border-[var(--border)] text-sm transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:cursor-not-allowed disabled:opacity-40"
          >
            {testing && <span className="save-dot" />}
            {testing ? '测试中…' : '测试连接'}
          </button>
        </div>
        {/* v2.9.4：测试结果独立成行——原实现内联在按钮行里，报错一长整行被撑变形；
            按结果着色（成功绿 / 失败红），文字可换行不再挤压按钮 */}
        {testResult && (
          <p
            className={`mt-3 flex items-start gap-1.5 break-all text-xs leading-relaxed ${
              testResult.startsWith('✅')
                ? 'text-emerald-500'
                : testResult.startsWith('❌')
                  ? 'rounded-lg bg-red-500/10 px-3 py-2 text-red-400'
                  : 'text-[var(--dim)]'
            }`}
          >
            {testResult}
          </p>
        )}
      </section>

      {/* 毒舌编辑预设（v2） */}
      <section
        className="animate-rise mb-6 rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-4 md:p-6"
        style={{ animationDelay: '0.12s' }}
      >
        <div className="mb-1 flex items-center justify-between">
          <h3 className="flex items-center gap-2 text-sm font-bold">
            <Icon name="web" size={15} className="text-[var(--accent)]" /> 毒舌编辑模型
          </h3>
          <label className="flex items-center gap-2 text-xs text-[var(--dim)]">
            <input
              type="checkbox"
              checked={useEditor}
              onChange={(e) => setUseEditor(e.target.checked)}
              className="accent-[var(--accent)]"
            />
            单独配置（缺省用主模型）
          </label>
        </div>
        <p className="mb-4 text-xs leading-relaxed text-[var(--dim)]">
          流水线的「毒舌编辑」阶段会用这个模型对照设定卡与前情挑刺。挑便宜快的小模型即可，修订仍用主模型。
        </p>
        {useEditor && (
          <div className="space-y-3">
            <label className="block">
              <span className="mb-1 block text-xs text-[var(--dim)]">编辑模型 API Key</span>
              <input
                type="password"
                value={edApiKey}
                onChange={(e) => setEdApiKey(e.target.value)}
                placeholder="留空则沿用主模型 Key"
                className="h-10 w-full rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-4 text-sm outline-none transition-all focus:border-[var(--accent)]"
              />
            </label>
            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <label className="block">
                <span className="mb-1 block text-xs text-[var(--dim)]">Base URL</span>
                <input
                  value={edBaseUrl}
                  onChange={(e) => setEdBaseUrl(e.target.value)}
                  placeholder="留空则沿用主模型 Base URL"
                  className="h-10 w-full rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-4 text-xs outline-none transition-all focus:border-[var(--accent)]"
                />
              </label>
              <label className="block">
                <span className="mb-1 block text-xs text-[var(--dim)]">模型名</span>
                <input
                  value={edModel}
                  onChange={(e) => setEdModel(e.target.value)}
                  placeholder="如 glm-4.7-flash"
                  className="h-10 w-full rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-4 text-xs outline-none transition-all focus:border-[var(--accent)]"
                />
              </label>
            </div>
          </div>
        )}
      </section>

      {/* v2.10：写作模型预设（初稿/摘要/伏笔/人物/续写/润色/扩写） */}
      <section
        className="animate-rise mb-6 rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-4 md:p-6"
        style={{ animationDelay: '0.1s' }}
      >
        <div className="mb-1 flex items-center justify-between">
          <h3 className="flex items-center gap-2 text-sm font-bold">
            <Icon name="write" size={15} className="text-[var(--accent)]" /> 写作模型
          </h3>
          <label className="flex items-center gap-2 text-xs text-[var(--dim)]">
            <input
              type="checkbox"
              checked={useDrafter}
              onChange={(e) => setUseDrafter(e.target.checked)}
              className="accent-[var(--accent)]"
            />
            单独配置（缺省用主模型）
          </label>
        </div>
        <p className="mb-4 text-xs leading-relaxed text-[var(--dim)]">
          流水线的「初稿 / 摘要 / 伏笔 / 人物状态」与编辑器的「续写 / 润色 / 扩写」走这个模型。
          省钱组合：写作模型选便宜的，毒舌编辑与修订用主模型或更强的。
        </p>
        {useDrafter && (
          <div className="space-y-3">
            <label className="block">
              <span className="mb-1 block text-xs text-[var(--dim)]">写作模型 API Key</span>
              <input
                type="password"
                value={drApiKey}
                onChange={(e) => setDrApiKey(e.target.value)}
                placeholder="留空则沿用主模型 Key"
                className="h-10 w-full rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-4 text-sm outline-none transition-all focus:border-[var(--accent)]"
              />
            </label>
            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <label className="block">
                <span className="mb-1 block text-xs text-[var(--dim)]">Base URL</span>
                <input
                  value={drBaseUrl}
                  onChange={(e) => setDrBaseUrl(e.target.value)}
                  placeholder="留空则沿用主模型 Base URL"
                  className="h-10 w-full rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-4 text-xs outline-none transition-all focus:border-[var(--accent)]"
                />
              </label>
              <label className="block">
                <span className="mb-1 block text-xs text-[var(--dim)]">模型名</span>
                <input
                  value={drModel}
                  onChange={(e) => setDrModel(e.target.value)}
                  placeholder="如 deepseek-chat / glm-4.7-flash"
                  className="h-10 w-full rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-4 text-xs outline-none transition-all focus:border-[var(--accent)]"
                />
              </label>
            </div>
          </div>
        )}
      </section>

      {/* v2.10：预算与用量 */}
      <section
        className="animate-rise mb-6 rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-4 md:p-6"
        style={{ animationDelay: '0.11s' }}
      >
        <h3 className="mb-1 flex items-center gap-2 text-sm font-bold">
          <Icon name="stats" size={15} className="text-[var(--accent)]" /> 预算与用量
        </h3>
        <p className="mb-4 text-xs leading-relaxed text-[var(--dim)]">
          按月汇总所有书的模型消耗。填了单价才能按「元」算——单价照抄厂商定价页（元 / 百万 token）。预算为 0 表示不限。
        </p>
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
          <label className="block">
            <span className="mb-1 block text-xs text-[var(--dim)]">输入单价（元 / 百万）</span>
            <input
              type="number"
              min={0}
              step="0.01"
              value={priceInput}
              onChange={(e) => setPriceInput(e.target.value)}
              placeholder="如 2"
              className="h-10 w-full rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-4 text-sm outline-none transition-all focus:border-[var(--accent)]"
            />
          </label>
          <label className="block">
            <span className="mb-1 block text-xs text-[var(--dim)]">输出单价（元 / 百万）</span>
            <input
              type="number"
              min={0}
              step="0.01"
              value={priceOutput}
              onChange={(e) => setPriceOutput(e.target.value)}
              placeholder="如 8"
              className="h-10 w-full rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-4 text-sm outline-none transition-all focus:border-[var(--accent)]"
            />
          </label>
          <label className="block">
            <span className="mb-1 block text-xs text-[var(--dim)]">模型输出上限（可选）</span>
            <input
              type="number"
              min={0}
              value={maxOut}
              onChange={(e) => setMaxOut(e.target.value)}
              placeholder="如 4096 / 8192"
              className="h-10 w-full rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-4 text-sm outline-none transition-all focus:border-[var(--accent)]"
            />
          </label>
        </div>
        <div className="mt-3 grid grid-cols-1 items-end gap-3 sm:grid-cols-3">
          <label className="block">
            <span className="mb-1 block text-xs text-[var(--dim)]">月预算（0 = 不限）</span>
            <input
              type="number"
              min={0}
              value={budgetVal}
              onChange={(e) => setBudgetVal(e.target.value)}
              className="h-10 w-full rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-4 text-sm outline-none transition-all focus:border-[var(--accent)]"
            />
          </label>
          <label className="block">
            <span className="mb-1 block text-xs text-[var(--dim)]">单位</span>
            <select
              value={budgetUnit}
              onChange={(e) => setBudgetUnit(e.target.value as 'cny' | 'token')}
              className="h-10 w-full rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-3 text-sm outline-none focus:border-[var(--accent)]"
            >
              <option value="cny">元</option>
              <option value="token">万 token</option>
            </select>
          </label>
          <label className="flex h-10 items-center gap-2 text-xs text-[var(--dim)]">
            <input
              type="checkbox"
              checked={budgetBlock}
              onChange={(e) => setBudgetBlock(e.target.checked)}
              className="accent-[var(--accent)]"
            />
            用完即拦截生成
          </label>
        </div>
        {budget && budget.budget > 0 && (
          <p className="mt-3 text-xs text-[var(--dim)]">
            本月已用 {budget.unit === 'cny' ? `¥${budget.usedCny.toFixed(2)}` : `${(budget.usedTokens / 10000).toFixed(1)} 万 token`}
            （{Math.round(budget.ratio * 100)}%）· {budget.calls} 次调用 · {budget.truncated} 次撞顶
          </p>
        )}
        <p className="mt-2 text-[11px] text-[var(--dim)]">以上设置点「保存配置」一并生效。</p>
      </section>

      {/* 每日写作目标（v2.4：全局 config.json dailyGoal） */}
      <section
        className="animate-rise mb-6 rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-4 md:p-6"
        style={{ animationDelay: '0.12s' }}
      >
        <h3 className="mb-4 flex items-center gap-2 text-sm font-bold">
          <Icon name="stats" size={15} className="text-[var(--accent)]" /> 每日写作目标
        </h3>
        <div className="flex items-center justify-between">
          <span className="text-sm text-[var(--dim)]">
            日目标（字）—— 热力图达标档位与写作进度条按此计算，多书共享
          </span>
          <input
            type="number"
            min={0}
            value={goalDraft ?? (dailyGoal || 2000)}
            onChange={(e) => setGoalDraft(Math.max(0, Number(e.target.value) || 0))}
            onBlur={() => {
              if (goalDraft !== null) void saveDailyGoal(goalDraft)
              setGoalDraft(null)
            }}
            onKeyDown={(e) => e.key === 'Enter' && e.currentTarget.blur()}
            className="w-28 rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-3 py-2 text-sm outline-none transition-colors focus:border-[var(--accent)]"
          />
        </div>
      </section>

      {/* 本地数据 */}
      <section
        className="animate-rise mb-6 rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-4 md:p-6"
        style={{ animationDelay: '0.16s' }}
      >
        <h3 className="mb-4 flex items-center gap-2 text-sm font-bold">
          <Icon name="shelf" size={15} className="text-[var(--accent)]" /> 本地数据
        </h3>
        <div className="space-y-2.5 text-sm">
          <div className="flex items-center justify-between">
            <span className="text-[var(--dim)]">存储方式</span>
            <span>本地 JSON + Markdown 文件（原子写入，自动保留 5 份备份）</span>
          </div>
          <div className="flex items-center justify-between gap-3">
            <span className="shrink-0 text-[var(--dim)]">数据目录</span>
            <div className="flex min-w-0 items-center gap-2">
              <code className="max-w-[300px] truncate rounded-lg bg-[var(--panel2)] px-2.5 py-1 text-xs" title={dataDir}>
                {dataDir || '…'}
              </code>
              {/* Android 不支持系统目录选择器，数据目录固定在应用私有目录 */}
              {!IS_ANDROID && (
                <button
                  onClick={() => void handleChangeDataDir()}
                  disabled={dirBusy}
                  title="把当前数据复制到新的空目录并切换（旧目录保留）"
                  className="shrink-0 rounded-lg border border-[var(--border)] px-2.5 py-1 text-xs text-[var(--accent)] transition-colors hover:border-[var(--accent)] hover:bg-[var(--accent-soft)] disabled:cursor-not-allowed disabled:opacity-50"
                >
                  {dirBusy ? '切换中…' : '更改'}
                </button>
              )}
            </div>
          </div>
          {dirMsg && <p className="text-right text-xs text-[var(--dim)]">{dirMsg}</p>}
          <div className="flex items-center justify-between">
            <span className="text-[var(--dim)]">隐私承诺</span>
            <span className="text-[var(--accent)]">稿件永不上传 · 永不用于训练</span>
          </div>
        </div>
      </section>

      {/* v4.4：WebDAV 同步 */}
      <WebdavSyncPanel />

      {/* v2.6：可选功能（封面生成 / 整书归档导入） */}
      <OptionalFeaturesPanel />

      {/* v2.7：备份管理（快照清理 / 备份提醒） */}
      <BackupManagementPanel />

      {/* v2.5：开发者工具（仅 dev 构建；命令在 release 未注册，需 DEV 门控） */}
      {import.meta.env.DEV && <DevToolsPanel />}

      {/* 关于 */}
      <section
        className="animate-rise mb-16 rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-4 md:p-6"
        style={{ animationDelay: '0.24s' }}
      >
        <h3 className="mb-3 flex items-center gap-2 text-sm font-bold">
          <Icon name="settings" size={15} className="text-[var(--accent)]" /> 关于
        </h3>
        <div className="flex items-center justify-between text-sm">
          <div>
            <span className="font-semibold">小说工坊</span>
            <span className="ml-2 text-xs text-[var(--dim)]">v{appVersion} · Tauri · 备份管理 · 整书归档 · 共享世界观 · 参考书库 · 封面生成</span>
          </div>
          <span className="text-xs text-[var(--dim)]">你是导演，AI 是编剧 🎬</span>
        </div>
      </section>

      {/* v4.4.2：可用模型做成居中弹窗（复选框列表 + 搜索 + 获取），点选回填模型名 */}
      {modelPickerOpen && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4 backdrop-blur-sm"
          onClick={() => setModelPickerOpen(false)}
        >
          <div
            className="flex max-h-[80vh] w-full max-w-md flex-col overflow-hidden rounded-2xl bg-[var(--panel)] shadow-2xl animate-rise"
            onClick={(e) => e.stopPropagation()}
          >
            {/* 头部：标题 + 关闭 */}
            <div className="flex items-center justify-between px-5 pt-5">
              <h2 className="text-base font-bold">选择模型</h2>
              <button
                type="button"
                onClick={() => setModelPickerOpen(false)}
                className="flex h-7 w-7 items-center justify-center rounded-lg text-[var(--dim)] transition-colors hover:bg-[var(--border)] hover:text-[var(--text)]"
                aria-label="关闭"
              >
                ✕
              </button>
            </div>
            <p className="px-5 pb-3 pt-1 text-xs text-[var(--dim)]">
              以下是模型提供商的可用模型，勾选的即为当前使用的模型。
            </p>

            {/* 工具栏：搜索 + 取消选择 + 获取 */}
            <div className="flex items-center gap-2 px-5 pb-2">
              <input
                value={modelFilter}
                onChange={(e) => setModelFilter(e.target.value)}
                placeholder="搜索模型"
                className="h-9 min-w-0 flex-1 rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-3 text-xs outline-none transition-colors focus:border-[var(--accent)]"
              />
              <button
                type="button"
                onClick={() => {
                  setModel('')
                  setSaved(false)
                }}
                className="h-9 shrink-0 rounded-lg border border-[var(--border)] px-3 text-xs text-[var(--dim)] transition-colors hover:bg-[var(--border)]"
              >
                取消选择
              </button>
              <button
                type="button"
                onClick={() => void handleFetchModels()}
                disabled={!baseUrl.trim() || !apiKey.trim() || loadingModels}
                className="h-9 shrink-0 rounded-lg bg-[var(--accent)] px-3 text-xs font-medium text-white transition-opacity hover:opacity-90 disabled:cursor-not-allowed disabled:opacity-40"
              >
                {loadingModels ? '获取中…' : '获取可用模型'}
              </button>
            </div>

            {/* 列表：复选框 + 模型名（单选，勾选当前模型） */}
            <ul className="min-h-[120px] flex-1 overflow-auto px-2 py-1">
              {modelOptions
                .filter((m) => m.toLowerCase().includes(modelFilter.trim().toLowerCase()))
                .map((m) => {
                  const checked = m === model
                  return (
                    <li key={m}>
                      <button
                        type="button"
                        onClick={() => {
                          setModel(m)
                          setSaved(false)
                        }}
                        className={`flex w-full items-center gap-2.5 rounded-lg px-3 py-2 text-left text-sm transition-colors hover:bg-[var(--accent-soft)] ${
                          checked ? 'text-[var(--accent)]' : ''
                        }`}
                      >
                        <span
                          className={`flex h-4 w-4 shrink-0 items-center justify-center rounded-[4px] border text-[10px] leading-none transition-colors ${
                            checked
                              ? 'border-[var(--accent)] bg-[var(--accent)] text-white'
                              : 'border-[var(--border)] text-transparent'
                          }`}
                        >
                          ✓
                        </span>
                        <span className="min-w-0 break-all">{m}</span>
                      </button>
                    </li>
                  )
                })}
              {modelOptions.length === 0 && (
                <li className="px-3 py-10 text-center text-xs text-[var(--dim)]">
                  暂无模型，点右上角「获取可用模型」拉取
                </li>
              )}
            </ul>

            {/* 底部：取消 + 确定 */}
            <div className="flex items-center justify-end gap-2 border-t border-[var(--border)] px-5 py-3">
              <button
                type="button"
                onClick={() => setModelPickerOpen(false)}
                className="h-9 rounded-lg border border-[var(--border)] px-4 text-xs text-[var(--dim)] transition-colors hover:bg-[var(--border)]"
              >
                取消
              </button>
              <button
                type="button"
                onClick={() => setModelPickerOpen(false)}
                className="h-9 rounded-lg bg-[var(--accent)] px-5 text-xs font-medium text-white transition-opacity hover:opacity-90"
              >
                确定
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  )
}

/** v2.6 冲突模式 */
type ArchiveMode = 'overwrite' | 'rename' | 'cancel'

/**
 * v2.6 可选功能折叠区：封面生成 API（imageApi）+ 整书备份导入（含冲突三选一）
 * 归档导出入口在书架卡片 hover「备份」按钮；此处为导入与配置
 */
function OptionalFeaturesPanel() {
  const [open, setOpen] = useState(false)
  /* imageApi */
  const [imgOn, setImgOn] = useState(false)
  const [imgBaseUrl, setImgBaseUrl] = useState('')
  const [imgApiKey, setImgApiKey] = useState('')
  const [imgModel, setImgModel] = useState('')
  const [imgSize, setImgSize] = useState('')
  const [imgMsg, setImgMsg] = useState<string | null>(null)
  /* 归档导入 */
  const [archivePath, setArchivePath] = useState<string | null>(null)
  const [check, setCheck] = useState<ArchiveCheckResult | null>(null)
  const [newTitle, setNewTitle] = useState('')
  const [importing, setImporting] = useState(false)
  const [progress, setProgress] = useState<ArchiveProgressEvent | null>(null)
  const [archiveMsg, setArchiveMsg] = useState<string | null>(null)

  /* 载入 imageApi 配置 */
  useEffect(() => {
    if (!open) return
    void window.api
      .imageApiGet()
      .then((cfg) => {
        if (cfg) {
          setImgOn(true)
          setImgBaseUrl(cfg.baseUrl)
          setImgApiKey(cfg.apiKey)
          setImgModel(cfg.model)
          setImgSize(cfg.size ?? '')
        }
      })
      .catch(() => {})
  }, [open])

  /* 归档进度事件 */
  useEffect(() => {
    const offP = window.api.onArchiveProgress((e) => setProgress(e))
    const offD = window.api.onArchiveDone((name) => {
      setImporting(false)
      setArchiveMsg(`导入完成：${name}`)
      void useStore.getState().refreshBooks()
    })
    const offE = window.api.onArchiveError((m) => {
      setImporting(false)
      setArchiveMsg(`导入失败：${m}`)
    })
    return () => {
      offP()
      offD()
      offE()
    }
  }, [])

  const saveImageApi = async () => {
    try {
      if (!imgOn || !imgBaseUrl.trim() || !imgModel.trim()) {
        await window.api.imageApiSave(null)
        setImgMsg('已清除封面生成配置')
      } else {
        await window.api.imageApiSave({
          baseUrl: imgBaseUrl.trim(),
          apiKey: imgApiKey.trim(),
          model: imgModel.trim(),
          size: imgSize.trim() || null
        })
        setImgMsg('封面生成配置已保存')
      }
    } catch (e) {
      setImgMsg(String(e))
    }
    setTimeout(() => setImgMsg(null), 4000)
  }

  const pickArchive = async () => {
    setCheck(null)
    setArchiveMsg(null)
    const path = await window.api.pickArchiveFile()
    if (!path) return
    setArchivePath(path)
    try {
      const r = await window.api.archiveCheck(path)
      setCheck({ ...r, ok: true, manifest: r.manifest } as ArchiveCheckResult)
      if (r.manifest) setNewTitle(r.manifest.bookName)
      if (!r.bookIdExists && !r.nameConflict) {
        // 无冲突 → 直接导入
        setImporting(true)
        setProgress(null)
        await window.api.importArchive(path, 'overwrite', null)
        setCheck(null)
        setImporting(false)
        setArchiveMsg('导入完成')
        void useStore.getState().refreshBooks()
      }
    } catch (e) {
      setArchiveMsg(`预检失败：${String(e)}`)
    }
  }

  const doImport = async (mode: ArchiveMode) => {
    if (!check?.manifest || !archivePath) return
    setImporting(true)
    setProgress(null)
    try {
      const r = await window.api.importArchive(archivePath, mode, mode === 'rename' ? newTitle : null)
      if (r.ok) {
        setArchiveMsg(r.overwrote ? '导入完成（已覆盖原书，覆盖前快照已存入数据目录 backups/）' : '导入完成')
        void useStore.getState().refreshBooks()
      } else {
        setArchiveMsg(`导入失败：${r.error ?? '未知错误'}`)
      }
    } catch (e) {
      setArchiveMsg(`导入失败：${String(e)}`)
    } finally {
      setImporting(false)
      setCheck(null)
    }
  }

  return (
    <section
      className="animate-rise mb-6 rounded-2xl border border-dashed border-[var(--border)] bg-[var(--panel)] p-6"
      style={{ animationDelay: '0.2s' }}
    >
      <button onClick={() => setOpen((v) => !v)} className="flex w-full items-center justify-between">
        <h3 className="flex items-center gap-2 text-sm font-bold">
          <Icon name="spark" size={15} className="text-[var(--accent)]" /> 可选功能 · 封面生成 / 整书归档
        </h3>
        <span className="text-xs text-[var(--dim)]">{open ? '▲ 收起' : '▼ 展开'}</span>
      </button>

      {open && (
        <div className="animate-fade mt-4 space-y-5">
          {/* 封面生成 API */}
          <div>
            <label className="mb-2 flex items-center gap-2 text-xs text-[var(--dim)]">
              <input
                type="checkbox"
                checked={imgOn}
                onChange={(e) => setImgOn(e.target.checked)}
                className="accent-[var(--accent)]"
              />
              启用 AI 封面生成（OpenAI 兼容 images 端点；超时 120 秒，可在生成时取消）
            </label>
            {imgOn && (
              <div className="space-y-2.5">
                <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                  <input
                    value={imgBaseUrl}
                    onChange={(e) => setImgBaseUrl(e.target.value)}
                    placeholder="Base URL，如 https://…/v1"
                    className="h-9 rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-3 text-xs outline-none focus:border-[var(--accent)]"
                  />
                  <input
                    value={imgModel}
                    onChange={(e) => setImgModel(e.target.value)}
                    placeholder="模型名，如 dall-e-3"
                    className="h-9 rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-3 text-xs outline-none focus:border-[var(--accent)]"
                  />
                  <input
                    type="password"
                    value={imgApiKey}
                    onChange={(e) => setImgApiKey(e.target.value)}
                    placeholder="API Key"
                    className="h-9 rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-3 text-xs outline-none focus:border-[var(--accent)]"
                  />
                  <input
                    value={imgSize}
                    onChange={(e) => setImgSize(e.target.value)}
                    placeholder="尺寸（可空，如 1024x1024）"
                    className="h-9 rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-3 text-xs outline-none focus:border-[var(--accent)]"
                  />
                </div>
                <p className="text-[10px] text-[var(--dim)]">
                  生成入口在「设定库 → 封面」区域；生成结果保存为书目录下 cover.png（长边 ≤2048px）。也可直接导入本地图片。
                </p>
              </div>
            )}
            <div className="mt-2 flex items-center gap-3">
              <button
                onClick={() => void saveImageApi()}
                className="rounded-lg border border-[var(--accent)] px-3.5 py-1.5 text-xs font-semibold text-[var(--accent)] hover:bg-[var(--accent-soft)]"
              >
                保存封面配置
              </button>
              {imgMsg && <span className="text-xs text-[var(--dim)]">{imgMsg}</span>}
            </div>
          </div>

          <div className="border-t border-[var(--border)]" />

          {/* 整书归档导入 */}
          <div>
            <p className="mb-2 text-xs text-[var(--dim)]">
              导入 .nwarc 整书备份（导出入口在书架卡片右上角「备份」）。重名冲突时可选覆盖 / 另存 / 取消；覆盖前会自动快照原书。
            </p>
            <button
              onClick={() => void pickArchive()}
              disabled={importing}
              className="rounded-lg border border-[var(--accent)] px-3.5 py-1.5 text-xs font-semibold text-[var(--accent)] hover:bg-[var(--accent-soft)] disabled:opacity-40"
            >
              选择并导入 .nwarc
            </button>
            {progress && (
              <span className="ml-3 text-xs text-[var(--dim)]">
                {progress.phase} {progress.current}/{progress.total}
              </span>
            )}
            {/* 冲突三选一 */}
            {check?.manifest && (check.bookIdExists || check.nameConflict) && (
              <div className="animate-rise mt-3 rounded-xl border border-[var(--border)] bg-[var(--panel2)] p-3.5">
                <p className="text-xs">
                  备份《{check.manifest.bookName}》与当前书库冲突：
                  {check.bookIdExists ? '同 ID 书已存在' : ''}
                  {check.bookIdExists && check.nameConflict ? '，且' : ''}
                  {check.nameConflict ? '有重名书' : ''}。请选择处理方式：
                </p>
                <div className="mt-2.5 flex flex-wrap items-center gap-2">
                  <button
                    onClick={() => void doImport('overwrite')}
                    disabled={importing}
                    className="btn-grad rounded-lg px-3.5 py-1.5 text-xs font-semibold text-white disabled:opacity-40"
                  >
                    覆盖原书（先快照）
                  </button>
                  <input
                    value={newTitle}
                    onChange={(e) => setNewTitle(e.target.value)}
                    placeholder="另存为新书名"
                    className="h-8 w-40 rounded-lg border border-[var(--border)] bg-[var(--panel)] px-2.5 text-xs outline-none focus:border-[var(--accent)]"
                  />
                  <button
                    onClick={() => void doImport('rename')}
                    disabled={importing || !newTitle.trim()}
                    className="rounded-lg border border-[var(--border)] px-3.5 py-1.5 text-xs hover:border-[var(--accent)] disabled:opacity-40"
                  >
                    另存
                  </button>
                  <button
                    onClick={() => setCheck(null)}
                    className="rounded-lg px-3 py-1.5 text-xs text-[var(--dim)] hover:text-[var(--text)]"
                  >
                    取消
                  </button>
                </div>
              </div>
            )}
            {archiveMsg && <p className="mt-2.5 text-xs text-[var(--dim)]">{archiveMsg}</p>}
          </div>
        </div>
      )}
    </section>
  )
}

/** v2.7 备份管理折叠区：导入导出快照清理 + 备份提醒设置 */
function BackupManagementPanel() {
  const [open, setOpen] = useState(false)
  const [snaps, setSnaps] = useState<SnapshotInfo[]>([])
  const [cleanupDays, setCleanupDays] = useState<number | null>(7)
  const [reminderOn, setReminderOn] = useState(true)
  const [reminderDays, setReminderDays] = useState(7)
  /* v2.10：自动归档 */
  const [autoDays, setAutoDays] = useState(7)
  const [autoKeep, setAutoKeep] = useState(8)
  const [lastAuto, setLastAuto] = useState<string | null>(null)
  const [archiving, setArchiving] = useState(false)
  const [msg, setMsg] = useState<string | null>(null)

  const load = () => {
    void window.api
      .backupSettingsGet()
      .then((s) => {
        setCleanupDays(s.snapshotCleanupDays)
        setReminderOn(s.archiveReminderEnabled)
        setReminderDays(s.archiveReminderDays)
        setAutoDays(s.autoArchiveDays)
        setAutoKeep(s.autoArchiveKeep)
        setLastAuto(s.lastAutoArchiveAt)
      })
      .catch(() => {})
    void window.api
      .backupSnapshotList()
      .then(setSnaps)
      .catch(() => {})
  }

  useEffect(() => {
    if (open) load()
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open])

  const save = async () => {
    try {
      await window.api.backupSettingsSave({
        snapshotCleanupDays: cleanupDays,
        archiveReminderEnabled: reminderOn,
        archiveReminderDays: Math.max(1, Math.round(reminderDays) || 1),
        autoArchiveDays: Math.max(0, Math.round(autoDays) || 0),
        autoArchiveKeep: Math.max(0, Math.round(autoKeep) || 0)
      })
      void useStore.getState().loadBackupSettings()
      setMsg('备份设置已保存')
    } catch (e) {
      setMsg(String(e))
    }
    setTimeout(() => setMsg(null), 4000)
  }

  /** v2.10：立即手动归档 */
  const archiveNow = async () => {
    setArchiving(true)
    try {
      const list = await window.api.autoArchiveNow()
      setLastAuto(new Date().toISOString())
      setMsg(list.length ? `已归档 ${list.length} 本书到 backups/auto/` : '没有可归档的书籍')
    } catch (e) {
      setMsg(`归档失败：${String(e)}`)
    }
    setArchiving(false)
    setTimeout(() => setMsg(null), 6000)
  }

  const del = async (name: string) => {
    try {
      await window.api.backupSnapshotDelete(name)
      setSnaps((s) => s.filter((x) => x.name !== name))
    } catch (e) {
      setMsg(String(e))
      setTimeout(() => setMsg(null), 4000)
    }
  }

  const fmtSize = (n: number) => (n >= 1024 * 1024 ? `${(n / 1024 / 1024).toFixed(1)} MB` : `${(n / 1024).toFixed(0)} KB`)

  return (
    <section
      className="animate-rise mb-6 rounded-2xl border border-dashed border-[var(--border)] bg-[var(--panel)] p-6"
      style={{ animationDelay: '0.2s' }}
    >
      <button onClick={() => setOpen((v) => !v)} className="flex w-full items-center justify-between">
        <h3 className="flex items-center gap-2 text-sm font-bold">
          <Icon name="shelf" size={15} className="text-[var(--accent)]" /> 备份管理 · 快照清理 / 备份提醒
        </h3>
        <span className="text-xs text-[var(--dim)]">{open ? '▲ 收起' : '▼ 展开'}</span>
      </button>

      {open && (
        <div className="animate-fade mt-4 space-y-4">
          <div className="flex flex-wrap items-center gap-4">
            <label className="flex items-center gap-2 text-xs text-[var(--dim)]">
              过期快照自动清理
              <select
                value={cleanupDays === null ? 'never' : String(cleanupDays)}
                onChange={(e) => setCleanupDays(e.target.value === 'never' ? null : Number(e.target.value))}
                className="h-8 rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-2 text-xs outline-none focus:border-[var(--accent)]"
              >
                <option value="7">7 天前</option>
                <option value="30">30 天前</option>
                <option value="never">永不清理</option>
              </select>
            </label>
            <label className="flex items-center gap-2 text-xs text-[var(--dim)]">
              <input
                type="checkbox"
                checked={reminderOn}
                onChange={(e) => setReminderOn(e.target.checked)}
                className="accent-[var(--accent)]"
              />
              备份提醒（超过
              <input
                type="number"
                min={1}
                value={reminderDays}
                onChange={(e) => setReminderDays(Math.max(1, Number(e.target.value) || 1))}
                className="h-7 w-14 rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-1.5 text-xs outline-none focus:border-[var(--accent)]"
              />
              天未备份时在侧栏提示）
            </label>
            <button
              onClick={() => void save()}
              className="rounded-lg border border-[var(--accent)] px-3.5 py-1.5 text-xs font-semibold text-[var(--accent)] hover:bg-[var(--accent-soft)]"
            >
              保存设置
            </button>
            {msg && <span className="text-xs text-[var(--dim)]">{msg}</span>}
          </div>

          {/* v2.10：自动归档 */}
          <div className="mt-4 flex flex-wrap items-center gap-x-5 gap-y-2 rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-4 py-3">
            <span className="text-xs font-semibold">自动归档</span>
            <label className="flex items-center gap-2 text-xs text-[var(--dim)]">
              每
              <input
                type="number"
                min={0}
                value={autoDays}
                onChange={(e) => setAutoDays(Math.max(0, Number(e.target.value) || 0))}
                className="h-7 w-14 rounded-lg border border-[var(--border)] bg-[var(--panel)] px-1.5 text-xs outline-none focus:border-[var(--accent)]"
              />
              天自动导出整书归档（0 = 关）
            </label>
            <label className="flex items-center gap-2 text-xs text-[var(--dim)]">
              每本保留
              <input
                type="number"
                min={0}
                value={autoKeep}
                onChange={(e) => setAutoKeep(Math.max(0, Number(e.target.value) || 0))}
                className="h-7 w-14 rounded-lg border border-[var(--border)] bg-[var(--panel)] px-1.5 text-xs outline-none focus:border-[var(--accent)]"
              />
              份（0 = 不限）
            </label>
            <button
              onClick={() => void archiveNow()}
              disabled={archiving}
              className="rounded-lg border border-[var(--border)] px-3 py-1 text-xs text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:opacity-40"
            >
              {archiving ? '归档中…' : '立即归档'}
            </button>
            <span className="text-[11px] text-[var(--dim)]">
              存于 backups/auto/{lastAuto ? ` · 上次 ${lastAuto.replace('T', ' ').slice(0, 16)}` : ' · 尚未归档过'}
            </span>
          </div>

          <div className="border-t border-[var(--border)]" />

          <div>
            <p className="mb-2 text-xs text-[var(--dim)]">
              导入前自动快照（覆盖导入时保底），存于数据目录 backups/。当前 {snaps.length} 个，
              共 {fmtSize(snaps.reduce((a, s) => a + s.sizeBytes, 0))}。
            </p>
            {snaps.length === 0 ? (
              <p className="text-xs text-[var(--dim)]">暂无快照。</p>
            ) : (
              <div className="max-h-56 space-y-1.5 overflow-y-auto pr-1">
                {snaps.map((s) => (
                  <div key={s.name} className="flex items-center justify-between rounded-lg bg-[var(--panel2)] px-3 py-1.5">
                    <div className="min-w-0">
                      <p className="truncate text-xs" title={s.name}>{s.name}</p>
                      <p className="text-[10px] text-[var(--dim)]">
                        {s.createdAt} · {fmtSize(s.sizeBytes)}
                      </p>
                    </div>
                    <button
                      onClick={() => void del(s.name)}
                      className="ml-3 shrink-0 rounded-lg px-2.5 py-1 text-xs text-red-500 hover:bg-red-400/10"
                    >
                      删除
                    </button>
                  </div>
                ))}
              </div>
            )}
          </div>
        </div>
      )}
    </section>
  )
}

/** 性能实测指标行 */function PerfRow({ label, value, hint }: { label: string; value: number; hint: string }) {  // 阈值：打开/切换 <200ms、搜索冷 <300ms 视为达标
  const ok = value < (hint.includes('冷') || hint.includes('搜索') ? 300 : 200)
  return (
    <div className="flex items-center justify-between border-b border-[var(--border)] py-1.5 last:border-0">
      <span className="text-xs text-[var(--dim)]">{label}</span>
      <span className={`text-sm font-semibold tabular-nums ${ok ? 'text-emerald-500' : 'text-amber-500'}`}>
        {value.toFixed(1)} ms {ok ? '✓' : '⚠'}
      </span>
    </div>
  )
}

/** v2.5 开发者工具：生成 100 章测试书 + 跑性能实测（debug 构建专用） */
function DevToolsPanel() {
  const [open, setOpen] = useState(false)
  const [generating, setGenerating] = useState(false)
  const [measuring, setMeasuring] = useState(false)
  const [genMsg, setGenMsg] = useState<string | null>(null)
  const [perf, setPerf] = useState<PerfResult | null>(null)
  const [err, setErr] = useState<string | null>(null)

  const generate = async () => {
    setGenerating(true)
    setErr(null)
    setGenMsg(null)
    try {
      const story = await window.api.generatePerfBook()
      setGenMsg(`已生成《${story.title}》：${story.volumes.flatMap((v) => v.chapters).length} 章`)
      await useStore.getState().refreshBooks()
    } catch (e) {
      setErr(String(e))
    } finally {
      setGenerating(false)
    }
  }

  const measure = async () => {
    setMeasuring(true)
    setErr(null)
    try {
      const res = await window.api.measurePerfOps('perf-test-book')
      setPerf(res)
    } catch (e) {
      setErr(String(e))
    } finally {
      setMeasuring(false)
    }
  }

  return (
    <section
      className="animate-rise mb-6 rounded-2xl border border-dashed border-[var(--accent)] bg-[var(--panel)] p-6"
      style={{ animationDelay: '0.2s' }}
    >
      <button onClick={() => setOpen((v) => !v)} className="flex w-full items-center justify-between">
        <h3 className="flex items-center gap-2 text-sm font-bold">
          <Icon name="stats" size={15} className="text-[var(--accent)]" /> 开发者工具 · 性能实测
          <span className="rounded-full bg-[var(--accent-soft)] px-2 py-0.5 text-[10px] text-[var(--accent)]">DEV</span>
        </h3>
        <span className="text-xs text-[var(--dim)]">{open ? '▲ 收起' : '▼ 展开'}</span>
      </button>

      {open && (
        <div className="animate-fade mt-4 space-y-4">
          <p className="text-xs leading-relaxed text-[var(--dim)]">
            程序化生成 100 章 × 5000 字测试书（走真实存储路径，不走 LLM），再实测打开 / 搜索 / 切换章节耗时，
            用于验证虚拟滚动是否必要。release 构建不注册这些命令。
          </p>
          <div className="flex flex-wrap items-center gap-3">
            <button
              onClick={() => void generate()}
              disabled={generating || measuring}
              className="rounded-lg border border-[var(--accent)] px-4 py-2 text-xs font-semibold text-[var(--accent)] transition-colors hover:bg-[var(--accent-soft)] disabled:opacity-40"
            >
              {generating ? '生成中…' : '① 生成 100 章测试书'}
            </button>
            <button
              onClick={() => void measure()}
              disabled={generating || measuring}
              className="btn-grad rounded-lg px-4 py-2 text-xs font-semibold text-white disabled:opacity-40"
            >
              {measuring ? '实测中…' : '② 跑性能实测'}
            </button>
            {genMsg && <span className="text-xs text-emerald-500">{genMsg}</span>}
          </div>
          {err && <p className="rounded-lg bg-red-400/10 px-3 py-2 text-xs text-red-500">{err}</p>}
          {perf && (
            <div className="animate-rise rounded-xl border border-[var(--border)] bg-[var(--panel2)] p-3.5">
              <p className="mb-1.5 text-xs font-semibold">
                实测结果（{perf.chapterCount} 章 · {new Date(perf.ranAt).toLocaleString('zh-CN')}）
              </p>
              <PerfRow label="打开书籍（load_story）" value={perf.openMs} hint="打开" />
              <PerfRow label="搜索（进程内缓存）" value={perf.searchMs} hint="搜索" />
              <PerfRow label="搜索冷读（直读磁盘）" value={perf.searchColdMs} hint="搜索冷" />
              <PerfRow label="切换章节（读盘）" value={perf.switchMs} hint="切换" />
              <p className="mt-2 text-[10px] leading-relaxed text-[var(--dim)]">
                阈值：打开 / 切换 &lt; 200ms，搜索冷 &lt; 300ms。达标后虚拟滚动接入降为可选优化。
              </p>
            </div>
          )}
        </div>
      )}
    </section>
  )
}

/** v4.4：WebDAV 同步面板——坚果云 / Nextcloud / Alist 等，无需自建服务器 */
function WebdavSyncPanel() {
  const showToast = useStore((s) => s.showToast)
  const refreshBooks = useStore((s) => s.refreshBooks)
  const [url, setUrl] = useState('')
  const [username, setUsername] = useState('')
  const [password, setPassword] = useState('')
  const [enabled, setEnabled] = useState(false)
  const [lastSyncAt, setLastSyncAt] = useState<string | null>(null)
  const [busy, setBusy] = useState<'save' | 'test' | 'sync' | null>(null)
  const [msg, setMsg] = useState<string | null>(null)
  const [progress, setProgress] = useState<string | null>(null)

  useEffect(() => {
    void window.api
      .webdavConfigGet()
      .then((c) => {
        setUrl(c.url || '')
        setUsername(c.username || '')
        setPassword(c.password || '')
        setEnabled(!!c.enabled)
        setLastSyncAt(c.lastSyncAt ?? null)
      })
      .catch(() => {})
  }, [])

  useEffect(
    () =>
      window.api.onWebdavProgress((e) => {
        setProgress(e.total > 0 ? `${e.message}（${e.current}/${e.total}）` : e.message)
      }),
    []
  )

  const errText = (e: unknown) => (typeof e === 'string' ? e : e instanceof Error ? e.message : String(e))
  const formOk = url.trim().startsWith('http')

  const handleSave = async () => {
    if (busy) return
    setBusy('save')
    setMsg(null)
    try {
      const saved = await window.api.webdavConfigSave({
        url: url.trim(),
        username: username.trim(),
        password,
        enabled,
        lastSyncAt
      })
      setUrl(saved.url)
      setLastSyncAt(saved.lastSyncAt ?? null)
      setMsg('同步设置已保存')
    } catch (e) {
      setMsg(`❌ 保存失败：${errText(e)}`)
    } finally {
      setBusy(null)
    }
  }

  const handleTest = async () => {
    if (!formOk || busy) return
    setBusy('test')
    setMsg(null)
    try {
      const r = await window.api.webdavTest(url.trim(), username.trim(), password)
      setMsg(`✅ ${r}`)
    } catch (e) {
      setMsg(`❌ ${errText(e)}`)
    } finally {
      setBusy(null)
    }
  }

  const handleSync = async () => {
    if (!formOk || busy) return
    const st = useStore.getState()
    if (st.aiRunning || st.genState.running) {
      showToast('请先等待当前 AI 任务结束')
      return
    }
    if (
      st.story &&
      !window.confirm(
        '同步会用服务器较新的版本覆盖本地同名书（覆盖前自动快照）。\n建议先保存并关闭当前书籍。现在关闭并同步吗？'
      )
    ) {
      return
    }
    setBusy('sync')
    setMsg(null)
    setProgress('准备同步…')
    try {
      if (useStore.getState().story) await useStore.getState().closeBook({ skipAutoSync: true })
      const r = await window.api.webdavSync()
      await refreshBooks()
      if (r.lastSyncAt) setLastSyncAt(r.lastSyncAt)
      const text = `上传 ${r.uploaded} · 下载 ${r.downloaded} · 冲突 ${r.conflicts} · 跳过 ${r.skipped}${
        r.errors.length ? ` · 失败 ${r.errors.length}` : ''
      }`
      setMsg(`${r.errors.length ? '⚠️' : '✅'} ${text}`)
      setProgress(r.errors.length ? r.errors.join('\n') : '同步完成')
      showToast(`WebDAV 同步完成：${text}`)
    } catch (e) {
      setMsg(`❌ 同步失败：${errText(e)}`)
    } finally {
      setBusy(null)
    }
  }

  return (
    <section
      className="animate-rise mb-6 rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-4 md:p-6"
      style={{ animationDelay: '0.18s' }}
    >
      <h3 className="mb-2 flex items-center gap-2 text-sm font-bold">
        <Icon name="web" size={15} className="text-[var(--accent)]" /> 数据同步 · WebDAV
      </h3>
      <p className="mb-4 text-xs leading-relaxed text-[var(--dim)]">
        支持坚果云、Nextcloud、Alist 等 WebDAV 服务，PC 与安卓填同一地址即可同步。
        每本书以整书归档上传，共享世界观库与参考书/文风库按条目同步；两端都改过时保留「同步冲突副本」，不会静默丢稿。
        保存后静置 30 秒会自动上传本地较新的内容；完整双向同步在启动、关书或退出时执行。
      </p>

      <div className="space-y-3">
        <label className="block">
          <span className="mb-1 block text-xs text-[var(--dim)]">WebDAV 地址</span>
          <input
            value={url}
            onChange={(e) => setUrl(e.target.value)}
            placeholder="https://dav.jianguoyun.com/dav/小说工坊"
            className="h-10 w-full rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-4 text-xs outline-none transition-all focus:border-[var(--accent)]"
          />
        </label>
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <label className="block">
            <span className="mb-1 block text-xs text-[var(--dim)]">用户名</span>
            <input
              value={username}
              onChange={(e) => setUsername(e.target.value)}
              placeholder="坚果云填登录邮箱"
              className="h-10 w-full rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-4 text-sm outline-none transition-all focus:border-[var(--accent)]"
            />
          </label>
          <label className="block">
            <span className="mb-1 block text-xs text-[var(--dim)]">密码 / 应用密码</span>
            <input
              type="password"
              value={password}
              onChange={(e) => setPassword(e.target.value)}
              placeholder="坚果云需在「安全选项」创建应用密码"
              className="h-10 w-full rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-4 text-sm outline-none transition-all focus:border-[var(--accent)]"
            />
          </label>
        </div>

        <label className="flex items-center gap-2 text-xs text-[var(--dim)]">
          <input
            type="checkbox"
            checked={enabled}
            onChange={(e) => setEnabled(e.target.checked)}
            className="accent-[var(--accent)]"
          />
          自动同步：保存后静置 30 秒、启动时（每 6 小时最多一次）、关闭书籍和退出应用时
        </label>

        <div className="flex flex-wrap items-center gap-2">
          <button
            onClick={() => void handleSave()}
            disabled={busy !== null}
            className="btn-grad h-9 rounded-xl px-4 text-sm font-semibold text-white disabled:opacity-40"
          >
            {busy === 'save' ? '保存中…' : '保存设置'}
          </button>
          <button
            onClick={() => void handleTest()}
            disabled={!formOk || busy !== null}
            className="h-9 rounded-xl border border-[var(--border)] px-4 text-sm transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:cursor-not-allowed disabled:opacity-40"
          >
            {busy === 'test' ? '测试中…' : '测试连接'}
          </button>
          <button
            onClick={() => void handleSync()}
            disabled={!formOk || busy !== null}
            className="h-9 rounded-xl border border-[var(--accent)]/40 bg-[var(--accent-soft)] px-4 text-sm font-semibold text-[var(--accent)] transition-opacity hover:opacity-80 disabled:cursor-not-allowed disabled:opacity-40"
          >
            {busy === 'sync' ? '同步中…' : '立即同步'}
          </button>
          {lastSyncAt && (
            <span className="text-[11px] text-[var(--dim)]">
              上次同步 {new Date(lastSyncAt).toLocaleString('zh-CN')}
            </span>
          )}
        </div>

        {msg && (
          <p
            className={`break-all text-xs leading-relaxed ${
              msg.startsWith('❌') ? 'text-red-500' : msg.startsWith('⚠️') ? 'text-amber-500' : 'text-emerald-500'
            }`}
          >
            {msg}
          </p>
        )}
        {progress && <p className="whitespace-pre-wrap break-all text-[11px] text-[var(--dim)]">{progress}</p>}
      </div>
    </section>
  )
}
