import { useEffect, useRef } from 'react'
import { useStore } from '../store'
import { Icon } from './Common'
import type { AiMode } from '../shared/types'

const MODES: { key: AiMode; label: string; icon: string; hint: string; needSel: boolean }[] = [
  { key: 'continue', label: '续写', icon: '✒️', hint: '从光标处接着往下写', needSel: false },
  { key: 'polish', label: '润色', icon: '✨', hint: '选中一段文字，让它更生动', needSel: true },
  { key: 'expand', label: '扩写', icon: '🌱', hint: '选中一段文字，扩成 2-3 倍细节', needSel: true }
]

const NO_CONFIG_MSG = '还没有配置 API Key——到「设置」里选一家模型服务商、填上 Key 就能用。密钥只存在你自己的电脑上。'

/** 右侧：AI 面板（M2：续写/润色/扩写 + 流式预览） */
export default function AiPanel() {
  const story = useStore((s) => s.story)
  const config = useStore((s) => s.config)
  const aiRunning = useStore((s) => s.aiRunning)
  const aiMode = useStore((s) => s.aiMode)
  const aiBuffer = useStore((s) => s.aiBuffer)
  const aiError = useStore((s) => s.aiError)
  const aiTruncated = useStore((s) => s.aiTruncated)
  const selStart = useStore((s) => s.selStart)
  const selEnd = useStore((s) => s.selEnd)
  const lastInjected = useStore((s) => s.lastInjected)
  const lastInjectedKb = useStore((s) => s.lastInjectedKb)
  const runAi = useStore((s) => s.runAi)
  const stopAi = useStore((s) => s.stopAi)
  const setView = useStore((s) => s.setView)
  const preRef = useRef<HTMLDivElement>(null)

  const hasSel = selStart !== null && selEnd !== null && selStart < selEnd

  // 流式预览自动滚到底
  useEffect(() => {
    if (preRef.current) preRef.current.scrollTop = preRef.current.scrollHeight
  }, [aiBuffer])

  const handleRun = (m: AiMode) => {
    const def = MODES.find((x) => x.key === m)!
    if (def.needSel && !hasSel) return
    void runAi(m)
  }

  return (
    <aside
      className="animate-slide-right flex w-80 shrink-0 flex-col border-l border-[var(--border)] bg-[var(--panel)]"
      style={{ animationDelay: '0.1s' }}
    >
      <div className="flex h-11 shrink-0 items-center justify-between border-b border-[var(--border)] px-4">
        <span className="flex items-center gap-1.5 text-xs font-semibold tracking-[0.15em] text-[var(--dim)]">
          <Icon name="spark" size={13} className="text-[var(--accent)]" /> AI 助手
        </span>
        {config?.apiKey ? (
          <span className="flex items-center gap-1 text-[10px] text-[var(--dim)]">
            <span className="h-1.5 w-1.5 rounded-full bg-emerald-400" />
            {config.model}
          </span>
        ) : (
          <button
            onClick={() => setView('settings')}
            className="text-[10px] text-[var(--accent)] underline-offset-2 hover:underline"
          >
            未配置 → 去设置
          </button>
        )}
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto p-4">
        {/* 模式按钮 */}
        <div className="animate-rise mb-4 flex gap-2">
          {MODES.map((m) => {
            const disabled = aiRunning || (m.needSel && !hasSel)
            return (
              <button
                key={m.key}
                onClick={() => handleRun(m.key)}
                disabled={disabled}
                title={m.needSel && !hasSel ? `${m.label}需要先在正文里选中一段文字` : m.hint}
                className={`flex flex-1 flex-col items-center gap-1 rounded-xl border py-2.5 transition-all duration-300 disabled:cursor-not-allowed disabled:opacity-40 ${
                  m.needSel && !hasSel
                    ? 'border-dashed border-[var(--border)] text-[var(--dim)]'
                    : 'border-[var(--border)] bg-[var(--panel2)] hover:border-[var(--accent)] hover:bg-[var(--accent-soft)] hover:text-[var(--accent)]'
                }`}
              >
                <span className="text-base">{m.icon}</span>
                <span className="text-xs font-medium">{m.label}</span>
              </button>
            )
          })}
        </div>

        {/* 无配置引导 */}
        {!config?.apiKey && (
          <div className="animate-rise mb-4 rounded-xl border border-dashed border-[var(--accent)] bg-[var(--accent-soft)] p-4 text-xs leading-relaxed">
            <p className="font-semibold text-[var(--accent)]">⚠️ 先配置模型</p>
            <p className="mt-1.5 text-[var(--dim)]">{NO_CONFIG_MSG}</p>
            <button
              onClick={() => setView('settings')}
              className="btn-grad mt-3 w-full rounded-lg py-2 text-xs font-semibold text-white"
            >
              去设置 API Key
            </button>
          </div>
        )}

        {/* 选区提示 */}
        {config?.apiKey && !hasSel && (
          <p className="animate-fade mb-4 text-[11px] leading-relaxed text-[var(--dim)]">
            💡 选中一段正文后，「润色 / 扩写」会解锁；「续写」随时可用，从光标处接着写。
          </p>
        )}

        {/* 设定注入展示（M3 可解释性） */}
        {config?.apiKey && !aiRunning && (lastInjected.length > 0 || lastInjectedKb.length > 0) && (
          <div className="animate-rise mb-4 rounded-xl border border-[var(--border)] bg-[var(--panel2)] p-3">
            <p className="mb-2 text-[11px] font-semibold text-[var(--text)]">
              📌 上次续写注入了 {lastInjected.length} 张设定卡 · 拉取了 {lastInjectedKb.length} 条知识
            </p>
            <div className="flex flex-wrap gap-1.5">
              {lastInjected.map((t) => (
                <span key={t} className="rounded-full bg-[var(--accent-soft)] px-2 py-0.5 text-[10px] text-[var(--accent)]">
                  {t}
                </span>
              ))}
              {lastInjectedKb.map((t) => (
                <span key={t} className="rounded-full border border-[var(--accent)] px-2 py-0.5 text-[10px] text-[var(--accent)]">
                  🗄️ {t}
                </span>
              ))}
            </div>
            <p className="mt-2 text-[10px] leading-relaxed text-[var(--dim)]">
              设定卡来自「设定库」、知识来自「知识库」——正文出现名称或别称时自动拉取，人设不崩、背景不瞎编
            </p>
          </div>
        )}

        {/* 流式预览 */}
        {aiRunning && (
          <div className="animate-scale mb-4 rounded-xl border border-[var(--accent)] bg-[var(--accent-soft)] p-3">
            <div className="mb-2 flex items-center justify-between text-[11px] font-medium text-[var(--accent)]">
              <span className="flex items-center gap-1.5">
                <span className="save-dot" />
                {MODES.find((m) => m.key === aiMode)?.label ?? 'AI'} 生成中…
              </span>
              <button onClick={() => stopAi()} className="rounded-md px-2 py-0.5 transition-colors hover:bg-[var(--panel)]">
                停止
              </button>
            </div>
            <div
              ref={preRef}
              className="editor-area max-h-56 overflow-y-auto whitespace-pre-wrap text-[13px] leading-relaxed text-[var(--text)]"
            >
              {aiBuffer || '正在思考…'}
            </div>
          </div>
        )}

        {/* 错误提示 */}
        {aiError && (
          <div className="animate-scale mb-4 rounded-xl border border-red-300 bg-red-50 p-3 text-xs leading-relaxed text-red-600">
            <p className="font-semibold">生成失败</p>
            <p className="mt-1 break-all">{aiError}</p>
          </div>
        )}

        {/* v3.0：流式输出被截断提示（已生成部分保留，再点一次续写会接着写） */}
        {aiTruncated && !aiRunning && !aiError && (
          <div className="animate-scale mb-4 rounded-xl border border-amber-300 bg-amber-50 p-3 text-xs leading-relaxed text-amber-600">
            <p className="font-semibold">这次生成到上限被截断了</p>
            <p className="mt-1">已生成的内容已经保留在正文里，再点一次「续写」会接着往后写。</p>
          </div>
        )}

        {/* 用法说明 */}
        {config?.apiKey && !aiRunning && !aiError && (
          <div className="animate-rise rounded-xl border border-[var(--border)] bg-[var(--panel2)] p-4 text-[11px] leading-relaxed text-[var(--dim)]">
            <p className="mb-1.5 font-semibold text-[var(--text)]">怎么用</p>
            <p>1. 续写：把光标点到正文里，点「续写」或按 Ctrl+Enter</p>
            <p>2. 润色/扩写：先选中一段文字，再点对应按钮</p>
            <p>3. AI 写的不满意？Ctrl+Z 撤销，重新生成即可</p>
            <p>4. 在「设定库」建角色/世界观卡，续写时自动注入，人设不崩</p>
            <p className="mt-2 opacity-70">AI 生成内容会直接写进正文，自动保存照常工作</p>
          </div>
        )}
      </div>

      <div className="shrink-0 border-t border-[var(--border)] p-3 text-center text-[10px] text-[var(--dim)]">
        {story?.title} · AI 产出可改可弃，你是导演 🎬
      </div>
    </aside>
  )
}
