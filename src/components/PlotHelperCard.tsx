import { useState } from 'react'
import { EMPTY_BIBLE, useStore } from '../store'
import { Icon } from './Common'

/**
 * v4.3：卡文助手。
 * 在当前章开写前，根据故事圣经 / 本章章纲 / 上一章摘要 / 已写正文 / 人物状态，
 * 给出 3 个差异明显的剧情走向；选中后可直接让 AI 按该方向续写。
 */

interface PlotOption {
  title: string
  summary: string
  direction: string
}

export default function PlotHelperCard() {
  const story = useStore((s) => s.story)
  const chapterId = useStore((s) => s.chapterId)
  const content = useStore((s) => s.content)
  const config = useStore((s) => s.config)
  const aiRunning = useStore((s) => s.aiRunning)
  const runAi = useStore((s) => s.runAi)

  const [open, setOpen] = useState(false)
  const [loading, setLoading] = useState(false)
  const [options, setOptions] = useState<PlotOption[]>([])
  const [error, setError] = useState<string | null>(null)

  if (!story || !config?.apiKey) return null

  const flat = story.volumes.flatMap((v) => v.chapters.map((c) => ({ c, v })))
  const idx = flat.findIndex((x) => x.c.id === chapterId)
  const current = idx >= 0 ? flat[idx] : null
  const prev = idx > 0 ? flat[idx - 1] : null
  const outlineItem = story.outline.find((o) => o.chapterId === chapterId)
  const chapterLabel = outlineItem?.title || current?.c.title || '当前章'

  /** 组织上下文：只取与「接下来怎么写」直接相关的信息，避免 prompt 过长 */
  const buildUserPrompt = (): string => {
    const parts: string[] = [`书名《${story.title}》`]
    const b = story.bible ?? EMPTY_BIBLE
    if (b.logline.trim()) parts.push(`一句话卖点：${b.logline.trim()}`)
    if (b.theme.trim()) parts.push(`主题：${b.theme.trim()}`)
    if (b.mainConflict.trim()) parts.push(`核心冲突：${b.mainConflict.trim()}`)
    if (current) {
      const volOutline = (current.v.outline ?? '').trim()
      const vol = volOutline ? `（本卷大纲：${volOutline}）` : ''
      parts.push(`当前卷：${current.v.title}${vol}`)
    }
    if (outlineItem) {
      parts.push(
        outlineItem.summary.trim()
          ? `当前章纲（${outlineItem.title}）：${outlineItem.summary.trim()}`
          : `当前章：${outlineItem.title}`
      )
    } else {
      parts.push(`当前章：${chapterLabel}`)
    }
    if (prev?.c.summary?.trim()) parts.push(`上一章摘要：${prev.c.summary.trim()}`)
    const tail = content.trim().slice(-1200)
    if (tail) parts.push(`当前章已写正文（末尾）：\n${tail}`)
    const chars = (story.characterStates ?? [])
      .slice(0, 8)
      .map((c) => `${c.name}（${c.location || '位置未知'}${c.emotion ? `｜${c.emotion}` : ''}）`)
    if (chars.length) parts.push(`主要人物现状：${chars.join('；')}`)
    return parts.join('\n\n')
  }

  const request = async () => {
    if (!config || loading) return
    setLoading(true)
    setError(null)
    try {
      const res = await window.api.aiGenerate({
        config,
        system:
          '你是中文小说的策划编辑，擅长帮作者突破卡文。' +
          '请根据现有故事信息，给出 3 个接下来可以写、且彼此差异明显的剧情走向。' +
          '只输出一个 JSON 数组，禁止输出任何其他文字或代码块标记：' +
          '[{"title":"走向名（8字内）","summary":"这个方向会发生什么（60字内）","direction":"给续写者的具体指令（40字内，用祈使句）"}]。' +
          '三个方向分别偏向：稳健推进、冲突升级、意外转折。',
        user: `${buildUserPrompt()}\n\n请给出 3 个接下来可以写的剧情走向。`,
        maxTokens: 900
      })
      if (!res.ok || !res.text) {
        setError(res.error ?? '生成失败，请重试')
        return
      }
      const m = res.text.match(/\[[\s\S]*\]/)
      if (!m) {
        setError('AI 返回格式异常，请重试')
        return
      }
      const parsed = JSON.parse(m[0]) as Partial<PlotOption>[]
      const list = parsed
        .filter((x) => x && typeof x.title === 'string')
        .slice(0, 3)
        .map((x) => ({
          title: String(x.title ?? '').slice(0, 20),
          summary: String(x.summary ?? ''),
          direction: String(x.direction ?? '')
        }))
      if (!list.length) {
        setError('没有拿到可用走向，请重试')
        return
      }
      setOptions(list)
    } catch (e) {
      setError(String(e))
    } finally {
      setLoading(false)
    }
  }

  const openHelper = () => {
    setOpen(true)
    if (!options.length && !loading) void request()
  }

  /** 按选定方向续写：把光标放到本章末尾，再带上方向指令续写 */
  const writeWith = (o: PlotOption) => {
    if (aiRunning) return
    useStore.getState().setCursor(content.length)
    void runAi('continue', `${o.title}：${o.direction || o.summary}`)
  }

  if (!open) {
    return (
      <button
        onClick={openHelper}
        className="animate-rise mb-4 flex w-full items-center gap-2.5 rounded-xl border border-dashed border-[var(--accent)]/50 bg-[var(--accent-soft)] px-3.5 py-2.5 text-left transition-all duration-300 hover:border-[var(--accent)]"
      >
        <span className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-[var(--accent)] text-white">
          <Icon name="spark" size={13} />
        </span>
        <span className="min-w-0 flex-1">
          <span className="block text-xs font-semibold text-[var(--accent)]">卡文了？</span>
          <span className="mt-0.5 block text-[10px] text-[var(--dim)]">
            让 AI 给 3 个接下来可以写的情节方向
          </span>
        </span>
        <span className="text-xs text-[var(--accent)]">→</span>
      </button>
    )
  }

  return (
    <div className="animate-scale mb-4 rounded-xl border border-[var(--accent)]/40 bg-[var(--panel2)] p-3">
      <div className="flex items-center justify-between gap-2">
        <span className="flex items-center gap-1.5 text-[11px] font-semibold text-[var(--accent)]">
          <Icon name="spark" size={12} /> 卡文助手 · {chapterLabel}
        </span>
        <button
          onClick={() => setOpen(false)}
          className="rounded px-1 text-[11px] text-[var(--dim)] hover:text-[var(--text)]"
          title="收起"
        >
          收起
        </button>
      </div>

      {loading && (
        <div className="mt-2 space-y-2">
          {[0, 1, 2].map((i) => (
            <div key={i} className="h-12 animate-pulse rounded-lg bg-[var(--panel)]" />
          ))}
          <p className="text-[10px] text-[var(--dim)]">正在结合前情与人物状态想方向…</p>
        </div>
      )}

      {!loading && error && (
        <div className="mt-2 rounded-lg bg-[var(--panel)] px-3 py-2">
          <p className="text-[11px] text-red-500">{error}</p>
          <button
            onClick={() => void request()}
            className="mt-1.5 text-[11px] font-semibold text-[var(--accent)] hover:underline"
          >
            重试
          </button>
        </div>
      )}

      {!loading && !error && options.length > 0 && (
        <div className="mt-2 space-y-2">
          {options.map((o, i) => (
            <div key={`${o.title}-${i}`} className="rounded-lg border border-[var(--border)] bg-[var(--panel)] px-3 py-2">
              <p className="text-[11px] font-semibold text-[var(--text)]">
                {i + 1}. {o.title}
              </p>
              <p className="mt-0.5 text-[10px] leading-relaxed text-[var(--dim)]">{o.summary}</p>
              <button
                onClick={() => writeWith(o)}
                disabled={aiRunning}
                className="mt-1.5 rounded-md border border-[var(--accent)]/50 px-2 py-1 text-[10px] font-semibold text-[var(--accent)] transition-colors hover:bg-[var(--accent-soft)] disabled:opacity-40"
              >
                按这个方向续写
              </button>
            </div>
          ))}
          <button
            onClick={() => void request()}
            disabled={loading}
            className="w-full rounded-lg border border-[var(--border)] py-1.5 text-[10px] text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)]"
          >
            换一批
          </button>
        </div>
      )}
    </div>
  )
}
