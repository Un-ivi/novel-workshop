import { useEffect, useMemo, useState } from 'react'
import { useStore } from '../store'
import BlueprintViewer from './BlueprintViewer'
import type { TrashChapter } from '../shared/types'

/** 左侧：卷/章两级目录树（支撑超长篇） */
export default function Sidebar({ mobile = false }: { mobile?: boolean }) {
  const story = useStore((s) => s.story)
  const chapterId = useStore((s) => s.chapterId)
  const selectChapter = useStore((s) => s.selectChapter)
  const addChapter = useStore((s) => s.addChapter)
  const addVolume = useStore((s) => s.addVolume)
  const removeChapter = useStore((s) => s.removeChapter)
  const listTrash = useStore((s) => s.listTrash)
  const restoreTrash = useStore((s) => s.restoreTrash)
  const emptyTrash = useStore((s) => s.emptyTrash)
  const setView = useStore((s) => s.setView)
  const closeBook = useStore((s) => s.closeBook)
  const openHookPicker = useStore((s) => s.openHookPicker)
  // v2.3（R6）：流水线运行期间禁用增删章（并发写 story.json 会与流水线保存互相覆盖）
  const genRunning = useStore((s) => s.genState.running)
  /* v2.7：备份提醒（超期显示，× 本会话隐藏；从未备份不打扰） */
  const backupSettings = useStore((s) => s.backupSettings)
  const backupReminderHidden = useStore((s) => s.backupReminderHidden)
  const hideBackupReminder = useStore((s) => s.hideBackupReminder)
  const loadBackupSettings = useStore((s) => s.loadBackupSettings)
  const [addingVolume, setAddingVolume] = useState(false)
  const [volumeTitle, setVolumeTitle] = useState('')
  /* v2.8：蓝图原文只读弹窗 */
  const [bpOpen, setBpOpen] = useState(false)
  /* v4.2：章节回收站 */
  const [trashOpen, setTrashOpen] = useState(false)
  const [trashItems, setTrashItems] = useState<TrashChapter[]>([])
  const [trashMsg, setTrashMsg] = useState<string | null>(null)

  const openTrash = async () => {
    setTrashOpen(true)
    setTrashMsg(null)
    setTrashItems(await listTrash())
  }

  useEffect(() => {
    void loadBackupSettings()
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  const showReminder = (() => {
    if (backupReminderHidden || !backupSettings) return false
    if (!backupSettings.archiveReminderEnabled) return false
    const last = backupSettings.lastArchiveAt
    // 从未备份 → 不打扰
    if (!last) return false
    const days = Math.floor((Date.now() - new Date(last).getTime()) / 86400000)
    return days >= Math.max(1, backupSettings.archiveReminderDays)
  })()

  /* v4.1：整书字数缓存（长书每次渲染都 flatMap+reduce 会拖慢章节目录） */
  const totalWords = useMemo(
    () => (story ? story.volumes.flatMap((v) => v.chapters).reduce((n, c) => n + c.wordCount, 0) : 0),
    [story]
  )

  if (!story) return null

  const handleAddVolume = async () => {
    const name = volumeTitle.trim() || `第${story.volumes.length + 1}卷`
    setVolumeTitle('')
    setAddingVolume(false)
    await addVolume(name)
  }

  let chapterIndex = 0 // 用于章节项交错入场

  return (
    <aside
      className={
        mobile
          ? 'animate-slide-right flex h-full w-full flex-col bg-[var(--panel)]'
          : 'animate-slide-right hidden w-64 shrink-0 flex-col border-r border-[var(--border)] bg-[var(--panel)] lg:flex xl:w-72'
      }
    >
      <div className="flex h-11 shrink-0 items-center justify-between border-b border-[var(--border)] px-4">
        <span className="text-xs font-semibold tracking-[0.15em] text-[var(--dim)]">章节目录</span>
        <div className="flex items-center gap-2">
          {/* v4.4：关闭书籍并回书架；开启 WebDAV 自动同步时会顺带同步 */}
          <button
            onClick={() => void closeBook()}
            title="关闭当前书籍并返回书架（开启 WebDAV 自动同步时会顺带同步）"
            className="rounded-full border border-[var(--border)] px-2.5 py-0.5 text-[11px] text-[var(--dim)] transition-all duration-200 hover:border-[var(--accent)] hover:bg-[var(--accent-soft)] hover:text-[var(--accent)]"
          >
            关书
          </button>
          {/* v2.8：开书蓝图原文（只读；灵感模式成书时随书落盘，手动书无此文件） */}
          <button
            onClick={() => setBpOpen(true)}
            title="查看开书蓝图（只读）"
            className="rounded-full border border-[var(--border)] px-2.5 py-0.5 text-[11px] text-[var(--dim)] transition-all duration-200 hover:border-[var(--accent)] hover:bg-[var(--accent-soft)] hover:text-[var(--accent)]"
          >
            蓝图
          </button>
          <span className="rounded-full bg-[var(--accent-soft)] px-2.5 py-0.5 text-[11px] font-medium text-[var(--accent)]">
            {totalWords.toLocaleString()} 字
          </span>
        </div>
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto px-2 py-3">
        {/* v2.7：备份提醒条（超期显示；点击直达书架导出入口；× 本会话隐藏） */}
        {showReminder && (
          <div className="animate-rise mx-1 mb-3 flex items-start justify-between gap-1 rounded-xl border border-amber-400/40 bg-amber-400/10 px-3 py-2">
            <button
              onClick={() => setView('shelf')}
              className="min-w-0 flex-1 text-left"
              title="前往书架，使用卡片右上角「备份」导出整书"
            >
              <p className="text-xs font-semibold text-amber-500">已超过 {backupSettings!.archiveReminderDays} 天未备份</p>
              <p className="mt-0.5 text-[10px] text-[var(--dim)]">点击前往书架导出整书 →</p>
            </button>
            <button
              onClick={hideBackupReminder}
              title="本会话不再提醒"
              className="shrink-0 rounded px-1 text-xs text-[var(--dim)] hover:text-[var(--text)]"
            >
              ✕
            </button>
          </div>
        )}
        {story.volumes.map((volume, vi) => {
          // 全书连续章号：本卷第一章 = 前面所有卷章节数之和 + 1（与蓝图页编号一致）
          const volumeOffset = story.volumes.slice(0, vi).reduce((n, v) => n + v.chapters.length, 0)
          return (
          <section
            key={volume.id}
            className="animate-fade mb-4"
            style={{
              animationDelay: `${vi * 0.06}s`,
              // v4.1：长书目录离屏卷跳过布局/绘制（滚到附近再渲染）
              contentVisibility: 'auto',
              containIntrinsicSize: '240px'
            }}
          >
            <div className="group/vol flex items-center justify-between px-2.5 py-1.5">
              <span className="flex items-center gap-1.5 text-xs font-bold tracking-wide text-[var(--dim)]">
                <span className="inline-block h-1.5 w-1.5 rounded-full bg-[var(--accent)] opacity-60" />
                {volume.title || `第${vi + 1}卷`}
              </span>
              <button
                title={genRunning ? '流水线生成中，已锁定增删章' : '在本卷新建章节'}
                onClick={() => void addChapter(volume.id, `第${volumeOffset + volume.chapters.length + 1}章`)}
                disabled={genRunning}
                className="flex h-6 w-6 items-center justify-center rounded-md text-[var(--dim)] transition-all duration-200 hover:rotate-90 hover:bg-[var(--accent-soft)] hover:text-[var(--accent)] disabled:cursor-not-allowed disabled:opacity-40 disabled:hover:rotate-0"
              >
                +
              </button>
            </div>
            <ul>
              {volume.chapters.map((c, ci) => {
                const active = chapterId === c.id
                // 标题本身已是「第 N 章」时不再重复显示序号
                const numberedTitle = /^\s*第\s*\d+\s*章/.test(c.title)
                // v2.9.8：入场延迟封顶 0.6s——此前无上限，300 章末尾要等 9 秒才可见（both 填充模式下不可见即不可点）
                const delay = `${Math.min(0.08 + chapterIndex++ * 0.03, 0.6)}s`
                return (
                  <li key={c.id} className="group relative">
                    {active && <span className="active-bar" />}
                    <button
                      onClick={() => void selectChapter(c.id)}
                      style={{ animationDelay: delay }}
                      className={`nav-item animate-slide-right relative flex w-full items-center justify-between rounded-lg py-2 pl-4 pr-2.5 text-left text-sm ${
                        active
                          ? 'bg-[var(--accent-soft)] font-medium text-[var(--accent)]'
                          : 'text-[var(--text)] hover:bg-[var(--panel2)]'
                      }`}
                    >
                      <span className="flex min-w-0 flex-1 items-center gap-2">
                        {!numberedTitle && (
                          <span className="w-7 shrink-0 text-right text-[11px] tabular-nums text-[var(--dim)]">
                            {volumeOffset + ci + 1}
                          </span>
                        )}
                        <span className="truncate">{c.title}</span>
                      </span>
                      <span
                        className={`ml-2 shrink-0 text-[10px] tabular-nums transition-opacity duration-200 ${
                          active ? 'text-[var(--accent)] opacity-80' : 'text-[var(--dim)] opacity-0 group-hover:opacity-100'
                        }`}
                      >
                        {c.wordCount > 0 ? c.wordCount.toLocaleString() : ''}
                      </span>
                    </button>
                    {(c.hooks?.length ?? 0) > 0 && (
                      <button
                        title="挑选章末钩子（3 版候选）"
                        onClick={() => {
                          openHookPicker(c.id)
                          setView('outline')
                        }}
                        className="absolute right-9 top-1/2 hidden -translate-y-1/2 scale-75 rounded px-1 text-xs text-[var(--dim)] transition-all duration-200 hover:scale-110 hover:text-[var(--accent)] group-hover:block"
                      >
                        🪝
                      </button>
                    )}
                    <button
                      title={genRunning ? '流水线生成中，已锁定删除' : '删除本章'}
                      onClick={() => void removeChapter(c.id)}
                      disabled={genRunning}
                      className="absolute right-2 top-1/2 hidden -translate-y-1/2 scale-75 rounded px-1 text-xs text-[var(--dim)] transition-all duration-200 hover:scale-110 hover:text-red-400 group-hover:block disabled:cursor-not-allowed disabled:opacity-40 disabled:hover:scale-75"
                    >
                      ✕
                    </button>
                  </li>
                )
              })}
              {volume.chapters.length === 0 && (
                <li className="px-3 py-1.5 text-xs text-[var(--dim)] opacity-70">本卷还没有章节</li>
              )}
            </ul>
          </section>
          )
        })}
      </div>

      <div className="shrink-0 border-t border-[var(--border)] p-3">
        {/* v2.8：蓝图原文只读弹窗 */}
        {bpOpen && <BlueprintViewer bookId={story.id} bookTitle={story.title} onClose={() => setBpOpen(false)} />}
        {/* v4.2：章节回收站 */}
        <button
          onClick={() => void openTrash()}
          className="mb-2 w-full rounded-xl border border-[var(--border)] py-2 text-xs text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)]"
        >
          回收站
        </button>
        {trashOpen && (
          <div
            className="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-6"
            onClick={() => setTrashOpen(false)}
          >
            <div
              onClick={(e) => e.stopPropagation()}
              className="max-h-[70vh] w-full max-w-lg overflow-y-auto rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-5 shadow-xl"
            >
              <div className="mb-3 flex items-center justify-between">
                <h3 className="text-sm font-bold">章节回收站</h3>
                <button
                  onClick={() => setTrashOpen(false)}
                  className="rounded px-1 text-xs text-[var(--dim)] hover:text-[var(--text)]"
                >
                  ✕
                </button>
              </div>
              {trashMsg && <p className="mb-2 text-xs text-[var(--accent)]">{trashMsg}</p>}
              {trashItems.length === 0 ? (
                <p className="py-8 text-center text-xs text-[var(--dim)]">回收站是空的。</p>
              ) : (
                <>
                  <ul className="space-y-2">
                    {trashItems.map((t) => (
                      <li
                        key={t.trashId}
                        className="flex items-center justify-between gap-3 rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-3 py-2"
                      >
                        <div className="min-w-0">
                          <p className="truncate text-sm">{t.chapter.title || '未命名章节'}</p>
                          <p className="mt-0.5 text-[10px] text-[var(--dim)]">
                            {t.volumeTitle} · 原第{t.order}章 · {new Date(t.deletedAt).toLocaleString()}
                          </p>
                        </div>
                        <button
                          onClick={async () => {
                            const ok = await restoreTrash(t.trashId)
                            setTrashMsg(ok ? '已恢复' : '恢复失败：章节可能已存在，请刷新目录')
                            if (ok) setTrashItems(await listTrash())
                          }}
                          className="shrink-0 rounded-lg border border-[var(--accent)] px-2.5 py-1 text-[11px] font-semibold text-[var(--accent)] hover:bg-[var(--accent-soft)]"
                        >
                          恢复
                        </button>
                      </li>
                    ))}
                  </ul>
                  <button
                    onClick={async () => {
                      if (!window.confirm('清空回收站后无法恢复，确定吗？')) return
                      const ok = await emptyTrash()
                      setTrashItems(ok ? [] : trashItems)
                      setTrashMsg(ok ? '回收站已清空' : '清空失败')
                    }}
                    className="mt-3 w-full rounded-lg border border-red-400/40 py-2 text-xs text-red-400 transition-colors hover:bg-red-400/10"
                  >
                    清空回收站
                  </button>
                </>
              )}
            </div>
          </div>
        )}
        {addingVolume ? (
          <div className="animate-scale flex gap-1.5">
            <input
              autoFocus
              value={volumeTitle}
              onChange={(e) => setVolumeTitle(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') void handleAddVolume()
                if (e.key === 'Escape') setAddingVolume(false)
              }}
              placeholder="卷名（Esc 取消）"
              className="h-8 min-w-0 flex-1 rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-2.5 text-xs outline-none transition focus:border-[var(--accent)]"
            />
            <button onClick={() => void handleAddVolume()} className="btn-grad h-8 rounded-lg px-3 text-xs text-white">
              添加
            </button>
          </div>
        ) : (
          <button
            onClick={() => setAddingVolume(true)}
            disabled={genRunning}
            title={genRunning ? '流水线生成中，已锁定新建卷' : '新建卷'}
            className="w-full rounded-xl border border-dashed border-[var(--border)] py-2.5 text-xs text-[var(--dim)] transition-all duration-300 hover:border-[var(--accent)] hover:bg-[var(--accent-soft)] hover:text-[var(--accent)] disabled:cursor-not-allowed disabled:opacity-40 disabled:hover:border-[var(--border)] disabled:hover:bg-transparent disabled:hover:text-[var(--dim)]"
          >
            ＋ 新建卷
          </button>
        )}
      </div>
    </aside>
  )
}
