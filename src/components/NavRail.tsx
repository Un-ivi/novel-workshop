import { useStore } from '../store'
import type { View } from '../store'
import { Icon, ThemeSwitcher } from './Common'

/**
 * v2.9.4：短标签字典——此前 label.slice(0,2) 截断，"灵感 · 大纲"与"灵感箱"都显示"灵感"，
 * "拆书风格卡"截成"拆书"、"共享世界观"截成"共享"，语义破坏明显。
 * 每项给独立的两字短标签，完整名称进 tooltip 与 aria-label。
 */
const NAV: { key: View; icon: string; label: string; short: string }[] = [
  { key: 'shelf', icon: 'shelf', label: '书架', short: '书架' },
  { key: 'write', icon: 'write', label: '写作', short: '写作' },
  { key: 'setting', icon: 'setting', label: '设定库', short: '设定' },
  { key: 'world', icon: 'web', label: '共享世界观', short: '世界' },
  { key: 'knowledge', icon: 'kb', label: '知识库', short: '知识' },
  { key: 'bible', icon: 'book', label: '故事圣经', short: '圣经' },
  { key: 'outline', icon: 'outline', label: '灵感 · 大纲', short: '大纲' },
  { key: 'foreshadow', icon: 'web', label: '伏笔登记表', short: '伏笔' },
  { key: 'characters', icon: 'users', label: '人物状态', short: '人物' },
  { key: 'storymap', icon: 'web', label: '故事地图', short: '地图' },
  { key: 'audit', icon: 'shield', label: '一致性审计', short: '审计' },
  { key: 'analysis', icon: 'book', label: '书籍分析', short: '分析' },
  { key: 'stylecard', icon: 'stylecard', label: '拆书风格卡', short: '风格' },
  { key: 'revision', icon: 'write', label: '全书改稿', short: '改稿' },
  { key: 'inspiration', icon: 'bulb', label: '灵感箱', short: '灵感' },
  { key: 'stats', icon: 'stats', label: '统计', short: '统计' },
  { key: 'settings', icon: 'settings', label: '设置', short: '设置' }
]

/** 左侧导航栏：图标栏 + 活动指示（w-16 布局不变） */
export default function NavRail() {
  const view = useStore((s) => s.view)
  const setView = useStore((s) => s.setView)
  const story = useStore((s) => s.story)
  // v2.10：预算预警小点（≥80% 黄 / ≥100% 红），挂在「统计」图标右上角
  const budget = useStore((s) => s.budget)
  const budgetDot = budget && budget.budget > 0 ? (budget.ratio >= 1.0 ? 'red' : budget.ratio >= 0.8 ? 'yellow' : null) : null

  const handleClick = (item: (typeof NAV)[number]) => {
    if (item.key === 'write' && !story) {
      // 没打开书时点写作 → 先回书架选书
      setView('shelf')
      return
    }
    setView(item.key)
  }

  return (
    <nav className="animate-slide-right flex w-16 shrink-0 flex-col items-center border-r border-[var(--border)] bg-[var(--panel)] py-4">
      {/* Logo */}
      <button
        onClick={() => setView('shelf')}
        title="小说工坊"
        className="btn-grad mb-5 flex h-10 w-10 items-center justify-center rounded-xl text-lg text-white shadow-md transition-transform duration-200 hover:scale-105 active:scale-95"
      >
        <Icon name="spark" size={20} />
      </button>

      <div className="flex min-h-0 flex-1 flex-col items-center gap-1 overflow-y-auto">
        {NAV.map((item) => {
          const active = view === item.key
          return (
            <button
              key={item.key}
              title={item.label}
              aria-label={item.label}
              onClick={() => handleClick(item)}
              className={`group relative flex h-10 w-11 flex-col items-center justify-center rounded-xl transition-all duration-200 ${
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

      <ThemeSwitcher vertical />
    </nav>
  )
}
