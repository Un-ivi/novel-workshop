import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useStore } from '../store'
import { Icon } from './Common'
import type { AiMode } from '../shared/types'

const MODES: { key: AiMode; label: string; icon: string; needSel: boolean }[] = [
  { key: 'continue', label: '续写', icon: '✒️', needSel: false },
  { key: 'polish', label: '润色', icon: '✨', needSel: true },
  { key: 'expand', label: '扩写', icon: '🌱', needSel: true }
]

/**
 * v4.4.2：手机端 AI 悬浮窗（替代原来的底部 AI 二级页）。
 * 不铺满屏幕、不遮住整段正文；可在窗内点段落直接选中，再润色 / 扩写。
 */
export default function AiFloat({ open, onClose }: { open: boolean; onClose: () => void }) {
  const story = useStore((s) => s.story)
  const content = useStore((s) => s.content)
  const config = useStore((s) => s.config)
  const aiRunning = useStore((s) => s.aiRunning)
  const aiMode = useStore((s) => s.aiMode)
  const aiBuffer = useStore((s) => s.aiBuffer)
  const aiError = useStore((s) => s.aiError)
  const aiPreview = useStore((s) => s.aiPreview)
  const selStart = useStore((s) => s.selStart)
  const selEnd = useStore((s) => s.selEnd)
  const runAi = useStore((s) => s.runAi)
  const stopAi = useStore((s) => s.stopAi)
  const applyAiPreview = useStore((s) => s.applyAiPreview)
  const discardAiPreview = useStore((s) => s.discardAiPreview)
  const setSelection = useStore((s) => s.setSelection)
  const setCursor = useStore((s) => s.setCursor)
  const setView = useStore((s) => s.setView)
  const [instruction, setInstruction] = useState('')
  const preRef = useRef<HTMLDivElement>(null)
  /** 拖拽后的位置（null = 默认右上角） */
  const [pos, setPos] = useState<{ left: number; top: number } | null>(null)
  /** 键盘弹出后按可见高度收缩窗口，避免输入框被顶到屏幕外 */
  const [maxH, setMaxH] = useState<number | null>(null)
  const panelRef = useRef<HTMLDivElement>(null)

  /**
   * 把窗口夹在「当前可见区域」内：键盘弹出后 visualViewport 会收缩，
   * 不夹紧的话窗口下半部分（含指令输入框）会被键盘盖住。
   */
  const clampPanel = useCallback(() => {
    setPos((p) => {
      if (!p) return p
      const el = panelRef.current
      if (!el) return p
      const vv = window.visualViewport
      const visW = vv ? vv.width : window.innerWidth
      const visBottom = vv ? vv.offsetTop + vv.height : window.innerHeight
      const maxTop = Math.max(56, visBottom - el.offsetHeight - 8)
      return {
        left: Math.min(Math.max(p.left, 8), Math.max(8, visW - el.offsetWidth - 8)),
        top: Math.min(Math.max(p.top, 56), maxTop)
      }
    })
  }, [])

  useEffect(() => {
    const vv = window.visualViewport
    const sync = () => {
      if (vv) {
        setMaxH(Math.min(Math.round(window.innerHeight * 0.7), Math.max(220, Math.round(vv.height) - 72)))
      }
      clampPanel()
    }
    sync()
    vv?.addEventListener('resize', sync)
    vv?.addEventListener('scroll', sync)
    return () => {
      vv?.removeEventListener('resize', sync)
      vv?.removeEventListener('scroll', sync)
    }
  }, [clampPanel])

  /** 按住标题栏拖动悬浮窗；按钮/输入框区域不触发拖动，避免吞掉点击 */
  const startDrag = (e: React.PointerEvent<HTMLDivElement>) => {
    if ((e.target as HTMLElement).closest('button, input, textarea')) return
    const el = panelRef.current
    if (!el) return
    e.preventDefault()
    const r = el.getBoundingClientRect()
    const dx = e.clientX - r.left
    const dy = e.clientY - r.top
    const sx = e.clientX
    const sy = e.clientY
    let moved = false
    const onMove = (ev: PointerEvent) => {
      // 3px 死区：轻点标题栏不会被当成拖动
      if (!moved && (Math.abs(ev.clientX - sx) > 3 || Math.abs(ev.clientY - sy) > 3)) moved = true
      if (!moved) return
      const vv = window.visualViewport
      const visW = vv ? vv.width : window.innerWidth
      const visBottom = vv ? vv.offsetTop + vv.height : window.innerHeight
      // 按整窗高度夹紧：拖到底时输入框仍留在屏幕内
      const maxTop = Math.max(56, visBottom - r.height - 8)
      const maxLeft = Math.max(8, visW - r.width - 8)
      setPos({
        left: Math.min(Math.max(ev.clientX - dx, 8), maxLeft),
        top: Math.min(Math.max(ev.clientY - dy, 56), maxTop)
      })
    }
    const onUp = () => {
      window.removeEventListener('pointermove', onMove)
      window.removeEventListener('pointerup', onUp)
      window.removeEventListener('pointercancel', onUp)
    }
    window.addEventListener('pointermove', onMove)
    window.addEventListener('pointerup', onUp)
    window.addEventListener('pointercancel', onUp)
  }

  const hasSel = selStart !== null && selEnd !== null && selStart < selEnd

  /** 正文按段落切分，供窗内点选（最多 300 段，避免超长书卡顿） */
  const paragraphs = useMemo(() => {
    const out: { start: number; end: number; text: string }[] = []
    const re = /[^\n]+/g
    let m: RegExpExecArray | null
    while ((m = re.exec(content))) {
      const text = m[0].trim()
      if (text) out.push({ start: m.index, end: m.index + m[0].length, text })
      if (out.length >= 300) break
    }
    return out
  }, [content])

  useEffect(() => {
    if (preRef.current) preRef.current.scrollTop = preRef.current.scrollHeight
  }, [aiBuffer])

  if (!open) return null

  const run = (mode: AiMode) => {
    const def = MODES.find((x) => x.key === mode)!
    if (def.needSel && !hasSel) return
    void runAi(mode, def.needSel ? instruction : undefined)
  }

  return (
    <div
      ref={panelRef}
      className={`animate-scale fixed z-50 flex max-h-[70vh] w-[calc(100vw-1.5rem)] max-w-[340px] flex-col overflow-hidden rounded-2xl border border-[var(--border)] bg-[var(--panel)] shadow-2xl lg:hidden ${
        pos ? '' : 'right-3 top-14'
      }`}
      style={{ maxHeight: maxH ?? undefined, ...(pos ? { left: pos.left, top: pos.top } : {}) }}
    >
      <div
        onPointerDown={startDrag}
        style={{ touchAction: 'none' }}
        className="flex h-10 shrink-0 cursor-grab touch-none items-center justify-between border-b border-[var(--border)] px-3 active:cursor-grabbing"
      >
        <span className="flex items-center gap-1.5 text-xs font-semibold tracking-wide text-[var(--dim)]">
          <Icon name="spark" size={13} className="text-[var(--accent)]" /> AI 助手
        </span>
        <div className="flex items-center gap-2">
          {config?.apiKey ? (
            <span className="flex items-center gap-1 text-[10px] text-[var(--dim)]">
              <span className="h-1.5 w-1.5 rounded-full bg-emerald-400" />
              {config.model}
            </span>
          ) : (
            <button onClick={() => setView('settings')} className="text-[10px] text-[var(--accent)] underline-offset-2">
              未配置 → 去设置
            </button>
          )}
          <button
            onClick={onClose}
            aria-label="关闭 AI 悬浮窗"
            className="flex h-7 w-7 items-center justify-center rounded-lg text-sm text-[var(--dim)] active:scale-95"
          >
            ✕
          </button>
        </div>
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto p-3">
        {!config?.apiKey ? (
          <div className="rounded-xl border border-dashed border-[var(--accent)] bg-[var(--accent-soft)] p-3 text-xs leading-relaxed">
            <p className="font-semibold text-[var(--accent)]">⚠️ 先配置模型</p>
            <p className="mt-1.5 text-[var(--dim)]">到「设置」里选一家模型服务商、填上 API Key 就能用。</p>
            <button
              onClick={() => setView('settings')}
              className="btn-grad mt-2.5 w-full rounded-lg py-2 text-xs font-semibold text-white"
            >
              去设置 API Key
            </button>
          </div>
        ) : (
          <>
            {/* 模式 */}
            <div className="mb-3 flex gap-2">
              {MODES.map((m) => {
                const disabled = aiRunning || (m.needSel && !hasSel)
                return (
                  <button
                    key={m.key}
                    onClick={() => run(m.key)}
                    disabled={disabled}
                    title={m.needSel && !hasSel ? '先点下面的一段正文选中它' : m.label}
                    className={`flex flex-1 flex-col items-center gap-0.5 rounded-xl border py-2 text-xs font-medium transition-all active:scale-95 disabled:opacity-40 ${
                      m.needSel && !hasSel
                        ? 'border-dashed border-[var(--border)] text-[var(--dim)]'
                        : 'border-[var(--border)] bg-[var(--panel2)] text-[var(--text)] hover:border-[var(--accent)] hover:text-[var(--accent)]'
                    }`}
                  >
                    <span className="text-sm">{m.icon}</span>
                    {m.label}
                  </button>
                )
              })}
            </div>

            {/* 段落选择 */}
            <div className="mb-1 flex items-center justify-between text-[10px] text-[var(--dim)]">
              <span>点一段选中，再点润色 / 扩写</span>
              <span>{paragraphs.length} 段</span>
            </div>
            <div className="mb-3 max-h-44 space-y-1 overflow-y-auto rounded-lg border border-[var(--border)] bg-[var(--panel2)] p-1">
              {paragraphs.length === 0 && <p className="px-2 py-3 text-[11px] text-[var(--dim)]">本章还没有正文。</p>}
              {paragraphs.map((p, i) => {
                const selected = selStart === p.start && selEnd === p.end
                return (
                  <button
                    key={p.start}
                    onClick={() => {
                      setSelection(p.start, p.end)
                      setCursor(p.end)
                    }}
                    className={`flex w-full items-start gap-2 rounded-md px-2 py-1.5 text-left text-[11px] leading-snug transition-colors ${
                      selected ? 'bg-[var(--accent-soft)] font-medium text-[var(--accent)]' : 'text-[var(--text)] hover:bg-[var(--panel)]'
                    }`}
                  >
                    <span className="shrink-0 tabular-nums text-[10px] text-[var(--dim)]">{i + 1}</span>
                    <span className="line-clamp-2 min-w-0 flex-1">{p.text}</span>
                  </button>
                )
              })}
            </div>

            {hasSel && !aiRunning && !aiPreview && (
              <input
                value={instruction}
                onChange={(e) => setInstruction(e.target.value)}
                onFocus={(e) => {
                  const input = e.currentTarget
                  // 等键盘动画结束再夹紧并滚动，确保输入框露在键盘上方
                  window.setTimeout(() => {
                    clampPanel()
                    input.scrollIntoView({ block: 'nearest' })
                  }, 280)
                }}
                placeholder="这次想怎么改？（可选）"
                className="mb-3 h-8 w-full rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-2.5 text-xs outline-none placeholder:text-[var(--dim)] focus:border-[var(--accent)]"
              />
            )}

            {aiRunning && (
              <div className="mb-3 rounded-xl border border-[var(--accent)] bg-[var(--accent-soft)] p-2.5">
                <div className="mb-1.5 flex items-center justify-between text-[11px] font-medium text-[var(--accent)]">
                  <span className="flex items-center gap-1.5">
                    <span className="save-dot" />
                    {MODES.find((m) => m.key === aiMode)?.label ?? 'AI'} 生成中…
                  </span>
                  <button onClick={() => stopAi()} className="rounded px-1.5 py-0.5 hover:bg-[var(--panel)]">
                    停止
                  </button>
                </div>
                <div ref={preRef} className="editor-area max-h-32 overflow-y-auto whitespace-pre-wrap text-[12px] leading-relaxed">
                  {aiBuffer || '正在思考…'}
                </div>
              </div>
            )}

            {aiPreview && !aiRunning && (
              <div className="mb-3 rounded-xl border border-[var(--accent)] bg-[var(--panel2)] p-2.5">
                <div className="mb-1.5 flex items-center justify-between text-[11px] font-semibold text-[var(--accent)]">
                  <span>{aiPreview.mode === 'polish' ? '润色' : '扩写'}结果 · 待确认</span>
                  <span className="text-[10px] font-normal text-[var(--dim)]">{aiPreview.text.length} 字</span>
                </div>
                <div className="max-h-36 overflow-y-auto whitespace-pre-wrap rounded-lg bg-[var(--panel)] p-2 text-[12px] leading-relaxed">
                  {aiPreview.text}
                </div>
                <div className="mt-2 flex gap-2">
                  <button onClick={applyAiPreview} className="btn-grad flex-1 rounded-lg py-1.5 text-xs font-semibold text-white active:scale-95">
                    采用
                  </button>
                  <button
                    onClick={discardAiPreview}
                    className="flex-1 rounded-lg border border-[var(--border)] py-1.5 text-xs text-[var(--dim)] active:scale-95"
                  >
                    放弃
                  </button>
                </div>
              </div>
            )}

            {aiError && (
              <div className="rounded-xl border border-red-300 bg-red-50 p-2.5 text-[11px] leading-relaxed text-red-600">
                <p className="font-semibold">生成失败</p>
                <p className="mt-1 break-all">{aiError}</p>
              </div>
            )}
          </>
        )}
      </div>

      <div className="shrink-0 border-t border-[var(--border)] px-3 py-1.5 text-center text-[10px] text-[var(--dim)]">
        {story?.title} · AI 产出可改可弃
      </div>
    </div>
  )
}
