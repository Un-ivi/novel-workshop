import { useEffect, useState } from 'react'
import { useStore, wordCount } from '../store'
import type { ChapterBackupInfo } from '../shared/types'
import { Icon, useEscape } from './Common'

const fmtTs = (ts: string): string => ts.replace('T', ' ').slice(0, 19)

/** 章节历史版本面板（v2.2）：备份列表 + 只读预览 + 二次确认恢复 */
export default function ChapterHistoryPanel() {
  const story = useStore((s) => s.story)
  const chapterId = useStore((s) => s.historyChapterId)
  const closeHistory = useStore((s) => s.closeHistory)
  const restoreChapterVersion = useStore((s) => s.restoreChapterVersion)
  // v2.9.6：标题一直写着「Esc 退出」，此前从未实现
  useEscape(closeHistory)
  const [backups, setBackups] = useState<ChapterBackupInfo[] | null>(null)
  const [preview, setPreview] = useState<{ fileName: string; text: string; timestamp: string } | null>(null)
  const [previewLoading, setPreviewLoading] = useState(false)
  const [restoring, setRestoring] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)

  const meta =
    story && chapterId ? story.volumes.flatMap((v) => v.chapters).find((c) => c.id === chapterId) : undefined
  const order = meta ? story!.volumes.flatMap((v) => v.chapters).findIndex((c) => c.id === chapterId) + 1 : 0

  // 打开面板时加载备份列表
  useEffect(() => {
    if (!story || !chapterId || order <= 0) return
    setBackups(null)
    setPreview(null)
    setError(null)
    let cancelled = false
    window.api
      .listChapterBackups(story.id, order)
      .then((list) => {
        if (!cancelled) setBackups(list)
      })
      .catch((e) => {
        if (!cancelled) setError(String(e))
      })
    return () => {
      cancelled = true
    }
  }, [story?.id, chapterId, order])

  if (!story || !chapterId) return null

  const openPreview = async (fileName: string) => {
    setPreviewLoading(true)
    setError(null)
    try {
      const text = await window.api.readChapterBackup(story.id, order, fileName)
      const ts = backups?.find((b) => b.fileName === fileName)?.timestamp ?? ''
      setPreview({ fileName, text, timestamp: ts })
    } catch (e) {
      setError(String(e))
    } finally {
      setPreviewLoading(false)
    }
  }

  const restore = async (fileName: string) => {
    if (!window.confirm('确定恢复此版本吗？当前正文会先自动备份一份，不会丢失。')) return
    setRestoring(fileName)
    setError(null)
    try {
      const ok = await restoreChapterVersion(chapterId, fileName)
      if (ok) {
        closeHistory()
      } else {
        setError('恢复失败')
      }
    } catch (e) {
      setError(String(e))
    } finally {
      setRestoring(null)
    }
  }

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-6"
      onClick={closeHistory}
      role="dialog"
      aria-modal="true"
      aria-label="章节历史版本"
    >
      <div
        className="animate-scale flex h-[72vh] w-[860px] max-w-[94vw] flex-col overflow-hidden rounded-2xl border border-[var(--border)] bg-[var(--panel)] shadow-2xl"
        onClick={(e) => e.stopPropagation()}
      >
        {/* 头部 */}
        <div className="flex h-12 shrink-0 items-center justify-between border-b border-[var(--border)] px-5">
          <div className="flex min-w-0 items-center gap-2.5">
            <Icon name="history" size={16} className="text-[var(--accent)]" />
            <span className="truncate text-sm font-semibold">历史版本 · {meta?.title ?? '未知章节'}</span>
            <span className="shrink-0 rounded-full bg-[var(--accent-soft)] px-2 py-0.5 text-[10px] font-medium text-[var(--accent)]">
              {backups ? `${backups.length} 份备份` : '加载中…'}
            </span>
          </div>
          <button
            onClick={closeHistory}
            title="关闭（Esc 退出沉浸模式之外的面板）"
            className="flex h-7 w-7 items-center justify-center rounded-md text-[var(--dim)] transition-colors hover:bg-[var(--panel2)] hover:text-[var(--text)]"
          >
            ✕
          </button>
        </div>

        {error && <p className="px-5 pt-3 text-xs text-red-500">{error}</p>}

        {/* 主体：左列表 + 右预览 */}
        <div className="flex min-h-0 flex-1">
          <div className="w-72 shrink-0 overflow-y-auto border-r border-[var(--border)] p-3">
            {backups === null && <p className="px-2 py-3 text-xs text-[var(--dim)]">读取备份列表…</p>}
            {backups?.length === 0 && (
              <p className="px-2 py-6 text-center text-xs leading-relaxed text-[var(--dim)] opacity-80">
                暂无历史版本
                <br />
                保存与生成时会自动滚动备份（每章保留最近 5 份）
              </p>
            )}
            {backups?.map((b) => (
              <div
                key={b.fileName}
                className={`group mb-1.5 flex items-center justify-between rounded-lg border px-3 py-2 transition-colors ${
                  preview?.fileName === b.fileName
                    ? 'border-[var(--accent)] bg-[var(--accent-soft)]'
                    : 'border-[var(--border)] bg-[var(--panel2)] hover:border-[var(--accent)]'
                }`}
              >
                <button onClick={() => void openPreview(b.fileName)} className="min-w-0 flex-1 text-left">
                  <span className="block truncate text-xs tabular-nums">{fmtTs(b.timestamp)}</span>
                  <span className="text-[10px] tabular-nums text-[var(--dim)]">{b.wordCount.toLocaleString()} 字</span>
                </button>
                <button
                  onClick={() => void restore(b.fileName)}
                  disabled={restoring !== null}
                  title="恢复此版（当前正文会先自动备份）"
                  className="ml-2 shrink-0 rounded-md px-2 py-1 text-[10px] font-medium text-[var(--accent)] transition-opacity hover:bg-[var(--panel)] disabled:opacity-40"
                >
                  {restoring === b.fileName ? '恢复中…' : '恢复此版'}
                </button>
              </div>
            ))}
          </div>

          <div className="min-w-0 flex-1 overflow-y-auto p-5">
            {previewLoading && <p className="text-xs text-[var(--dim)]">读取备份正文…</p>}
            {!previewLoading && !preview && (
              <p className="mt-10 text-center text-xs text-[var(--dim)] opacity-70">
                点击左侧任一版本进行只读预览
              </p>
            )}
            {!previewLoading && preview && (
              <>
                <p className="mb-3 text-[11px] text-[var(--dim)]">
                  预览 {fmtTs(preview.timestamp)} · {wordCount(preview.text).toLocaleString()} 字（只读）
                </p>
                <pre className="whitespace-pre-wrap break-words font-sans text-sm leading-relaxed text-[var(--text)]">
                  {preview.text}
                </pre>
              </>
            )}
          </div>
        </div>
      </div>
    </div>
  )
}
