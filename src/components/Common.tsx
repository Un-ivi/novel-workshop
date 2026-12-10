import { useEffect, useRef, useState, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import { useStore } from '../store'
import type { Theme } from '../shared/types'

/**
 * v4.7.6：弹窗统一挂到 body。
 * Android WebView 下，滚动容器上的 transform/overflow 会让内部 `fixed inset-0` 相对容器定位，
 * 导致弹窗跑到列表顶部、用户还得先滑上去才能看到。
 */
export function Portal({ children }: { children: ReactNode }) {
  if (typeof document === 'undefined') return null
  return createPortal(children, document.body)
}

/* ---------- 线性图标（lucide 风格，stroke SVG） ---------- */
const ICON_PATHS: Record<string, ReactNode> = {
  shelf: (
    <>
      <path d="M2 3h6a4 4 0 0 1 4 4v14a3 3 0 0 0-3-3H2z" />
      <path d="M22 3h-6a4 4 0 0 0-4 4v14a3 3 0 0 1 3-3h7z" />
    </>
  ),
  write: (
    <>
      <path d="M12 20h9" />
      <path d="M16.5 3.5a2.12 2.12 0 0 1 3 3L7 19l-4 1 1-4L16.5 3.5z" />
    </>
  ),
  setting: (
    <>
      <path d="M17 21v-2a4 4 0 0 0-4-4H5a4 4 0 0 0-4 4v2" />
      <circle cx="9" cy="7" r="4" />
      <path d="M23 21v-2a4 4 0 0 0-3-3.87" />
      <path d="M16 3.13a4 4 0 0 1 0 7.75" />
    </>
  ),
  outline: (
    <>
      <path d="M8 6h13" />
      <path d="M8 12h13" />
      <path d="M8 18h13" />
      <path d="M3 6h.01" />
      <path d="M3 12h.01" />
      <path d="M3 18h.01" />
    </>
  ),
  stats: (
    <>
      <path d="M12 20V10" />
      <path d="M18 20V4" />
      <path d="M6 20v-4" />
    </>
  ),
  kb: (
    <>
      <ellipse cx="12" cy="5" rx="9" ry="3" />
      <path d="M3 5v14c0 1.66 4 3 9 3s9-1.34 9-3V5" />
      <path d="M3 12c0 1.66 4 3 9 3s9-1.34 9-3" />
    </>
  ),
  settings: (
    <>
      <circle cx="12" cy="12" r="3" />
      <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z" />
    </>
  ),
  lock: (
    <>
      <rect x="3" y="11" width="18" height="11" rx="2" />
      <path d="M7 11V7a5 5 0 0 1 10 0v4" />
    </>
  ),
  spark: <path d="M12 3l1.9 5.8a2 2 0 0 0 1.3 1.3L21 12l-5.8 1.9a2 2 0 0 0-1.3 1.3L12 21l-1.9-5.8a2 2 0 0 0-1.3-1.3L3 12l5.8-1.9a2 2 0 0 0 1.3-1.3z" />,
  web: (
    <>
      <path d="M12 3v18" />
      <path d="M5 8l14 8" />
      <path d="M19 8L5 16" />
      <circle cx="12" cy="12" r="2.5" />
    </>
  ),
  /* lucide Users：人物状态入口 */
  users: (
    <>
      <path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2" />
      <circle cx="9" cy="7" r="4" />
      <path d="M22 21v-2a4 4 0 0 0-3-3.87" />
      <path d="M16 3.13a4 4 0 0 1 0 7.75" />
    </>
  ),
  bulb: (
    <>
      <path d="M9 18h6" />
      <path d="M10 21h4" />
      <path d="M12 3a6 6 0 0 0-3.5 10.9c.9.7 1.5 1.9 1.5 3.1h4c0-1.2.6-2.4 1.5-3.1A6 6 0 0 0 12 3z" />
    </>
  ),
  /* lucide ShieldCheck：一致性审计入口 */
  shield: (
    <>
      <path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z" />
      <path d="m9 12 2 2 4-4" />
    </>
  ),
  /* lucide History：章节历史版本入口 */
  history: (
    <>
      <path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8" />
      <path d="M3 3v5h5" />
      <path d="M12 7v5l4 2" />
    </>
  ),
  /* lucide BookOpenText：书籍分析入口（v2.3） */
  book: (
    <>
      <path d="M12 7v14" />
      <path d="M3 18a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1h5a4 4 0 0 1 4 4 4 4 0 0 1 4-4h5a1 1 0 0 1 1 1v13a1 1 0 0 1-1 1h-6a3 3 0 0 0-3 3 3 3 0 0 0-3-3z" />
      <path d="M6 8h2" />
      <path d="M16 8h2" />
      <path d="M6 12h2" />
      <path d="M16 12h2" />
    </>
  ),
  /* lucide NotebookPen：拆书风格卡入口（v2.4） */
  stylecard: (
    <>
      <path d="M13.4 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-7.4" />
      <path d="M2 6h4" />
      <path d="M2 10h4" />
      <path d="M18 2c1.5 0 3 1.5 3 3L11 15l-4 1 1-4z" />
    </>
  ),
  /* v4.3：为专业模式补充差异化图标，避免多个入口长一样 */
  sliders: (
    <>
      <path d="M4 21v-7" />
      <path d="M4 10V3" />
      <path d="M12 21v-9" />
      <path d="M12 8V3" />
      <path d="M20 21v-5" />
      <path d="M20 12V3" />
      <path d="M1 14h6" />
      <path d="M9 8h6" />
      <path d="M17 16h6" />
    </>
  ),
  eye: (
    <>
      <path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7-10-7-10-7z" />
      <circle cx="12" cy="12" r="3" />
    </>
  ),
  scroll: (
    <>
      <path d="M19 17V5a2 2 0 0 0-2-2H4" />
      <path d="M8 21h12a2 2 0 0 0 2-2v-1a1 1 0 0 0-1-1H11a1 1 0 0 0-1 1v1a2 2 0 1 1-4 0V5a2 2 0 1 0-4 0v2a1 1 0 0 0 1 1h3" />
    </>
  ),
  globe: (
    <>
      <circle cx="12" cy="12" r="10" />
      <path d="M2 12h20" />
      <path d="M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z" />
    </>
  ),
  link: (
    <>
      <path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71" />
      <path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71" />
    </>
  ),
  map: (
    <>
      <path d="M1 6v15l7-3 8 3 7-3V3l-7 3-8-3z" />
      <path d="M8 3v15" />
      <path d="M16 6v15" />
    </>
  ),
  search: (
    <>
      <circle cx="11" cy="11" r="8" />
      <path d="m21 21-4.3-4.3" />
    </>
  ),
  refresh: (
    <>
      <path d="M23 4v6h-6" />
      <path d="M1 20v-6h6" />
      <path d="M3.51 9a9 9 0 0 1 14.85-3.36L23 10" />
      <path d="M1 14l4.64 4.36A9 9 0 0 0 20.49 15" />
    </>
  ),
  /* lucide Layers：普通/专业模式切换 */
  layers: (
    <>
      <path d="m12 2 9 5-9 5-9-5z" />
      <path d="m3 12 9 5 9-5" />
      <path d="m3 17 9 5 9-5" />
    </>
  ),
  minimize: <path d="M4 14h6v6" /> /* 迷你：进入全屏（反向箭头） */
}

export function Icon({ name, size = 18, className = '' }: { name: keyof typeof ICON_PATHS | string; size?: number; className?: string }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.8"
      strokeLinecap="round"
      strokeLinejoin="round"
      className={className}
    >
      {ICON_PATHS[name] ?? null}
    </svg>
  )
}

/* ---------- 主题切换器：滑块指示 + 弹性过渡 ---------- */
const THEMES: { key: Theme; label: string; icon: string }[] = [
  { key: 'light', label: '浅色', icon: '☀️' },
  { key: 'dark', label: '夜间', icon: '🌙' },
  { key: 'sepia', label: '护眼', icon: '🍂' }
]

const STEP = 32 // 滑块步进（图标 28px + 间隙 4px）

/** vertical=true 时为竖排（用于 64px 左导航栏底部，避免横向溢出被窗口裁切） */
export function ThemeSwitcher({ vertical = false }: { vertical?: boolean }) {
  const theme = useStore((s) => s.theme)
  const setTheme = useStore((s) => s.setTheme)
  const idx = THEMES.findIndex((t) => t.key === theme)

  if (vertical) {
    return (
      <div
        title="切换主题"
        className="relative flex flex-col items-center gap-1 rounded-full border border-[var(--border)] bg-[var(--panel2)] p-1"
      >
        <span
          className="absolute left-1 top-1 h-7 w-7 rounded-full bg-[var(--panel)] shadow-sm"
          style={{
            transform: `translateY(${idx * STEP}px)`,
            transition: 'transform .35s cubic-bezier(.34,1.56,.64,1), background-color .35s ease'
          }}
        />
        {THEMES.map((t) => (
          <button
            key={t.key}
            title={t.label}
            onClick={() => setTheme(t.key)}
            className={`relative z-10 flex h-7 w-7 items-center justify-center rounded-full text-[13px] transition-transform duration-200 hover:scale-110 ${
              theme === t.key ? 'scale-110' : 'opacity-55 hover:opacity-90'
            }`}
          >
            {t.icon}
          </button>
        ))}
      </div>
    )
  }

  return (
    <div
      title="切换主题"
      className="relative flex items-center rounded-full border border-[var(--border)] bg-[var(--panel2)] p-1"
    >
      <span
        className="absolute left-1 h-7 w-7 rounded-full bg-[var(--panel)] shadow-sm"
        style={{
          transform: `translateX(${idx * STEP}px)`,
          transition: 'transform .35s cubic-bezier(.34,1.56,.64,1), background-color .35s ease'
        }}
      />
      {THEMES.map((t) => (
        <button
          key={t.key}
          title={t.label}
          onClick={() => setTheme(t.key)}
          className={`relative z-10 flex h-7 w-7 items-center justify-center rounded-full text-[13px] transition-transform duration-200 hover:scale-110 ${
            theme === t.key ? 'scale-110' : 'opacity-55 hover:opacity-90'
          }`}
        >
          {t.icon}
        </button>
      ))}
    </div>
  )
}

export { THEMES }
export default ThemeSwitcher

/** 页头通用组件：标题 + 副标题 + 右侧操作区 */
export function ViewHeader({ title, desc, children }: { title: string; desc?: string; children?: ReactNode }) {
  return (
    <div className="animate-rise mb-5 flex flex-col items-start gap-3 md:mb-7 md:flex-row md:items-end md:justify-between md:gap-4">
      <div className="min-w-0">
        <h1 className="text-2xl font-bold tracking-wide md:text-3xl">{title}</h1>
        {desc && <p className="mt-1.5 text-xs text-[var(--dim)] md:text-sm">{desc}</p>}
      </div>
      {children && (
        <div className="flex w-full flex-wrap items-center gap-2 md:w-auto md:flex-nowrap md:gap-3">
          {children}
        </div>
      )}
    </div>
  )
}

/** 「即将解锁」徽章 */
export function LockBadge({ milestone }: { milestone: string }) {
  return (
    <span className="flex items-center gap-1 rounded-full bg-[var(--accent-soft)] px-2 py-0.5 text-[10px] font-medium text-[var(--accent)]">
      <Icon name="lock" size={10} />
      {milestone}
    </span>
  )
}

/** 别称分隔符：顿号 / 中英文逗号 / 空白 */
const ALIAS_SEP = /[、,，\s]+/

/**
 * v2.9.6：弹窗 Esc 关闭 hook。
 * 此前多数弹窗只能点遮罩关（ChapterHistoryPanel 的标题还写着「Esc 退出」但没实现）。
 * 用法：const closeRef = useEscape(() => setOpen(false))
 */
export function useEscape(onEscape: () => void) {
  // v2.9.8：回调存 ref、effect 只绑定一次——此前依赖 [onEscape]，调用方传内联箭头时每次渲染都卸载重挂
  const ref = useRef(onEscape)
  ref.current = onEscape
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return
      // 已有更高层（后挂载的弹窗）处理过则跳过，避免一次 Esc 关掉多层
      if (e.defaultPrevented) return
      e.preventDefault()
      ref.current()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])
}

/**
 * v2.9.6：别称输入框——本地文本态，失焦/回车时再 split 提交。
 * 此前 `value={aliases.join('、')}` + onChange 即时 split：输入「、」的当帧被过滤掉，
 * 用户永远只能录入一个别称（WorldView 早有正解，这里抽成共用组件）。
 * 调用方需传 key={id}，使切换条目时本地态重置。
 */
export function AliasInput({
  value,
  onCommit,
  placeholder
}: {
  value: string[]
  onCommit: (aliases: string[]) => void
  placeholder?: string
}) {
  const [text, setText] = useState(value.join('、'))
  // v2.9.8：外部（AI 生成 / 导入 / 撤销）更新 aliases 时同步到输入框；用户正在输入时不打断
  const joined = value.join('、')
  useEffect(() => {
    // 用户正在输入（本地文本 split 后 ≠ value）时不打断；仅在"本地已提交但 value 外部变了"时同步
    setText((cur) => (cur.split(ALIAS_SEP).filter(Boolean).join('、') === joined ? cur : joined))
  }, [joined])
  const commit = () => {
    const next = text.split(ALIAS_SEP).map((s) => s.trim()).filter(Boolean)
    if (next.join('、') !== value.join('、')) onCommit(next)
    else setText(value.join('、'))
  }
  return (
    <input
      value={text}
      onChange={(e) => setText(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === 'Enter') {
          e.preventDefault()
          commit()
        }
      }}
      placeholder={placeholder}
      className="flex-1 rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-3 py-2 text-sm outline-none transition-colors focus:border-[var(--accent)]"
    />
  )
}
