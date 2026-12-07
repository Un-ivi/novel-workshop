import { useEffect, useMemo, useState } from 'react'
import { useStore } from '../store'
import type { CharacterRelation } from '../shared/types'
import { buildTimeline, layoutRelationGraph } from '../shared/storymap'
import { ViewHeader } from './Common'

/** 关系类型（与后端约定一致） */
const KINDS = ['师徒', '亲属', '盟友', '敌对', '爱慕', '其他']

interface RelationDraft {
  id: string
  from: string
  to: string
  kind: string
  note: string
}

const EMPTY_DRAFT: RelationDraft = { id: '', from: '', to: '', kind: '盟友', note: '' }

const MARK_STYLE: Record<string, string> = {
  planted: 'bg-sky-500/15 text-sky-500',
  due: 'bg-amber-400/15 text-amber-500',
  resolved: 'bg-emerald-500/15 text-emerald-500'
}

const MARK_LABEL: Record<string, string> = {
  planted: '埋',
  due: '到期',
  resolved: '回收'
}

const inputCls =
  'h-9 w-full min-w-0 rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-3 text-sm outline-none transition focus:border-[var(--accent)]'

/** v4.1 故事地图：时间线（卷/章/伏笔/人物更新）+ 人物关系图 */
export default function StoryMapView() {
  const story = useStore((s) => s.story)
  const characterStates = useStore((s) => s.characterStates)
  const characterRelations = useStore((s) => s.characterRelations)
  const loadCharacterRelations = useStore((s) => s.loadCharacterRelations)
  const loadCharacterStates = useStore((s) => s.loadCharacterStates)
  const saveCharacterRelation = useStore((s) => s.saveCharacterRelation)
  const removeCharacterRelation = useStore((s) => s.removeCharacterRelation)
  const setView = useStore((s) => s.setView)
  const selectChapter = useStore((s) => s.selectChapter)
  const [tab, setTab] = useState<'timeline' | 'relations'>('timeline')
  const [draft, setDraft] = useState<RelationDraft>(EMPTY_DRAFT)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    void loadCharacterStates()
    void loadCharacterRelations()
  }, [loadCharacterStates, loadCharacterRelations, story?.id])

  const timeline = useMemo(() => (story ? buildTimeline(story) : null), [story])
  const names = useMemo(() => characterStates.map((s) => s.name), [characterStates])
  const graph = useMemo(
    () => layoutRelationGraph(names, characterRelations, 720, 460),
    [names, characterRelations]
  )

  if (!story || !timeline) {
    return (
      <div className="mx-auto max-w-5xl px-4 py-6 md:px-8 md:py-10">
        <ViewHeader title="故事地图" desc="把整本书的时间线与人物关系摊在一张图上" />
        <div className="rounded-2xl border border-dashed border-[var(--border)] p-12 text-center text-sm text-[var(--dim)]">
          还没有打开的作品，先去书架挑一本吧
        </div>
      </div>
    )
  }

  const openChapter = (chapterId: string) => {
    void selectChapter(chapterId).then(() => setView('write'))
  }

  const nodeMap = new Map(graph.nodes.map((n) => [n.name, n]))

  const commit = async () => {
    if (!draft.from.trim() || !draft.to.trim()) {
      setError('起点与终点人物都不能为空')
      return
    }
    if (draft.from.trim() === draft.to.trim()) {
      setError('不能连接同一个人物')
      return
    }
    const relation: CharacterRelation = {
      id: draft.id,
      from: draft.from.trim(),
      to: draft.to.trim(),
      kind: draft.kind,
      note: draft.note.trim(),
      createdAt: ''
    }
    await saveCharacterRelation(relation)
    setDraft(EMPTY_DRAFT)
    setError(null)
  }

  const remove = async (relation: CharacterRelation) => {
    if (!window.confirm(`确定删除「${relation.from} → ${relation.to}」这条关系吗？`)) return
    if (draft.id === relation.id) setDraft(EMPTY_DRAFT)
    await removeCharacterRelation(relation.id)
  }

  return (
    <div className="mx-auto max-w-5xl px-4 py-6 md:px-8 md:py-10">
      <ViewHeader
        title="故事地图"
        desc={`《${story.title}》· ${timeline.totalChapters} 章 / ${timeline.totalWords.toLocaleString()} 字 · 时间线与人物关系一览`}
      >
        <div className="flex items-center gap-1 rounded-full bg-[var(--panel2)] p-1 text-xs">
          {(
            [
              ['timeline', '时间线'],
              ['relations', '人物关系']
            ] as const
          ).map(([key, label]) => (
            <button
              key={key}
              onClick={() => setTab(key)}
              className={`rounded-full px-4 py-1.5 font-medium transition-all ${
                tab === key ? 'bg-[var(--panel)] text-[var(--accent)] shadow-sm' : 'text-[var(--dim)] hover:text-[var(--text)]'
              }`}
            >
              {label}
            </button>
          ))}
        </div>
      </ViewHeader>

      {tab === 'timeline' && (
        <div className="space-y-8">
          {timeline.volumes.map((volume) => (
            <section
              key={volume.id}
              className="animate-fade"
              style={{ contentVisibility: 'auto', containIntrinsicSize: '320px' }}
            >
              <div className="mb-3 flex items-end justify-between gap-3">
                <div>
                  <h2 className="text-lg font-semibold">{volume.title || '未命名卷'}</h2>
                  {volume.outline && (
                    <p className="mt-1 line-clamp-2 max-w-2xl text-xs text-[var(--dim)]">{volume.outline}</p>
                  )}
                </div>
                <span className="shrink-0 text-xs tabular-nums text-[var(--dim)]">
                  {volume.chapters.length} 章 ·{' '}
                  {volume.chapters.reduce((sum, c) => sum + c.wordCount, 0).toLocaleString()} 字
                </span>
              </div>

              {volume.chapters.length === 0 ? (
                <div className="rounded-xl border border-dashed border-[var(--border)] px-4 py-6 text-center text-xs text-[var(--dim)]">
                  本卷还没有章节
                </div>
              ) : (
                <div className="relative space-y-2 border-l border-[var(--border)] pl-5">
                  {volume.chapters.map((chapter) => (
                    <div key={chapter.chapterId} className="relative">
                      <span className="absolute -left-[27px] top-3.5 h-2.5 w-2.5 rounded-full border-2 border-[var(--bg)] bg-[var(--accent)]" />
                      <div className="rounded-xl border border-[var(--border)] bg-[var(--panel)] p-3 transition-colors hover:border-[var(--accent)]">
                        <div className="flex items-center gap-2">
                          <span className="shrink-0 rounded-md bg-[var(--accent-soft)] px-1.5 py-0.5 text-[10px] font-semibold tabular-nums text-[var(--accent)]">
                            第 {chapter.order} 章
                          </span>
                          <button
                            onClick={() => openChapter(chapter.chapterId)}
                            title="打开这一章"
                            className="min-w-0 flex-1 truncate text-left text-sm font-medium hover:text-[var(--accent)]"
                          >
                            {chapter.title || '未命名章节'}
                          </button>
                          <span className="shrink-0 text-[11px] tabular-nums text-[var(--dim)]">
                            {chapter.wordCount.toLocaleString()} 字
                          </span>
                        </div>

                        {chapter.summary && (
                          <p className="mt-1.5 line-clamp-2 text-xs leading-relaxed text-[var(--dim)]">
                            {chapter.summary}
                          </p>
                        )}

                        {(chapter.marks.length > 0 || chapter.characters.length > 0) && (
                          <div className="mt-2 flex flex-wrap items-center gap-1.5 text-[10px]">
                            {chapter.marks.map((mark) => (
                              <span
                                key={`${mark.id}-${mark.status}`}
                                className={`rounded-full px-1.5 py-0.5 font-medium ${MARK_STYLE[mark.status]}`}
                                title={`${MARK_LABEL[mark.status]}：${mark.title}`}
                              >
                                {MARK_LABEL[mark.status]} {mark.title}
                              </span>
                            ))}
                            {chapter.characters.length > 0 && (
                              <span className="rounded-full bg-[var(--panel2)] px-1.5 py-0.5 text-[var(--dim)]">
                                人物更新：{chapter.characters.join('、')}
                              </span>
                            )}
                          </div>
                        )}
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </section>
          ))}
          {timeline.volumes.length === 0 && (
            <div className="rounded-2xl border border-dashed border-[var(--border)] p-12 text-center text-sm text-[var(--dim)]">
              这本书还没有卷和章节
            </div>
          )}
        </div>
      )}

      {tab === 'relations' && (
        <div className="animate-fade space-y-6">
          <div className="overflow-hidden rounded-2xl border border-[var(--border)] bg-[var(--panel)]">
            {graph.nodes.length === 0 ? (
              <div className="p-12 text-center text-sm text-[var(--dim)]">
                还没有人物。先到「人物状态」维护人物表，关系图会自动挂上。
              </div>
            ) : (
              <svg viewBox="0 0 720 460" className="hidden h-auto w-full md:block" role="img" aria-label="人物关系图">
                {graph.edges.map((edge) => {
                  const a = nodeMap.get(edge.from)
                  const b = nodeMap.get(edge.to)
                  if (!a || !b) return null
                  return (
                    <g key={edge.id}>
                      <line
                        x1={a.x}
                        y1={a.y}
                        x2={b.x}
                        y2={b.y}
                        stroke="var(--accent)"
                        strokeOpacity={0.35}
                        strokeWidth={1.5}
                      />
                      <text
                        x={(a.x + b.x) / 2}
                        y={(a.y + b.y) / 2}
                        textAnchor="middle"
                        dominantBaseline="middle"
                        fontSize={10}
                        fill="var(--dim)"
                      >
                        {edge.kind}
                      </text>
                    </g>
                  )
                })}
                {graph.nodes.map((node) => (
                  <g key={node.name}>
                    <circle cx={node.x} cy={node.y} r={18} fill="var(--accent-soft)" stroke="var(--accent)" strokeWidth={1.5} />
                    <text
                      x={node.x}
                      y={node.y + 32}
                      textAnchor="middle"
                      fontSize={11}
                      fill="var(--text)"
                    >
                      {node.name}
                    </text>
                  </g>
                ))}
              </svg>
            )}

            {/* 手机端：SVG 缩得太小看不懂，改为人物 + 关系文字列表 */}
            <div className="space-y-3 p-4 md:hidden">
              <div className="flex flex-wrap gap-1.5">
                {graph.nodes.map((node) => (
                  <span
                    key={node.name}
                    className="rounded-full bg-[var(--accent-soft)] px-2.5 py-1 text-xs font-medium text-[var(--accent)]"
                  >
                    {node.name}
                  </span>
                ))}
              </div>
              {characterRelations.length === 0 ? (
                <p className="text-xs leading-relaxed text-[var(--dim)]">
                  还没有人物关系。先在下方「新增关系」里把两个人物连起来，这里会显示成关系列表。
                </p>
              ) : (
                <div className="space-y-1.5">
                  {characterRelations.map((r) => (
                    <div
                      key={r.id}
                      className="flex items-center gap-2 rounded-lg border border-[var(--border)] px-2.5 py-2 text-xs"
                    >
                      <span className="shrink-0 font-medium">{r.from}</span>
                      <span className="shrink-0 rounded-full bg-[var(--accent-soft)] px-1.5 py-0.5 text-[10px] font-semibold text-[var(--accent)]">
                        {r.kind}
                      </span>
                      <span className="shrink-0 font-medium">{r.to}</span>
                      {r.note && <span className="ml-auto min-w-0 truncate text-[10px] text-[var(--dim)]">{r.note}</span>}
                    </div>
                  ))}
                </div>
              )}
            </div>
          </div>

          <div className="rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-4">
            <h3 className="mb-3 text-sm font-semibold">{draft.id ? '编辑关系' : '新增关系'}</h3>
            <div className="grid grid-cols-1 gap-2 sm:grid-cols-2 lg:grid-cols-[1fr_auto_1fr_1fr_1.6fr_auto] lg:items-center">
              <input
                list="storymap-names"
                value={draft.from}
                onChange={(e) => setDraft({ ...draft, from: e.target.value })}
                placeholder="起点人物"
                className={inputCls}
              />
              <span className="hidden text-xs text-[var(--dim)] lg:block">→</span>
              <input
                list="storymap-names"
                value={draft.to}
                onChange={(e) => setDraft({ ...draft, to: e.target.value })}
                placeholder="终点人物"
                className={inputCls}
              />
              <select
                value={draft.kind}
                onChange={(e) => setDraft({ ...draft, kind: e.target.value })}
                className={inputCls}
              >
                {KINDS.map((k) => (
                  <option key={k} value={k}>
                    {k}
                  </option>
                ))}
              </select>
              <input
                value={draft.note}
                onChange={(e) => setDraft({ ...draft, note: e.target.value })}
                placeholder="备注（可选）"
                className={inputCls}
              />
              <div className="flex gap-1 sm:col-span-2 lg:col-span-1">
                <button
                  onClick={() => void commit()}
                  className="btn-grad rounded-lg px-3 py-2 text-xs font-semibold text-white"
                >
                  {draft.id ? '保存' : '添加'}
                </button>
                {draft.id && (
                  <button
                    onClick={() => {
                      setDraft(EMPTY_DRAFT)
                      setError(null)
                    }}
                    className="rounded-lg px-2 py-2 text-xs text-[var(--dim)] hover:text-[var(--text)]"
                  >
                    取消
                  </button>
                )}
              </div>
            </div>
            <datalist id="storymap-names">
              {names.map((name) => (
                <option key={name} value={name} />
              ))}
            </datalist>
            {error && <p className="mt-2 text-xs text-red-400">{error}</p>}
            {names.length === 0 && (
              <p className="mt-2 text-xs text-[var(--dim)]">当前没有人物状态记录，可先到「人物状态」新增人物。</p>
            )}
          </div>

          <div className="space-y-1.5">
            {characterRelations.length === 0 ? (
              <p className="py-4 text-center text-xs text-[var(--dim)]">还没有维护人物关系</p>
            ) : (
              characterRelations.map((relation) => (
                <div
                  key={relation.id}
                  className="flex flex-wrap items-center gap-3 rounded-xl border border-[var(--border)] bg-[var(--panel)] px-3 py-2 text-sm"
                >
                  <span className="shrink-0 font-medium">{relation.from}</span>
                  <span className="shrink-0 rounded-full bg-[var(--accent-soft)] px-2 py-0.5 text-[10px] font-semibold text-[var(--accent)]">
                    {relation.kind}
                  </span>
                  <span className="shrink-0 font-medium">{relation.to}</span>
                  <span className="min-w-0 flex-1 truncate text-xs text-[var(--dim)]">{relation.note || '—'}</span>
                  <button
                    onClick={() => {
                      setDraft({
                        id: relation.id,
                        from: relation.from,
                        to: relation.to,
                        kind: relation.kind,
                        note: relation.note
                      })
                      setError(null)
                    }}
                    className="shrink-0 rounded-md bg-[var(--accent-soft)] px-2 py-1 text-[11px] font-semibold text-[var(--accent)] hover:opacity-80"
                  >
                    编辑
                  </button>
                  <button
                    onClick={() => void remove(relation)}
                    className="shrink-0 rounded-md px-1.5 py-1 text-[11px] text-[var(--dim)] transition-colors hover:text-red-400"
                  >
                    ✕
                  </button>
                </div>
              ))
            )}
          </div>
        </div>
      )}
    </div>
  )
}
