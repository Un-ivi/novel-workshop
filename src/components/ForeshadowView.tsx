import { useMemo, useState } from 'react'
import { useStore } from '../store'
import { Icon, ViewHeader } from './Common'
import type { ForeshadowItem, ForeshadowStatus } from '../shared/types'

/* ---------- 状态徽章 ---------- */
const STATUS_META: Record<ForeshadowStatus, { label: string; cls: string; icon: string }> = {
  pendingConfirm: { label: '待确认入账', cls: 'bg-amber-400/10 text-amber-500', icon: '⏳' },
  planted: { label: '已埋设', cls: 'bg-[var(--accent-soft)] text-[var(--accent)]', icon: '🌱' },
  due: { label: '超期未回收', cls: 'bg-red-400/10 text-red-500', icon: '⚠️' },
  resolved: { label: '已回收', cls: 'bg-emerald-400/10 text-emerald-500', icon: '✅' }
}

function StatusBadge({ status }: { status: ForeshadowStatus }) {
  const m = STATUS_META[status]
  return (
    <span className={`flex shrink-0 items-center gap-1 rounded-full px-2 py-0.5 text-[10px] font-medium ${m.cls}`}>
      <span>{m.icon}</span>
      {m.label}
    </span>
  )
}

/* ---------- 新增/编辑表单 ---------- */
function ForeshadowForm({ draft, onDone }: { draft: ForeshadowItem | null; onDone: () => void }) {
  const upsertForeshadow = useStore((s) => s.upsertForeshadow)
  const story = useStore((s) => s.story)
  const chapterOrder = useStore(
    (s) =>
      s.story?.volumes.flatMap((v) => v.chapters).findIndex((c) => c.id === s.chapterId) ?? -1
  )
  const chapters = story?.volumes.flatMap((v) => v.chapters) ?? []
  const currentOrder = chapterOrder >= 0 ? chapterOrder + 1 : 0
  // v4.2：埋设章以 id 为准；新条目默认落在当前章，避免指向尚未创建的“下一章”
  const plantIndex = draft?.plantChapterId
    ? chapters.findIndex((c) => c.id === draft.plantChapterId) + 1
    : draft
      ? draft.plantChapter
      : (currentOrder || 1)
  const plantId = chapters[plantIndex - 1]?.id ?? draft?.plantChapterId ?? ''
  const [title, setTitle] = useState(draft?.title ?? '')
  const [desc, setDesc] = useState(draft?.desc ?? '')
  const [keywords, setKeywords] = useState(draft?.keywords.join('、') ?? '')
  const [dueChapter, setDueChapter] = useState(String(draft?.dueChapter ?? (chapterOrder > 0 ? chapterOrder + 10 : 10)))

  const save = async () => {
    if (!title.trim()) return
    await upsertForeshadow({
      id: draft?.id ?? crypto.randomUUID(),
      title: title.trim(),
      desc: desc.trim(),
      keywords: keywords.split(/[、,，\s]+/).filter(Boolean),
      plantChapter: plantId ? chapters.findIndex((c) => c.id === plantId) + 1 : 0,
      plantChapterId: plantId || undefined,
      status: draft?.status ?? 'planted',
      dueChapter: Number(dueChapter) > 0 ? Number(dueChapter) : undefined,
      resolvedChapter: draft?.resolvedChapter,
      resolvedChapterId: draft?.resolvedChapterId,
      auto: draft?.auto ?? false
    })
    onDone()
  }

  return (
    <div className="animate-fade mt-3 space-y-2.5 rounded-xl border border-[var(--accent)] bg-[var(--accent-soft)] p-4">
      <div className="grid grid-cols-[1fr_130px] gap-2.5">
        <input
          value={title}
          onChange={(e) => setTitle(e.target.value)}
          placeholder="伏笔名（如：祖母留下的铜钥匙）"
          className="h-9 rounded-lg border border-[var(--border)] bg-[var(--panel)] px-3 text-sm outline-none focus:border-[var(--accent)]"
        />
        <input
          type="number"
          value={dueChapter}
          onChange={(e) => setDueChapter(e.target.value)}
          placeholder="期望回收章"
          title="期望回收章（全书序号），超期会告警"
          className="h-9 rounded-lg border border-[var(--border)] bg-[var(--panel)] px-3 text-sm outline-none focus:border-[var(--accent)]"
        />
      </div>
      <textarea
        value={desc}
        onChange={(e) => setDesc(e.target.value)}
        rows={2}
        placeholder="埋设内容描述（50 字内）"
        className="w-full resize-y rounded-lg border border-[var(--border)] bg-[var(--panel)] px-3 py-2 text-sm outline-none focus:border-[var(--accent)]"
      />
      <input
        value={keywords}
        onChange={(e) => setKeywords(e.target.value)}
        placeholder="触发关键词（顿号分隔，如：铜钥匙、祖母、地窖）"
        className="h-9 w-full rounded-lg border border-[var(--border)] bg-[var(--panel)] px-3 text-sm outline-none focus:border-[var(--accent)]"
      />
      <div className="flex justify-end gap-2">
        <button onClick={onDone} className="rounded-lg px-4 py-2 text-xs text-[var(--dim)] hover:text-[var(--text)]">
          取消
        </button>
        <button onClick={() => void save()} disabled={!title.trim()} className="btn-grad rounded-lg px-4 py-2 text-xs font-semibold text-white disabled:opacity-40">
          {story ? (draft ? '保存修改' : '登记伏笔') : '登记伏笔'}
        </button>
      </div>
    </div>
  )
}

/* ---------- 主视图 ---------- */
export default function ForeshadowView() {
  const story = useStore((s) => s.story)
  const chapterId = useStore((s) => s.chapterId)
  const content = useStore((s) => s.content)
  const fsScanning = useStore((s) => s.fsScanning)
  const setView = useStore((s) => s.setView)
  const selectChapter = useStore((s) => s.selectChapter)
  const confirmForeshadow = useStore((s) => s.confirmForeshadow)
  const resolveForeshadow = useStore((s) => s.resolveForeshadow)
  const reopenForeshadow = useStore((s) => s.reopenForeshadow)
  const deleteForeshadow = useStore((s) => s.deleteForeshadow)
  const confirmAllForeshadows = useStore((s) => s.confirmAllForeshadows)
  const aiScanForeshadows = useStore((s) => s.aiScanForeshadows)

  const [filter, setFilter] = useState<'all' | ForeshadowStatus>('all')
  const [showForm, setShowForm] = useState(false)
  const [editItem, setEditItem] = useState<ForeshadowItem | null>(null)
  const [scanMsg, setScanMsg] = useState<string | null>(null)

  const items = story?.foreshadows ?? []
  const filtered = useMemo(() => {
    const list = filter === 'all' ? items : items.filter((f) => f.status === filter)
    // 失效埋设章（序号 0）排到最后，其余按全书序号升序
    return [...list].sort((a, b) => {
      const aMissing = a.plantChapter <= 0 ? 1 : 0
      const bMissing = b.plantChapter <= 0 ? 1 : 0
      return aMissing - bMissing || a.plantChapter - b.plantChapter
    })
  }, [items, filter])

  const counts = useMemo(() => {
    const c: Record<string, number> = { all: items.length }
    for (const f of items) c[f.status] = (c[f.status] ?? 0) + 1
    return c
  }, [items])

  const pending = items.filter((f) => f.status === 'pendingConfirm').length
  const overdue = items.filter((f) => f.status === 'due').length
  const chapters = story?.volumes.flatMap((v) => v.chapters) ?? []

  /** v4.2：按 id 定位埋设章（旧数据回落全书序号） */
  const jumpTo = (f: ForeshadowItem) => {
    const id = f.plantChapterId || chapters[f.plantChapter - 1]?.id
    if (!id) return
    void selectChapter(id)
    setView('write')
  }

  if (!story) {
    return (
      <div className="mx-auto max-w-5xl px-4 py-6 md:px-10 md:py-8">
        <ViewHeader title="伏笔登记表" desc="埋下的每一条线，都该有回收的那一天" />
        <div className="animate-scale rounded-2xl border border-dashed border-[var(--border)] bg-[var(--panel)] p-12 text-center">
          <p className="text-4xl">🕸️</p>
          <p className="mt-4 font-semibold">先打开一本书</p>
          <button onClick={() => setView('shelf')} className="btn-grad mt-6 rounded-xl px-6 py-2.5 text-sm font-semibold text-white">
            去书架
          </button>
        </div>
      </div>
    )
  }

  const scan = async () => {
    setScanMsg(null)
    try {
      // v2.3（R1）：aiScanForeshadows 不再吞错——真实失败（未配置 Key/网络/参数）原样透出
      const n = await aiScanForeshadows()
      setScanMsg(n > 0 ? `识别到 ${n} 条新伏笔（待确认入账）` : '本章没有发现新伏笔')
    } catch (e) {
      setScanMsg(`扫描失败：${String(e)}`)
    }
    setTimeout(() => setScanMsg(null), 4000)
  }

  return (
    <div className="mx-auto max-w-5xl px-4 py-6 md:px-10 md:py-8">
      <ViewHeader title="伏笔登记表" desc={`《${story.title}》· 埋下的每一条线，都该有回收的那一天`}>
        <span className="rounded-full bg-[var(--accent-soft)] px-3 py-1 text-xs font-medium text-[var(--accent)]">
          {items.length} 条伏笔
        </span>
      </ViewHeader>

      {/* 告警条 */}
      {(pending > 0 || overdue > 0) && (
        <div className="animate-rise mb-4 flex flex-wrap items-center gap-3 rounded-2xl border border-amber-400/40 bg-amber-400/10 px-5 py-3">
          <span className="text-lg">⚠️</span>
          <span className="text-sm">
            {pending > 0 && <b>{pending} 条待确认入账</b>}
            {pending > 0 && overdue > 0 && '，'}
            {overdue > 0 && <b>{overdue} 条超期未回收</b>}
            （超期伏笔会写入后续章纲写作上下文，强制安排回收）
          </span>
          {pending > 0 && (
            <button onClick={() => void confirmAllForeshadows()} className="ml-auto rounded-lg bg-[var(--panel)] px-3 py-1.5 text-xs font-semibold text-amber-600 transition-colors hover:text-[var(--accent)]">
              全部确认入账
            </button>
          )}
        </div>
      )}

      {/* 工具条 */}
      <div className="animate-rise mb-5 flex flex-wrap items-center gap-2">
        {(['all', 'pendingConfirm', 'planted', 'due', 'resolved'] as const).map((k) => (
          <button
            key={k}
            onClick={() => setFilter(k)}
            className={`rounded-full px-3 py-1.5 text-xs font-medium transition-colors ${
              filter === k
                ? 'btn-grad text-white'
                : 'border border-[var(--border)] text-[var(--dim)] hover:border-[var(--accent)] hover:text-[var(--accent)]'
            }`}
          >
            {k === 'all' ? `全部 ${counts.all ?? 0}` : `${STATUS_META[k].label} ${counts[k] ?? 0}`}
          </button>
        ))}
        <div className="ml-auto flex items-center gap-2">
          {scanMsg && (
            <span className={`animate-fade text-xs ${scanMsg.startsWith('扫描失败') ? 'text-red-500' : 'text-[var(--accent)]'}`}>
              {scanMsg}
            </span>
          )}
          <button
            onClick={() => void scan()}
            disabled={fsScanning || !chapterId || !content.trim()}
            title={!chapterId || !content.trim() ? '先在写作页打开一章有内容的正文' : '用 AI 扫描当前章节，识别新伏笔'}
            className="rounded-lg border border-[var(--border)] px-3 py-2 text-xs font-medium text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:opacity-40"
          >
            {fsScanning ? '🔍 扫描中…' : '🔍 AI 扫描本章'}
          </button>
          <button onClick={() => { setShowForm(true); setEditItem(null) }} className="btn-grad rounded-lg px-4 py-2 text-xs font-semibold text-white">
            ＋ 手动登记
          </button>
        </div>
      </div>

      {/* 登记表 */}
      <div className="space-y-2.5">
        {filtered.map((f, i) => (
          <div
            key={f.id}
            className="animate-rise rounded-xl border border-[var(--border)] bg-[var(--panel)] p-4 transition-colors hover:border-[var(--accent)]"
            style={{ animationDelay: `${Math.min(i * 0.04, 0.4)}s` }}
          >
            <div className="flex flex-wrap items-center gap-2.5">
              <button
                onClick={() => jumpTo(f)}
                disabled={f.plantChapter <= 0 && !f.plantChapterId}
                title={f.plantChapter > 0 ? '跳到埋设章' : '埋设章已删除'}
                className="rounded-md bg-[var(--panel2)] px-2 py-0.5 text-[10px] tabular-nums text-[var(--dim)] transition-colors hover:text-[var(--accent)] disabled:opacity-40"
              >
                {f.plantChapter > 0 ? `第 ${f.plantChapter} 章埋设` : '埋设章已删除，待重新确认'}
              </button>
              <span className="font-semibold">{f.title}</span>
              <StatusBadge status={f.status} />
              {f.dueChapter != null && f.status !== 'resolved' && (
                <span className="text-[10px] text-[var(--dim)]">期望第 {f.dueChapter} 章回收</span>
              )}
              <div className="ml-auto flex shrink-0 gap-1.5 text-xs">
                {f.status === 'pendingConfirm' && (
                  <button onClick={() => void confirmForeshadow(f.id)} className="rounded-md bg-[var(--accent-soft)] px-2.5 py-1 font-medium text-[var(--accent)] hover:opacity-80">
                    ✓ 确认入账
                  </button>
                )}
                {(f.status === 'planted' || f.status === 'due') && (
                  <button onClick={() => void resolveForeshadow(f.id)} className="rounded-md bg-emerald-400/10 px-2.5 py-1 font-medium text-emerald-600 hover:opacity-80">
                    ✅ 标记回收
                  </button>
                )}
                {f.status === 'resolved' && (
                  <button onClick={() => void reopenForeshadow(f.id)} className="text-[var(--dim)] hover:text-[var(--accent)]">
                    ↺ 重新打开
                  </button>
                )}
                <button onClick={() => { setEditItem(f); setShowForm(true) }} className="px-1.5 text-[var(--dim)] hover:text-[var(--accent)]" title="编辑">✎</button>
                <button
                  onClick={() => window.confirm(`删除伏笔《${f.title}》？`) && void deleteForeshadow(f.id)}
                  className="px-1.5 text-[var(--dim)] hover:text-red-500"
                  title="删除"
                >
                  ✕
                </button>
              </div>
            </div>
            {f.desc && <p className="mt-1.5 text-sm leading-relaxed text-[var(--dim)]">{f.desc}</p>}
            {f.keywords.length > 0 && (
              <div className="mt-2 flex flex-wrap gap-1.5">
                {f.keywords.map((k) => (
                  <span key={k} className="rounded-full bg-[var(--panel2)] px-2 py-0.5 text-[10px] text-[var(--dim)]">#{k}</span>
                ))}
              </div>
            )}
          </div>
        ))}

        {filtered.length === 0 && (
          <div className="rounded-xl border border-dashed border-[var(--border)] py-10 text-center text-sm text-[var(--dim)]">
            {items.length === 0
              ? '还没有登记伏笔。流水线写完一章会自动识别新伏笔（待确认入账），也可以手动登记。'
              : '该状态下暂无伏笔。'}
          </div>
        )}

        {(showForm || editItem) && (
          <ForeshadowForm
            key={editItem?.id ?? 'new'}
            draft={editItem}
            onDone={() => {
              setShowForm(false)
              setEditItem(null)
            }}
          />
        )}

        <p className="pt-1 text-center text-[11px] text-[var(--dim)]">
          <Icon name="spark" size={11} className="mr-1 inline" />
          流水线每写完一章自动扫描伏笔 → 集中在此确认入账 → 超期自动告警并写回章纲写作上下文
        </p>
      </div>
    </div>
  )
}
