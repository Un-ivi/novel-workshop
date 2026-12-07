import { useState } from 'react'
import { useStore } from '../store'
import type { View } from '../store'
import { NAV_ITEMS, BOOK_VIEWS } from './NavRail'
import { Icon } from './Common'

/**
 * v4.3：移动端底部 Tab。
 * 桌面端保留左侧图标栏；手机宽度下改为底部 4 个核心入口 + 「更多」抽屉。
 * 「更多」里可切换普通/专业模式：普通只保留设置，专业按组展示全部功能入口。
 */

const CORE: View[] = ['shelf', 'write', 'read', 'outline']
const CORE_ITEMS = CORE.map((k) => NAV_ITEMS.find((i) => i.key === k)!).filter(Boolean)

const GROUP_LABEL: Record<string, string> = {
  create: '创作',
  material: '素材',
  quality: '质检',
  system: '系统'
}
const GROUP_ORDER = ['create', 'material', 'quality', 'system']

export default function MobileTabBar() {
  const view = useStore((s) => s.view)
  const story = useStore((s) => s.story)
  const setView = useStore((s) => s.setView)
  const showToast = useStore((s) => s.showToast)
  const uiMode = useStore((s) => s.uiMode)
  const setUiMode = useStore((s) => s.setUiMode)
  const [moreOpen, setMoreOpen] = useState(false)

  const go = (key: View) => {
    if (!story && BOOK_VIEWS.has(key)) {
      setMoreOpen(false)
      setView('shelf')
      showToast('未选中任何作品，请先打开或新建一本')
      return
    }
    setMoreOpen(false)
    setView(key)
  }

  // 普通模式只给「设置」；专业模式按组展示全部入口
  const sections =
    uiMode === 'simple'
      ? [{ key: 'simple', label: '', items: NAV_ITEMS.filter((i) => i.key === 'settings') }]
      : GROUP_ORDER.map((g) => ({
          key: g,
          label: GROUP_LABEL[g],
          items: NAV_ITEMS.filter((i) => i.group === g)
        })).filter((s) => s.items.length > 0)

  return (
    <>
      {/* 抽屉遮罩：点击空白处收起 */}
      {moreOpen && (
        <div
          className="animate-fade fixed inset-0 z-30 bg-black/35 backdrop-blur-[1px] md:hidden"
          onClick={() => setMoreOpen(false)}
          aria-hidden
        />
      )}

      {/* 「更多」底部抽屉：贴在 Tab 栏上方 */}
      {moreOpen && (
        <div
          className="animate-rise fixed inset-x-0 z-50 max-h-[62vh] overflow-y-auto rounded-t-2xl border-t border-[var(--border)] bg-[var(--panel)] px-4 pb-3 pt-3 shadow-2xl md:hidden"
          style={{ bottom: '4rem' }}
          role="dialog"
          aria-label="更多功能"
        >
          <div className="mb-3 flex items-center justify-between">
            <span className="text-sm font-bold">更多功能</span>
            <button
              onClick={() => setMoreOpen(false)}
              aria-label="关闭"
              className="flex h-7 w-7 items-center justify-center rounded-full text-[var(--dim)] transition-colors hover:bg-[var(--panel2)] hover:text-[var(--text)]"
            >
              ✕
            </button>
          </div>

          {/* 搜索/命令面板入口（触屏没有 Ctrl+K） */}
          <button
            onClick={() => {
              setMoreOpen(false)
              window.dispatchEvent(new Event('nw:open-palette'))
            }}
            className="mb-3 flex w-full items-center gap-2 rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-3 py-2 text-sm transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)]"
          >
            <Icon name="search" size={16} />
            <span>搜索功能或章节</span>
            <span className="ml-auto text-[10px] text-[var(--dim)]">命令面板</span>
          </button>

          {/* 普通/专业模式切换 */}
          <div className="mb-4 flex items-center gap-2">
            <span className="text-xs text-[var(--dim)]">模式</span>
            <div className="flex flex-1 rounded-xl border border-[var(--border)] bg-[var(--panel2)] p-1">
              {(['simple', 'pro'] as const).map((m) => (
                <button
                  key={m}
                  onClick={() => setUiMode(m)}
                  className={`flex-1 rounded-lg py-1.5 text-xs font-medium transition-colors ${
                    uiMode === m
                      ? 'bg-[var(--panel)] text-[var(--accent)] shadow-sm'
                      : 'text-[var(--dim)]'
                  }`}
                >
                  {m === 'simple' ? '普通模式' : '专业模式'}
                </button>
              ))}
            </div>
          </div>

          {sections.map((section) => (
            <div key={section.key} className="mb-2">
              {section.label && (
                <div className="mb-1.5 px-1 text-[11px] font-medium tracking-wide text-[var(--dim)]">
                  {section.label}
                </div>
              )}
              <div className="grid grid-cols-4 gap-2">
                {section.items.map((item) => {
                  const active = view === item.key
                  return (
                    <button
                      key={item.key}
                      onClick={() => go(item.key)}
                      className={`flex flex-col items-center gap-1 rounded-xl border px-1 py-2.5 transition-colors ${
                        active
                          ? 'border-[var(--accent)]/30 bg-[var(--accent-soft)] text-[var(--accent)]'
                          : 'border-transparent text-[var(--text)] hover:bg-[var(--panel2)]'
                      }`}
                    >
                      <Icon name={item.icon} size={19} />
                      <span className="text-[10px] leading-none">{item.short}</span>
                    </button>
                  )
                })}
              </div>
            </div>
          ))}
        </div>
      )}

      <nav
        className="fixed inset-x-0 bottom-0 z-40 flex h-16 items-stretch border-t border-[var(--border)] bg-[var(--panel)]/95 backdrop-blur md:hidden"
        style={{ paddingBottom: 'max(env(safe-area-inset-bottom), 6px)' }}
        aria-label="主导航"
      >
        {CORE_ITEMS.map((t) => {
          const active = view === t.key
          return (
            <button
              key={t.key}
              onClick={() => go(t.key)}
              aria-label={t.label}
              aria-current={active ? 'page' : undefined}
              className={`relative flex flex-1 flex-col items-center justify-center gap-0.5 transition-colors duration-200 ${
                active ? 'text-[var(--accent)]' : 'text-[var(--dim)]'
              }`}
            >
              {active && <span className="absolute top-0 h-0.5 w-8 rounded-full bg-[var(--accent)]" />}
              <Icon name={t.icon} size={20} />
              <span className="text-[10px] leading-none">{t.short}</span>
            </button>
          )
        })}
        <button
          onClick={() => setMoreOpen((v) => !v)}
          aria-label="更多"
          aria-expanded={moreOpen}
          className={`relative flex flex-1 flex-col items-center justify-center gap-0.5 transition-colors duration-200 ${
            moreOpen ? 'text-[var(--accent)]' : 'text-[var(--dim)]'
          }`}
        >
          {moreOpen && <span className="absolute top-0 h-0.5 w-8 rounded-full bg-[var(--accent)]" />}
          <Icon name="layers" size={20} />
          <span className="text-[10px] leading-none">更多</span>
        </button>
      </nav>
    </>
  )
}
