import { useStore } from '../store'
import type { View } from '../store'
import { Icon, ThemeSwitcher } from './Common'

/**
 * v2.9.4：短标签字典——此前 label.slice(0,2) 截断，"灵感 · 大纲"与"灵感箱"都显示"灵感"，
 * "拆书风格卡"截成"拆书"、"共享世界观"截成"共享"，语义破坏明显。
 * 每项给独立的两字短标签，完整名称进 tooltip 与 aria-label。
 * v4.3：core=true 是普通模式保留的核心入口；group 用于专业模式分组留白，避免一长串按钮挤在一起。
 */
type NavGroup = 'create' | 'material' | 'quality' | 'system'
const GROUP_ORDER: NavGroup[] = ['create', 'material', 'quality', 'system']

export const NAV_ITEMS: { key: View; icon: string; label: string; short: string; core?: boolean; group: NavGroup }[] = [
  { key: 'shelf', icon: 'shelf', label: '书架', short: '书架', core: true, group: 'create' },
  { key: 'write', icon: 'write', label: '写作', short: '写作', core: true, group: 'create' },
  { key: 'read', icon: 'eye', label: '成品阅读', short: '成品', core: true, group: 'create' },
  { key: 'outline', icon: 'outline', label: '灵感 · 大纲', short: '大纲', core: true, group: 'create' },
  { key: 'inspiration', icon: 'bulb', label: '灵感箱', short: '灵感', group: 'create' },
  { key: 'setting', icon: 'sliders', label: '设定库', short: '设定', group: 'material' },
  { key: 'world', icon: 'globe', label: '共享世界观', short: '世界', group: 'material' },
  { key: 'knowledge', icon: 'kb', label: '知识库', short: '知识', group: 'material' },
  { key: 'bible', icon: 'scroll', label: '故事圣经', short: '圣经', group: 'material' },
  { key: 'foreshadow', icon: 'link', label: '伏笔登记表', short: '伏笔', group: 'quality' },
  { key: 'characters', icon: 'users', label: '人物状态', short: '人物', group: 'quality' },
  { key: 'storymap', icon: 'map', label: '故事地图', short: '地图', group: 'quality' },
  { key: 'audit', icon: 'shield', label: '成稿体检', short: '体检', group: 'quality' },
  { key: 'analysis', icon: 'search', label: '书籍分析', short: '分析', group: 'quality' },
  { key: 'stylecard', icon: 'stylecard', label: '拆书风格卡', short: '风格', group: 'quality' },
  { key: 'revision', icon: 'refresh', label: '全书改稿', short: '改稿', group: 'quality' },
  { key: 'stats', icon: 'stats', label: '统计', short: '统计', group: 'system' },
  { key: 'settings', icon: 'settings', label: '设置', short: '设置', core: true, group: 'system' }
]

/** 这些入口必须先打开一本书；没选书时回书架并提示，而不是点了没反应 */
export const BOOK_VIEWS = new Set<View>([
  'write',
  'read',
  'outline',
  'inspiration',
  'setting',
  'world',
  'knowledge',
  'bible',
  'foreshadow',
  'characters',
  'storymap',
  'audit',
  'analysis',
  'stylecard',
  'revision',
  'stats'
])

/** 左侧导航栏：图标栏 + 活动指示 + 普通/专业模式切换 */
export default function NavRail() {
  const view = useStore((s) => s.view)
  const setView = useStore((s) => s.setView)
  const story = useStore((s) => s.story)
  const uiMode = useStore((s) => s.uiMode)
  const setUiMode = useStore((s) => s.setUiMode)
  const showToast = useStore((s) => s.showToast)
  // v2.10：预算预警小点（≥80% 黄 / ≥100% 红），挂在「统计」图标右上角
  const budget = useStore((s) => s.budget)
  const budgetDot = budget && budget.budget > 0 ? (budget.ratio >= 1.0 ? 'red' : budget.ratio >= 0.8 ? 'yellow' : null) : null

  /** 普通模式只保留核心入口；专业模式展示全部并按组留白 */
  const visible = uiMode === 'simple' ? NAV_ITEMS.filter((i) => i.core) : NAV_ITEMS
  const sections =
    uiMode === 'simple'
      ? [{ key: 'simple' as string, items: visible }]
      : GROUP_ORDER.map((g) => ({ key: g as string, items: visible.filter((i) => i.group === g) })).filter(
          (s) => s.items.length > 0
        )

  const handleClick = (item: (typeof NAV_ITEMS)[number]) => {
    if (!story && BOOK_VIEWS.has(item.key)) {
      // 没打开书时点需要书稿的入口 → 回书架并给出可见提示
      setView('shelf')
      showToast('未选中任何作品，请先打开或新建一本')
      return
    }
    setView(item.key)
  }

  return (
    <nav className="animate-slide-right hidden w-16 shrink-0 flex-col items-center border-r border-[var(--border)] bg-[var(--panel)] py-4 md:flex">
      {/* Logo */}
      <button
        onClick={() => setView('shelf')}
        title="小说工坊"
        className="btn-grad mb-5 flex h-10 w-10 items-center justify-center rounded-xl text-lg text-white shadow-md transition-transform duration-200 hover:scale-105 active:scale-95"
      >
        <Icon name="spark" size={20} />
      </button>

      {/* v4.4：搜索/命令面板入口——平板没有键盘时也能用 */}
      <button
        onClick={() => window.dispatchEvent(new Event('nw:open-palette'))}
        title="搜索功能或章节（Ctrl+K）"
        aria-label="搜索功能或章节"
        className="group mb-3 flex h-10 w-11 shrink-0 flex-col items-center justify-center rounded-xl border border-[var(--border)] text-[var(--dim)] transition-all duration-200 hover:border-[var(--accent)] hover:text-[var(--accent)]"
      >
        <Icon name="search" size={17} className="transition-transform duration-200 group-hover:scale-110" />
        <span className="mt-1 text-[9px] leading-none tracking-wide">搜索</span>
      </button>

      {/* v4.3：切换模式时整组淡入，避免列表「啪」地跳变 */}
      <div
        key={uiMode}
        className="animate-fade flex min-h-0 flex-1 flex-col items-center gap-1.5 overflow-y-auto px-1 py-0.5"
      >
        {sections.map((section, si) => (
          <div key={section.key} className="flex w-full shrink-0 flex-col items-center gap-1.5">
            {si > 0 && <span className="my-0.5 h-px w-7 shrink-0 rounded-full bg-[var(--border)]" />}
            {section.items.map((item) => {
              const active = view === item.key
              return (
                <button
                  key={item.key}
                  title={item.label}
                  aria-label={item.label}
                  onClick={() => handleClick(item)}
                  className={`group relative flex h-10 w-11 shrink-0 flex-col items-center justify-center rounded-xl transition-all duration-200 ${
                    active
                      ? 'bg-[var(--accent-soft)] text-[var(--accent)] ring-1 ring-[var(--accent)]/25'
                      : 'text-[var(--dim)] hover:bg-[var(--panel2)] hover:text-[var(--text)]'
                  }`}
                >
                  {active && <span className="active-bar" style={{ left: '-10px' }} />}
                  <Icon
                    name={item.icon}
                    size={18}
                    className="transition-transform duration-200 group-hover:scale-110"
                  />
                  <span className="mt-1 text-[9px] leading-none tracking-wide">{item.short}</span>
                  {item.key === 'stats' && budgetDot && (
                    <span
                      className={`absolute right-1 top-1 h-2 w-2 rounded-full ${
                        budgetDot === 'red' ? 'bg-red-500' : 'bg-amber-400'
                      }`}
                      title={budgetDot === 'red' ? '本月预算已用完' : '本月预算已用 80%'}
                    />
                  )}
                </button>
              )
            })}
          </div>
        ))}
      </div>

      {/* v4.3：普通/专业模式切换——独立图标，避免和专业模式里的「设置」重复 */}
      <button
        onClick={() => setUiMode(uiMode === 'simple' ? 'pro' : 'simple')}
        title={uiMode === 'simple' ? '切换到专业模式（显示全部功能）' : '切换到普通模式（只保留核心功能）'}
        aria-label={uiMode === 'simple' ? '切换到专业模式' : '切换到普通模式'}
        className="mb-2 mt-1 flex h-9 w-11 shrink-0 flex-col items-center justify-center rounded-xl border border-[var(--border)] text-[var(--dim)] transition-all duration-300 hover:border-[var(--accent)] hover:text-[var(--accent)]"
      >
        <Icon name="layers" size={16} />
        <span className="mt-0.5 text-[9px] leading-none tracking-wide">
          {uiMode === 'simple' ? '专业' : '普通'}
        </span>
      </button>

      <ThemeSwitcher vertical />
    </nav>
  )
}
