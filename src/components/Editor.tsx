import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useStore, wordCount, AUTOSAVE_DELAY } from '../store'
import { readText as clipReadText, writeText as clipWriteText } from '@tauri-apps/plugin-clipboard-manager'
import { Icon } from './Common'
import DiffPanel from './DiffPanel'

/** 中间：纯文本编辑器 + 自动保存 + 字数统计 + AI 入口 */
export default function Editor() {
  const story = useStore((s) => s.story)
  const chapterId = useStore((s) => s.chapterId)
  const content = useStore((s) => s.content)
  const savedContent = useStore((s) => s.savedContent)
  const saving = useStore((s) => s.saving)
  const memoryBusy = useStore((s) => s.memoryBusy)
  const refreshCurrentMemory = useStore((s) => s.refreshCurrentMemory)
  // v4.4：本章有正文但没有剧情档案时，把「刷新记忆」做成提示态
  const chapterMeta = useStore((s) => s.story?.volumes.flatMap((v) => v.chapters).find((c) => c.id === s.chapterId))
  const summaryMissing = !!content.trim() && !chapterMeta?.summary?.trim()
  const lastSavedAt = useStore((s) => s.lastSavedAt)
  const titleDraft = useStore((s) => s.titleDraft)
  const fontSize = useStore((s) => s.fontSize)
  const focusMode = useStore((s) => s.focusMode)
  const setFocusMode = useStore((s) => s.setFocusMode)
  const aiRunning = useStore((s) => s.aiRunning)
  const aiMode = useStore((s) => s.aiMode)
  const genRunning = useStore((s) => s.genState.running)
  const setContent = useStore((s) => s.setContent)
  const setTitleDraft = useStore((s) => s.setTitleDraft)
  const commitTitle = useStore((s) => s.commitTitle)
  const persist = useStore((s) => s.persist)
  const runAi = useStore((s) => s.runAi)
  const stopAi = useStore((s) => s.stopAi)
  const showToast = useStore((s) => s.showToast)
  const aiPreview = useStore((s) => s.aiPreview)
  const applyAiPreview = useStore((s) => s.applyAiPreview)
  const discardAiPreview = useStore((s) => s.discardAiPreview)
  const openHistory = useStore((s) => s.openHistory)
  const setCursor = useStore((s) => s.setCursor)
  const setSelection = useStore((s) => s.setSelection)
  /* v4.4.1：选中正文后直接给「润色 / 扩写」入口，手机上不必再翻二级 AI 面板 */
  const selStart = useStore((s) => s.selStart)
  const selEnd = useStore((s) => s.selEnd)
  const config = useStore((s) => s.config)
  const hasSelection = selStart !== null && selEnd !== null && selStart < selEnd
  const selectedChars = hasSelection ? selEnd! - selStart! : 0
  /** 选区浮层位置（屏幕坐标；null = 不显示）。可拖动，拖动后不再自动跟随 */
  const [tipPos, setTipPos] = useState<{ top: number; left: number } | null>(null)
  /** 用户手动拖过浮层后，选区变化前不再自动吸附 */
  const tipDragged = useRef(false)
  const tipRef = useRef<HTMLDivElement>(null)
  /** 阅读态滚动容器：AI 续写时自动跟到最新文字 */
  const readRef = useRef<HTMLDivElement>(null)
  /** 进入编辑前的窗口高度：键盘收起后据此退回阅读态 */
  const baseHeightRef = useRef(0)
  /** v4.4.2：手机端默认只读，双击正文才进入编辑并唤起键盘，避免误触 */
  const [editMode, setEditMode] = useState(false)
  const lastTapRef = useRef(0)
  const isMobile = typeof window !== 'undefined' && window.matchMedia('(max-width: 1023px)').matches
  const quickAi = (mode: 'polish' | 'expand') => {
    // 未配置 Key 时给明确提示，不再静默失败
    if (!config?.apiKey) {
      showToast('请先在「设置 → AI 服务商」填写 API Key')
      return
    }
    void runAi(mode)
    // 保留选区：生成期间持续高亮这段文字，直到结果出来
    setTipPos(null)
    showToast(mode === 'polish' ? 'AI 正在润色这段…' : 'AI 正在扩写这段…')
  }
  const taRef = useRef<HTMLTextAreaElement>(null)
  // v2.4：初稿 vs 终稿对比面板（只读；只在当前章存在 meta.draft 时开放入口）
  const [diffOpen, setDiffOpen] = useState(false)
  const draft = useMemo(() => {
    if (!story || !chapterId) return null
    return story.volumes.flatMap((v) => v.chapters).find((c) => c.id === chapterId)?.draft ?? null
  }, [story, chapterId])
  const chapterTitle = useMemo(() => {
    if (!story || !chapterId) return ''
    return story.volumes.flatMap((v) => v.chapters).find((c) => c.id === chapterId)?.title ?? ''
  }, [story, chapterId])

  /** 阅读态按段落渲染：长按选段用自制菜单，不触发系统选择栏与键盘 */
  const paragraphs = useMemo(() => {
    const out: { start: number; end: number; text: string }[] = []
    const re = /[^\n]+/g
    let m: RegExpExecArray | null
    while ((m = re.exec(content))) {
      const raw = m[0]
      const lead = raw.length - raw.trimStart().length
      const text = raw.trim()
      if (!text) continue
      const start = m.index + lead
      out.push({ start, end: start + text.length, text })
    }
    return out
  }, [content])
  const selectedText = hasSelection ? content.slice(selStart!, selEnd!) : ''

  // 防抖自动保存：停笔 0.8 秒落盘
  // v2.3（R2）：流水线运行期间跳过自动保存——编辑器缓冲是流水线落盘前的旧内容，
  // 自动保存会把刚生成的新章正文覆盖回旧稿
  useEffect(() => {
    if (!chapterId || content === savedContent || genRunning) return
    const timer = setTimeout(() => void persist(), AUTOSAVE_DELAY)
    return () => clearTimeout(timer)
  }, [content, savedContent, chapterId, genRunning, persist])

  // 安卓 WebView 里 textarea 的 select 事件不稳定（拖动手柄常不触发），
  // 这里统一用 selectionchange 同步选区
  const selRange = useRef<{ start: number; end: number } | null>(null)

  /** 把浮层夹在可视区域内（拖动、键盘弹出时共用） */
  const clampTip = useCallback((p: { top: number; left: number }) => {
    const vv = window.visualViewport
    const visTop = vv ? vv.offsetTop : 0
    const visBottom = vv ? vv.offsetTop + vv.height : window.innerHeight
    const visWidth = vv ? vv.width : window.innerWidth
    const w = 360
    const h = 38
    return {
      top: Math.min(Math.max(p.top, visTop + 8), Math.max(visTop + 8, visBottom - h - 8)),
      left: Math.min(Math.max(p.left, 8), Math.max(8, visWidth - w - 8))
    }
  }, [])

  /**
   * 只从「⠿」手柄开始拖动，按钮区域保持纯点击：
   * 不设 pointer capture，避免拖动手势把按钮的 click 吞掉。
   */
  const startTipDrag = useCallback(
    (e: React.PointerEvent<HTMLSpanElement>) => {
      e.preventDefault()
      e.stopPropagation()
      const el = tipRef.current
      if (!el) return
      const r = el.getBoundingClientRect()
      const dx = e.clientX - r.left
      const dy = e.clientY - r.top
      const sx = e.clientX
      const sy = e.clientY
      let moved = false
      const onMove = (ev: PointerEvent) => {
        if (!moved && (Math.abs(ev.clientX - sx) > 4 || Math.abs(ev.clientY - sy) > 4)) moved = true
        if (moved) setTipPos(clampTip({ top: ev.clientY - dy, left: ev.clientX - dx }))
      }
      const onUp = () => {
        window.removeEventListener('pointermove', onMove)
        window.removeEventListener('pointerup', onUp)
        window.removeEventListener('pointercancel', onUp)
        if (moved) tipDragged.current = true
      }
      window.addEventListener('pointermove', onMove)
      window.addEventListener('pointerup', onUp)
      window.addEventListener('pointercancel', onUp)
    },
    [clampTip]
  )
  const placeTip = useCallback((start: number, end: number) => {
    const ta = taRef.current
    if (!ta) return
    const cs = window.getComputedStyle(ta)
    const mirror = document.createElement('div')
    mirror.style.position = 'fixed'
    mirror.style.visibility = 'hidden'
    mirror.style.pointerEvents = 'none'
    mirror.style.top = '0'
    mirror.style.left = '-9999px'
    mirror.style.width = `${ta.clientWidth}px`
    mirror.style.boxSizing = 'border-box'
    mirror.style.fontFamily = cs.fontFamily
    mirror.style.fontSize = cs.fontSize
    mirror.style.fontWeight = cs.fontWeight
    mirror.style.lineHeight = cs.lineHeight
    mirror.style.letterSpacing = cs.letterSpacing
    mirror.style.padding = cs.padding
    mirror.style.whiteSpace = 'pre-wrap'
    mirror.style.wordBreak = 'break-word'
    mirror.textContent = ta.value.slice(0, start)
    const marker = document.createElement('span')
    marker.textContent = '\u200b'
    mirror.appendChild(marker)
    document.body.appendChild(mirror)
    const taRect = ta.getBoundingClientRect()
    const mRect = marker.getBoundingClientRect()
    const baseRect = mirror.getBoundingClientRect()
    document.body.removeChild(mirror)

    const x = taRect.left + (mRect.left - baseRect.left)
    const y = taRect.top + (mRect.top - baseRect.top) - ta.scrollTop
    const lineH = parseFloat(cs.lineHeight) || parseFloat(cs.fontSize) * 1.6 || 24
    if (tipDragged.current) return
    setTipPos(
      clampTip({
        top: y + lineH + 6,
        left: x - 180
      })
    )
  }, [clampTip])

  const syncSelection = useCallback(() => {
    const ta = taRef.current
    if (!ta) return
    // 只读阅读态下长按选区时焦点可能不在正文上，这里放宽判断；但标题等输入框聚焦时必须忽略
    const ae = document.activeElement
    if (ae && ae !== ta && (ae.tagName === 'INPUT' || ae.tagName === 'TEXTAREA')) return
    const start = ta.selectionStart ?? 0
    const end = ta.selectionEnd ?? 0
    setCursor(start)
    setSelection(end > start ? start : null, end > start ? end : null)
    if (end <= start) {
      selRange.current = null
      setTipPos(null)
      return
    }
    const prev = selRange.current
    if (!prev || prev.start !== start || prev.end !== end) tipDragged.current = false
    selRange.current = { start, end }
    placeTip(start, end)
  }, [placeTip, setCursor, setSelection])



  // 键盘弹出/收起、页面被顶起时重新夹紧浮层位置
  useEffect(() => {
    const onViewport = () => {
      if (tipDragged.current) {
        setTipPos((p) => (p ? clampTip(p) : p))
        return
      }
      const r = selRange.current
      if (r) placeTip(r.start, r.end)
    }
    const vv = window.visualViewport
    vv?.addEventListener('resize', onViewport)
    vv?.addEventListener('scroll', onViewport)
    return () => {
      vv?.removeEventListener('resize', onViewport)
      vv?.removeEventListener('scroll', onViewport)
    }
  }, [clampTip, placeTip])

  /** 保持光标所在行在输入法上方可见（键盘弹出/换行时调用） */
  const scrollCaretIntoView = useCallback(() => {
    const ta = taRef.current
    if (!ta || document.activeElement !== ta) return
    const cs = window.getComputedStyle(ta)
    const lineH = parseFloat(cs.lineHeight) || parseFloat(cs.fontSize) * 1.8 || 26
    const caretLine = (ta.value.slice(0, ta.selectionStart ?? 0).match(/\n/g)?.length ?? 0) + 1
    const caretTop = (caretLine - 1) * lineH
    const viewH = ta.clientHeight
    if (caretTop < ta.scrollTop + lineH) {
      ta.scrollTop = Math.max(0, caretTop - lineH)
    } else if (caretTop + lineH * 2 > ta.scrollTop + viewH) {
      ta.scrollTop = caretTop + lineH * 2 - viewH
    }
  }, [])

  // 输入法弹出后 visualViewport 会收缩，此时把光标滚回可见区
  useEffect(() => {
    const vv = window.visualViewport
    const onVV = () => {
      if (document.activeElement === taRef.current) window.setTimeout(scrollCaretIntoView, 60)
    }
    vv?.addEventListener('resize', onVV)
    return () => vv?.removeEventListener('resize', onVV)
  }, [scrollCaretIntoView])

  /** 双击正文才唤起键盘（不是常驻编辑模式） */
  const enterEdit = useCallback(() => {
    if (genRunning || aiRunning) return
    baseHeightRef.current = window.innerHeight
    setEditMode(true)
    // 开始编辑正文时通知外层收起 AI 悬浮窗，避免盖住正在写的段落
    window.dispatchEvent(new Event('nw:editor-editing'))
    const pos = useStore.getState().cursorPos
    // 阅读态下 textarea 并未挂载，等它渲染出来再聚焦定位光标
    window.setTimeout(() => {
      const ta = taRef.current
      if (!ta) return
      ta.selectionStart = ta.selectionEnd = pos
      ta.focus()
      scrollCaretIntoView()
    }, 80)
  }, [aiRunning, genRunning, scrollCaretIntoView])

  /* ---------- 手机阅读态：使用系统原生选中（系统手柄 + 系统菜单） ---------- */
  /** 把原生选区节点映射成正文绝对偏移 */
  const offsetInPara = useCallback((node: Node, offset: number): number | null => {
    let el: HTMLElement | null =
      node.nodeType === Node.TEXT_NODE ? node.parentElement : (node as HTMLElement)
    while (el && el !== readRef.current && el.dataset?.paraStart === undefined) el = el.parentElement
    if (!el || el === readRef.current || el.dataset.paraStart === undefined) return null
    const r = document.createRange()
    r.setStart(el, 0)
    r.setEnd(node, offset)
    return Number(el.dataset.paraStart) + r.toString().length
  }, [])

  /** 原生选区变化后同步高亮与浮条位置 */
  const syncReadSelection = useCallback(() => {
    const root = readRef.current
    const sel = window.getSelection()
    if (!root || !sel || sel.rangeCount === 0) return
    if (sel.isCollapsed) {
      if (selRange.current) {
        selRange.current = null
        setSelection(null, null)
        setTipPos(null)
      }
      return
    }
    const range = sel.getRangeAt(0)
    if (!root.contains(range.commonAncestorContainer)) return
    const s = offsetInPara(range.startContainer, range.startOffset)
    const e = offsetInPara(range.endContainer, range.endOffset)
    if (s === null || e === null || e - s < 1) return
    setSelection(s, e)
    selRange.current = { start: s, end: e }
    const rect = range.getBoundingClientRect()
    setTipPos(clampTip({ top: rect.bottom + 8, left: rect.left }))
  }, [clampTip, offsetInPara, setSelection])

  const tapParagraph = () => {
    const now = Date.now()
    if (now - lastTapRef.current < 300) {
      lastTapRef.current = 0
      enterEdit()
      return
    }
    lastTapRef.current = now
  }

  // 阅读态用系统原生选区，编辑态用 textarea 选区
  useEffect(() => {
    const onSel = () => {
      if (isMobile && !editMode && readRef.current) syncReadSelection()
      else syncSelection()
    }
    document.addEventListener('selectionchange', onSel)
    return () => document.removeEventListener('selectionchange', onSel)
  }, [isMobile, editMode, syncReadSelection, syncSelection])

  /** 自制复制：优先用 Tauri 剪贴板，非 Tauri 环境回退浏览器 API */
  const copySelection = async () => {
    if (!selectedText) return
    try {
      await clipWriteText(selectedText)
      showToast('已复制')
      return
    } catch {
      /* 回退浏览器剪贴板 */
    }
    try {
      await navigator.clipboard.writeText(selectedText)
      showToast('已复制')
    } catch {
      const tmp = document.createElement('textarea')
      tmp.value = selectedText
      tmp.style.position = 'fixed'
      tmp.style.opacity = '0'
      document.body.appendChild(tmp)
      tmp.select()
      try {
        document.execCommand('copy')
        showToast('已复制')
      } catch {
        showToast('复制失败')
      }
      document.body.removeChild(tmp)
    }
  }

  /** 自制粘贴：替换当前选中段落 */
  const pasteSelection = async () => {
    if (!hasSelection) return
    let text = ''
    try {
      text = await clipReadText()
    } catch {
      try {
        text = await navigator.clipboard.readText()
      } catch {
        showToast('无法读取剪贴板')
        return
      }
    }
    if (!text) {
      showToast('剪贴板为空')
      return
    }
    const start = selStart!
    const end = selEnd!
    setContent(content.slice(0, start) + text + content.slice(end))
    setCursor(start + text.length)
    setSelection(null, null)
    selRange.current = null
    setTipPos(null)
    showToast('已粘贴')
  }

  // 键盘收起（返回键）后自动退回阅读态，避免继续误触
  useEffect(() => {
    const vv = window.visualViewport
    if (!vv) return
    const onResize = () => {
      if (editMode && vv.height >= baseHeightRef.current - 100) setEditMode(false)
    }
    vv.addEventListener('resize', onResize)
    return () => vv.removeEventListener('resize', onResize)
  }, [editMode])

  // 续写时阅读态自动跟到底部
  useEffect(() => {
    if (!aiRunning) return
    const el = readRef.current
    if (el) el.scrollTop = el.scrollHeight
  }, [content, aiRunning])

  // 润色/扩写结果就绪后清空选区，避免高亮停留在旧位置上
  useEffect(() => {
    if (aiPreview) {
      setSelection(null, null)
      selRange.current = null
    }
  }, [aiPreview, setSelection])

  /* 顶部「⋯」菜单动作（历史版本 / 刷新记忆 / 对比初稿） */
  useEffect(() => {
    const onAct = (e: Event) => {
      const act = (e as CustomEvent<string>).detail
      if (act === 'history' && chapterId) openHistory(chapterId)
      else if (act === 'memory') void refreshCurrentMemory(true)
      else if (act === 'diff' && draft) setDiffOpen(true)
    }
    window.addEventListener('nw:editor-action', onAct)
    return () => window.removeEventListener('nw:editor-action', onAct)
  }, [chapterId, draft, openHistory, refreshCurrentMemory])

  // AI 流式写入时保持光标跟随插入点
  useEffect(() => {
    if (!aiRunning || !taRef.current) return
    const pos = useStore.getState().cursorPos
    taRef.current.selectionStart = taRef.current.selectionEnd = pos
  }, [content, aiRunning])

  if (!story) return null

  if (!chapterId) {
    return (
      <div className="flex min-w-0 flex-1 items-center justify-center">
        <div className="animate-scale text-center">
          <div className="float-soft text-5xl">✍️</div>
          <p className="mt-5 text-sm text-[var(--dim)]">
            从章节目录选一章，或点目录里的「＋」新建第一章
          </p>
        </div>
      </div>
    )
  }

  const dirty = content !== savedContent
  const live = wordCount(content)
  const fmtTime = (iso: string) => {
    const d = new Date(iso)
    return `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`
  }

  return (
    <main key={chapterId} className="animate-fade flex min-w-0 flex-1 flex-col bg-[var(--bg)]">
      {/* 居中阅读栏（长文更舒适） */}
      <div className="relative mx-auto flex min-h-0 w-full max-w-[760px] flex-1 flex-col px-4 md:px-8">
        {/* 章节标题 */}
        <div className="title-group px-2 pt-6 md:pt-10">
          <input
            value={titleDraft}
            onChange={(e) => setTitleDraft(e.target.value)}
            onBlur={() => void commitTitle()}
            onKeyDown={(e) => e.key === 'Enter' && e.currentTarget.blur()}
            placeholder="章节标题"
            readOnly={genRunning}
            style={{ fontSize: Math.round(fontSize * 1.55) }}
            className="editor-area w-full bg-transparent font-bold tracking-wide outline-none placeholder:text-[var(--dim)] placeholder:opacity-50"
          />
          <div className="relative mt-3 h-px w-full bg-[var(--border)]">
            <span className="title-line absolute inset-x-0 top-[-0.5px]" />
          </div>
        </div>

        {/* 正文：手机默认阅读态（长按选段），双击才切到可编辑 textarea */}
        {isMobile && !editMode ? (
          <div
            ref={readRef}
            onScroll={() => {
              if (selRange.current) syncReadSelection()
            }}
            className="editor-area min-h-0 flex-1 overflow-y-auto overflow-x-hidden px-2 py-5 md:py-7"
            style={{ fontSize }}
          >
            {paragraphs.length === 0 ? (
              <p className="leading-relaxed text-[var(--dim)] opacity-60">双击空白处开始写这一章……</p>
            ) : (
              paragraphs.map((p) => {
                const working =
                  selStart !== null && selEnd !== null && p.start < selEnd && p.end > selStart && aiRunning
                return (
                  <p
                    key={p.start}
                    data-para-start={p.start}
                    onClick={() => tapParagraph()}
                    className={`mb-4 whitespace-pre-wrap break-words leading-relaxed transition-colors ${
                      working ? 'animate-pulse rounded-lg bg-[var(--accent-soft)] px-1' : ''
                    }`}
                  >
                    {p.text}
                  </p>
                )
              })
            )}
            {aiRunning && (
              <p className="mb-4 select-none animate-pulse text-xs text-[var(--accent)] opacity-80">
                ✦ 正在续写…
              </p>
            )}
            {/* 正文末尾空白：双击进入写作 */}
            <div
              className="min-h-[35vh] select-none"
              onClick={() => {
                const now = Date.now()
                if (now - lastTapRef.current < 300) {
                  lastTapRef.current = 0
                  enterEdit()
                } else {
                  lastTapRef.current = now
                }
              }}
            />
          </div>
        ) : (
          <textarea
            ref={taRef}
            value={content}
            onChange={(e) => setContent(e.target.value)}
            onSelect={syncSelection}
            onTouchEnd={syncSelection}
            onPointerUp={syncSelection}
            onKeyUp={() => {
              syncSelection()
              scrollCaretIntoView()
            }}
            onBlur={() => {
              lastTapRef.current = 0
              window.setTimeout(() => {
                if (document.activeElement !== taRef.current) setEditMode(false)
              }, 160)
            }}
            placeholder={isMobile ? '开始写这一章……' : '从这里开始写……'}
            spellCheck={false}
            readOnly={genRunning || aiRunning}
            style={{ fontSize }}
            className="editor-area min-h-0 w-full flex-1 resize-none overflow-x-hidden bg-transparent px-2 py-5 text-[var(--text)] placeholder:text-[var(--dim)] placeholder:opacity-50 md:py-7"
          />
        )}
        {/* 阅读态提示：双击才进入编辑，单击只滚动/阅读 */}
        {isMobile && !editMode && !aiRunning && !genRunning && content.trim() && (
          <div className="pointer-events-none absolute bottom-2 left-1/2 z-10 -translate-x-1/2 whitespace-nowrap rounded-full bg-[var(--panel)]/90 px-3 py-1 text-[10px] text-[var(--dim)] shadow-sm">
            双击正文开始编辑
          </div>
        )}
        {genRunning && (
          <div className="pointer-events-none absolute left-1/2 top-4 z-10 -translate-x-1/2 rounded-full border border-[var(--border)] bg-[var(--panel)] px-4 py-1.5 text-xs font-medium text-[var(--accent)] shadow-md">
            ⚙️ 流水线生成中，编辑器已锁定（防止旧缓冲覆盖新章节）
          </div>
        )}
      </div>

      {/* 状态栏（仅桌面：手机端把按钮移到顶部菜单，正文占满） */}
      <footer className="glass hidden h-10 shrink-0 items-center justify-between gap-3 border-t border-[var(--border)] px-3 text-xs text-[var(--dim)] md:flex md:px-4">
        <div className="flex min-w-0 items-center gap-2 overflow-x-auto md:gap-3">
          {focusMode && (
            <button
              onClick={() => setFocusMode(false)}
              className="flex items-center gap-1 rounded-md px-2 py-1 transition-colors hover:bg-[var(--panel2)] hover:text-[var(--text)]"
            >
              <Icon name="minimize" size={12} /> 退出沉浸（Esc）
            </button>
          )}
          {/* AI 续写：光标处流式生成（Ctrl+Enter） */}
          <button
            onClick={() => void runAi('continue')}
            disabled={aiRunning}
            title="AI 续写 · 光标处流式生成（Ctrl+Enter）"
            className="flex shrink-0 items-center gap-1.5 rounded-full border border-[var(--border)] px-3 py-1 transition-all hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:cursor-not-allowed disabled:opacity-50"
          >
            <Icon name="spark" size={12} className={aiRunning ? 'animate-pulse text-[var(--accent)]' : 'text-[var(--accent)]'} />
            {aiRunning ? '生成中…' : 'AI 续写'}
            <kbd className="hidden rounded bg-[var(--panel2)] px-1 text-[9px] text-[var(--dim)] sm:inline">Ctrl↵</kbd>
          </button>
          {/* 历史版本：滚动备份列表 + 只读预览 + 恢复 */}
          <button
            onClick={() => openHistory(chapterId)}
            disabled={aiRunning}
            title="历史版本（保存/生成时自动备份，每章保留最近 5 份）"
            className="flex shrink-0 items-center gap-1.5 rounded-full border border-[var(--border)] px-3 py-1 transition-all hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:cursor-not-allowed disabled:opacity-50"
          >
            <Icon name="history" size={12} />
            历史版本
          </button>
          {/* v4.4：手动写作也维护记忆——重新生成剧情档案并同步人物状态 */}
          <button
            onClick={() => void refreshCurrentMemory(true)}
            disabled={aiRunning || genRunning || memoryBusy || !content.trim()}
            title={
              summaryMissing
                ? '本章还没有剧情档案，点击生成（Ctrl+Shift+M）'
                : '重新生成剧情档案并更新人物状态，后续章节的前情更准确（Ctrl+Shift+M）'
            }
            className={`flex shrink-0 items-center gap-1.5 rounded-full border px-3 py-1 transition-all disabled:cursor-not-allowed disabled:opacity-50 ${
              summaryMissing
                ? 'border-[var(--accent)]/50 text-[var(--accent)] hover:bg-[var(--accent-soft)]'
                : 'border-[var(--border)] hover:border-[var(--accent)] hover:text-[var(--accent)]'
            }`}
          >
            <Icon name="refresh" size={12} className={memoryBusy ? 'animate-spin' : ''} />
            {memoryBusy ? '记忆生成中…' : '刷新记忆'}
          </button>
          {/* v2.4：初稿 vs 终稿对比（仅当流水线保存过 meta.draft 时开放） */}
          <button
            onClick={() => setDiffOpen(true)}
            disabled={!draft || aiRunning}
            title={draft ? '初稿 vs 终稿行级对比（只读）' : '本章没有保存过初稿（流水线生成一章后可用）'}
            className="hidden shrink-0 items-center gap-1.5 rounded-full border border-[var(--border)] px-3 py-1 transition-all hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:cursor-not-allowed disabled:opacity-50 sm:flex"
          >
            <Icon name="book" size={12} />
            对比初稿
          </button>
        </div>

        <div className="flex shrink-0 items-center gap-2 md:gap-4">
          <span className="rounded-full bg-[var(--accent-soft)] px-2.5 py-0.5 font-medium tabular-nums text-[var(--accent)]">
            {live.toLocaleString()} 字
          </span>
          <span className="flex items-center gap-2">
            {saving ? (
              <>
                <span className="save-dot" /> 保存中…
              </>
            ) : dirty ? (
              <>
                <span className="h-[7px] w-[7px] rounded-full bg-[var(--accent-3)] opacity-80" /> 编辑中，未保存
              </>
            ) : lastSavedAt ? (
              <>已保存 {fmtTime(lastSavedAt)}</>
            ) : (
              '已保存'
            )}
          </span>
        </div>
      </footer>

      {/* 选区两端圆点与手柄已移除：阅读态直接使用系统原生选中手柄 */}

      {/* v4.4.2：选中段落浮条（可拖动，位置随手放置） */}
      {hasSelection && tipPos && selRange.current?.start === selStart && selRange.current?.end === selEnd && !aiRunning && !genRunning && (
        <div
          ref={tipRef}
          className="animate-scale fixed z-[60] flex items-center gap-0.5 rounded-full border border-[var(--border)] bg-[var(--panel)]/95 p-1 shadow-[var(--shadow)] backdrop-blur lg:hidden"
          style={{ top: tipPos.top, left: tipPos.left }}
        >
          {/* 拖动手柄：只有这里能拖动，按钮点击不会被手势干扰 */}
          <span
            aria-label="拖动浮条"
            role="button"
            onPointerDown={startTipDrag}
            style={{ touchAction: 'none' }}
            className="flex h-7 w-6 cursor-grab select-none items-center justify-center rounded-full text-[11px] text-[var(--dim)] active:cursor-grabbing"
          >
            ⠿
          </span>
          <button
            onClick={() => void copySelection()}
            className="whitespace-nowrap rounded-full px-2 py-1.5 text-[11px] font-medium text-[var(--dim)] active:scale-95"
          >
            复制
          </button>
          <button
            onClick={() => void pasteSelection()}
            className="whitespace-nowrap rounded-full px-2 py-1.5 text-[11px] font-medium text-[var(--dim)] active:scale-95"
          >
            粘贴
          </button>
          <button
            onClick={() => quickAi('polish')}
            className="flex items-center gap-1 whitespace-nowrap rounded-full bg-[var(--accent-soft)] px-2.5 py-1.5 text-[11px] font-semibold text-[var(--accent)] active:scale-95"
          >
            ✨ 润色
          </button>
          <button
            onClick={() => quickAi('expand')}
            className="flex items-center gap-1 whitespace-nowrap rounded-full bg-[var(--accent-soft)] px-2.5 py-1.5 text-[11px] font-semibold text-[var(--accent)] active:scale-95"
          >
            🌱 扩写
          </button>
          <button
            onClick={() => {
              setTipPos(null)
              setSelection(null, null)
            }}
            aria-label="取消选择"
            className="flex h-7 w-7 shrink-0 items-center justify-center rounded-full text-xs text-[var(--dim)] active:scale-95"
          >
            ✕
          </button>
        </div>
      )}

      {/* v4.4.2：润色/扩写结果就地确认，不自动打开 AI 抽屉 */}
      {aiPreview && (aiPreview.mode === 'polish' || aiPreview.mode === 'expand') && (
        <div className="animate-rise fixed inset-x-3 bottom-[calc(4.5rem+env(safe-area-inset-bottom))] z-[60] rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-3 shadow-[var(--shadow)] lg:hidden">
          <div className="mb-2 flex items-center justify-between text-[11px] text-[var(--dim)]">
            <span>{aiPreview.mode === 'polish' ? '✨ 润色结果' : '🌱 扩写结果'}</span>
            <span>{aiPreview.text.length} 字 · 原文 {selectedChars || aiPreview.selEnd - aiPreview.selStart} 字</span>
          </div>
          <div className="max-h-[28vh] overflow-y-auto whitespace-pre-wrap text-xs leading-relaxed">{aiPreview.text}</div>
          <div className="mt-2.5 flex gap-2">
            <button
              onClick={applyAiPreview}
              className="btn-grad flex-1 rounded-lg py-2 text-xs font-semibold text-white active:scale-95"
            >
              采用并替换
            </button>
            <button
              onClick={discardAiPreview}
              className="flex-1 rounded-lg border border-[var(--border)] py-2 text-xs text-[var(--dim)] active:scale-95"
            >
              放弃
            </button>
          </div>
        </div>
      )}

      {/* 生成中的统一反馈：润色/扩写/续写都能立即看到进度并停止 */}
      {isMobile && aiRunning && (
        <button
          onClick={stopAi}
          className="fixed left-1/2 z-40 flex -translate-x-1/2 items-center gap-2 whitespace-nowrap rounded-full border border-[var(--border)] bg-[var(--panel)]/95 px-3 py-2 text-xs shadow-[var(--shadow)] backdrop-blur"
          style={{ bottom: 'calc(4.5rem + env(safe-area-inset-bottom))' }}
        >
          <span className="animate-pulse text-[var(--accent)]">
            ✦ {aiMode === 'polish' ? '润色中' : aiMode === 'expand' ? '扩写中' : '续写中'}…
          </span>
          <span className="text-[var(--dim)]">点此停止</span>
        </button>
      )}

      {/* 手机端：AI 续写改为右下角小圆钮，尽量少挡正文 */}
      <button
        onClick={() => {
          if (aiRunning) {
            stopAi()
            return
          }
          const st = useStore.getState()
          if (!st.config?.apiKey) {
            showToast('请先在「设置 → AI 服务商」填写 API Key')
            return
          }
          // 独立续写按钮固定接在章节末尾，避免插到上次点击的段落中间
          st.setCursor(st.content.length)
          showToast('AI 正在续写…')
          void runAi('continue')
        }}
        aria-label={aiRunning ? '停止生成' : 'AI 续写'}
        className={`fixed right-3 z-30 flex h-11 w-11 flex-col items-center justify-center rounded-full border border-[var(--border)] bg-[var(--panel)]/85 text-[var(--accent)] shadow-md backdrop-blur transition-transform active:scale-95 lg:hidden ${
          aiRunning ? 'animate-pulse' : ''
        }`}
        style={{ bottom: 'calc(4.75rem + env(safe-area-inset-bottom))' }}
      >
        <Icon name="spark" size={16} />
        <span className="mt-0.5 text-[8px] leading-none">{aiRunning ? '停止' : '续写'}</span>
      </button>

      {/* v2.4：初稿 vs 终稿只读对比（关闭只恢复 UI 状态，不动任何数据） */}
      {draft !== null && (
        <DiffPanel
          open={diffOpen}
          draft={draft}
          current={content}
          chapterTitle={chapterTitle}
          onClose={() => setDiffOpen(false)}
        />
      )}
    </main>
  )
}
