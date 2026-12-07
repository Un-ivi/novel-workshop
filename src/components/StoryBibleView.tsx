import { useEffect, useRef, useState } from 'react'
import { EMPTY_BIBLE, useStore } from '../store'
import { ViewHeader } from './Common'
import type { StoryBible } from '../shared/types'

/** 故事圣经字段（顺序即展示顺序） */
const FIELDS: { key: keyof StoryBible; label: string; hint: string; rows: number }[] = [
  { key: 'logline', label: '一句话卖点', hint: '这本书最抓人的一句话，包含主角、困境与钩子', rows: 2 },
  { key: 'theme', label: '主题内核', hint: '故事最终想表达什么（如：绝境中的人性微光）', rows: 2 },
  { key: 'tone', label: '基调与文风', hint: '整体气质与语言风格（如：温暖治愈带爽感，白描为主）', rows: 2 },
  { key: 'protagonistArc', label: '主角弧线', hint: '主角从哪来、要到哪里去、最大的一次改变', rows: 3 },
  { key: 'worldRules', label: '世界规则', hint: '不可违背的硬设定（力量体系、时代限制、社会规则）', rows: 3 },
  { key: 'mainConflict', label: '核心冲突', hint: '贯穿全书的主要矛盾，以及推动它的对手/阻力', rows: 3 },
  { key: 'taboo', label: '禁忌红线', hint: 'AI 不可触碰的内容（雷点、不能写死的人、不能崩的人设）', rows: 2 },
  { key: 'notes', label: '其他备注', hint: '灵感、参考、待定事项……', rows: 3 }
]

/** 故事圣经：一本书的定海神针，逐项可编辑并自动保存 */
export default function StoryBibleView() {
  const story = useStore((s) => s.story)
  const setView = useStore((s) => s.setView)
  const setBible = useStore((s) => s.setBible)

  const [draft, setDraft] = useState<StoryBible | null>(null)
  const [saved, setSaved] = useState(true)
  const timer = useRef<number | null>(null)

  // 切书：丢弃本地草稿，回到该书磁盘内容
  useEffect(() => {
    setDraft(null)
    setSaved(true)
  }, [story?.id])

  // 卸载：清掉未触发的防抖
  useEffect(
    () => () => {
      if (timer.current) window.clearTimeout(timer.current)
    },
    []
  )

  if (!story) {
    return (
      <div className="mx-auto max-w-5xl px-4 py-6 md:px-10 md:py-8">
        <ViewHeader title="故事圣经" desc="一本书的定海神针——写清核心，AI 才会一直朝同一个方向写" />
        <div className="animate-scale rounded-2xl border border-dashed border-[var(--border)] bg-[var(--panel)] p-12 text-center">
          <p className="text-4xl">📖</p>
          <p className="mt-4 font-semibold">先打开一本书</p>
          <p className="mt-1.5 text-sm text-[var(--dim)]">故事圣经按书保存——去「书架」打开（或创建）你的作品</p>
          <button onClick={() => setView('shelf')} className="btn-grad mt-6 rounded-xl px-6 py-2.5 text-sm font-semibold text-white">
            去书架
          </button>
        </div>
      </div>
    )
  }

  const bible = draft ?? story.bible ?? EMPTY_BIBLE

  const update = (key: keyof StoryBible, value: string) => {
    const next = { ...bible, [key]: value }
    setDraft(next)
    setSaved(false)
    if (timer.current) window.clearTimeout(timer.current)
    timer.current = window.setTimeout(() => {
      timer.current = null
      void setBible(next).then(() => setSaved(true))
    }, 600)
  }

  const flush = () => {
    if (!draft) return
    if (timer.current) {
      window.clearTimeout(timer.current)
      timer.current = null
    }
    void setBible(draft).then(() => setSaved(true))
  }

  const filled = FIELDS.filter((f) => bible[f.key].trim()).length

  return (
    <div className="mx-auto max-w-5xl px-4 py-6 md:px-10 md:py-8">
      <ViewHeader title="故事圣经" desc={`《${story.title}》· 写清核心，AI 才会一直朝同一个方向写`}>
        <span className="rounded-full bg-[var(--accent-soft)] px-3 py-1 text-xs font-medium text-[var(--accent)]">
          {filled}/{FIELDS.length} 项已填
        </span>
      </ViewHeader>

      <div className="animate-rise rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-6">
        <div className="mb-4 flex items-center justify-between">
          <h2 className="flex items-center gap-2 text-lg font-bold">📖 故事圣经</h2>
          <span className={`text-xs ${saved ? 'text-[var(--dim)]' : 'text-[var(--accent)]'}`}>
            {saved ? '已自动保存' : '编辑中…'}
          </span>
        </div>

        <div className="space-y-4">
          {FIELDS.map((f) => (
            <div key={f.key} className="flex gap-3">
              <label className="w-24 shrink-0 pt-2 text-xs font-medium text-[var(--dim)]">{f.label}</label>
              <div className="min-w-0 flex-1">
                <textarea
                  value={bible[f.key]}
                  onChange={(e) => update(f.key, e.target.value)}
                  onBlur={flush}
                  rows={f.rows}
                  placeholder={f.hint}
                  className="editor-area w-full resize-y rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-3 py-2 text-sm leading-relaxed outline-none transition-colors focus:border-[var(--accent)]"
                />
              </div>
            </div>
          ))}
        </div>

        <p className="mt-5 border-t border-[var(--border)] pt-3 text-[11px] text-[var(--dim)]">
          故事圣经与「灵感 · 大纲」里的全书大纲、本卷大纲、章纲共同构成三级创作地图：先定圣经，再铺全书，最后落到每一章。
        </p>
      </div>
    </div>
  )
}
