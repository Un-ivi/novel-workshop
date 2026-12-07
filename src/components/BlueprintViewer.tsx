import { useEffect, useState } from 'react'
import type { Blueprint } from '../shared/types'

const KIND_LABELS: Record<string, string> = {
  character: '人物',
  faction: '势力',
  location: '地点',
  rule: '规则',
  misc: '其他'
}

const CARD_KIND_LABELS: Record<string, string> = {
  character: '人物卡',
  world: '世界观卡',
  plot: '情节卡'
}

/** v2.8：成书后蓝图原文只读弹窗（novels/<书>/blueprint.json；一切修改走既有编辑视图） */
export default function BlueprintViewer({ bookId, bookTitle, onClose }: { bookId: string; bookTitle: string; onClose: () => void }) {
  const [bp, setBp] = useState<Blueprint | null>(null)
  const [missing, setMissing] = useState(false)

  useEffect(() => {
    void window.api.blueprintRead(bookId).then((r) => {
      if (r) setBp(r)
      else setMissing(true)
    })
  }, [bookId])

  return (
    <div className="animate-fade fixed inset-0 z-50 flex items-center justify-center bg-black/40 backdrop-blur-sm" onClick={onClose}>
      <div
        className="animate-scale flex max-h-[85vh] w-[calc(100vw-2rem)] max-w-[680px] flex-col overflow-hidden rounded-2xl border border-[var(--border)] bg-[var(--panel)] shadow-[var(--shadow)]"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex shrink-0 items-center justify-between border-b border-[var(--border)] px-6 py-4">
          <div>
            <h3 className="text-base font-bold">开书蓝图</h3>
            <p className="mt-0.5 text-[11px] text-[var(--dim)]">{bookTitle} · 只读；后续修改请在对应编辑页进行</p>
          </div>
          <button onClick={onClose} title="关闭" className="flex h-8 w-8 items-center justify-center rounded-lg text-[var(--dim)] transition-colors hover:bg-[var(--panel2)] hover:text-[var(--text)]">
            ✕
          </button>
        </div>

        <div className="min-h-0 flex-1 overflow-y-auto px-6 py-5">
          {missing && <p className="py-10 text-center text-sm text-[var(--dim)]">这本书没有蓝图存档</p>}
          {!bp && !missing && <p className="py-10 text-center text-sm text-[var(--dim)]">加载中…</p>}
          {bp && (
            <div className="space-y-5 text-sm leading-relaxed">
              <div className="grid grid-cols-2 gap-x-6 gap-y-2">
                <Field label="书名" value={bp.title} />
                <Field label="类型" value={bp.genre} />
                <Field label="梗概" value={bp.premise} />
                <Field label="基调" value={bp.tone} />
                <Field label="主角" value={bp.protagonist} />
                <Field label="核心冲突" value={bp.conflict} />
                <Field label="世界观摘要" value={bp.worldBrief} span />
              </div>

              <Block title="故事规则">
                <p className="whitespace-pre-wrap text-[13px]">{bp.constitution || '（空）'}</p>
              </Block>

              <Block title={`设定卡（${bp.cards.length} 张）`}>
                {bp.cards.length === 0 ? (
                  <Empty text="无设定卡" />
                ) : (
                  <div className="space-y-2.5">
                    {bp.cards.map((c, i) => (
                      <div key={i} className="rounded-xl border border-[var(--border)] px-3.5 py-2.5">
                        <p className="text-[13px] font-semibold">
                          <span className="mr-2 rounded bg-[var(--accent-soft)] px-1.5 py-0.5 text-[10px] font-medium text-[var(--accent)]">
                            {CARD_KIND_LABELS[c.kind] ?? c.kind}
                          </span>
                          {c.title}
                        </p>
                        <div className="mt-1.5 grid grid-cols-2 gap-x-4 gap-y-1">
                          {c.fields.map((f, fi) => (
                            <p key={fi} className="text-xs text-[var(--dim)]">
                              <span className="text-[var(--text)]">{f.label}：</span>
                              {f.value}
                            </p>
                          ))}
                        </div>
                        {c.notes && <p className="mt-1.5 text-xs text-[var(--dim)]">备注：{c.notes}</p>}
                      </div>
                    ))}
                  </div>
                )}
              </Block>

              <Block title={`世界观条目（${bp.worldEntries.length} 条）`}>
                {bp.worldEntries.length === 0 ? (
                  <Empty text="本区留空，成书未建世界观条目" />
                ) : (
                  <div className="space-y-2.5">
                    {bp.worldEntries.map((e, i) => (
                      <div key={i} className="rounded-xl border border-[var(--border)] px-3.5 py-2.5">
                        <p className="text-[13px] font-semibold">
                          <span className="mr-2 rounded bg-[var(--accent-soft)] px-1.5 py-0.5 text-[10px] font-medium text-[var(--accent)]">
                            {KIND_LABELS[e.kind] ?? e.kind}
                          </span>
                          {e.title}
                        </p>
                        <p className="mt-1 whitespace-pre-wrap text-xs text-[var(--dim)]">{e.content}</p>
                      </div>
                    ))}
                  </div>
                )}
              </Block>

              <Block title="分卷大纲">
                <p className="text-[13px] font-semibold">{bp.volumeTitle || '第一卷'}</p>
                <p className="mt-1 whitespace-pre-wrap text-xs text-[var(--dim)]">{bp.volumeSummary || '（空）'}</p>
              </Block>

              <Block title={`章节细纲（${bp.chapters.length} 章）`}>
                {bp.chapters.length === 0 ? (
                  <Empty text="无章节细纲" />
                ) : (
                  <ol className="space-y-2">
                    {bp.chapters.map((c, i) => (
                      <li key={i} className="flex gap-2.5 text-xs">
                        <span className="w-12 shrink-0 text-right tabular-nums text-[var(--dim)]">第{i + 1}章</span>
                        <span className="min-w-0">
                          <span className="font-medium">{c.title}</span>
                          {c.hookType && <span className="ml-2 rounded bg-[var(--accent-soft)] px-1.5 py-0.5 text-[10px] text-[var(--accent)]">{c.hookType}</span>}
                          <span className="mt-0.5 block text-[var(--dim)]">{c.summary}</span>
                        </span>
                      </li>
                    ))}
                  </ol>
                )}
              </Block>
            </div>
          )}
        </div>
      </div>
    </div>
  )
}

function Field({ label, value, span }: { label: string; value: string; span?: boolean }) {
  return (
    <p className={span ? 'col-span-2' : ''}>
      <span className="text-xs text-[var(--dim)]">{label}：</span>
      <span className="text-[13px]">{value || '（空）'}</span>
    </p>
  )
}

function Block({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <section>
      <h4 className="mb-2 text-xs font-bold tracking-wide text-[var(--dim)]">{title}</h4>
      {children}
    </section>
  )
}

function Empty({ text }: { text: string }) {
  return <p className="rounded-xl border border-dashed border-[var(--border)] px-4 py-3 text-center text-xs text-[var(--dim)]">{text}</p>
}
