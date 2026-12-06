/**
 * 性能计时工具（v2.5）：前端口径 wrapper
 * - measureWithFrame：等待操作完成后再等两次 rAF（含首帧渲染），返回毫秒数
 *   双口径对照原则：Rust 侧 measure_perf_ops 给纯 IO 数字，本 wrapper 给含 UI 首帧的端到端数字
 */

/** 等待两次 requestAnimationFrame（确保首帧已渲染） */
export function doubleRaf(): Promise<void> {
  return new Promise((resolve) => {
    requestAnimationFrame(() => requestAnimationFrame(() => resolve()))
  })
}

/**
 * 计时 wrapper：start → await op → await frame（默认 doubleRaf，含首帧）→ 返回耗时 ms
 * frameFn 可注入（测试用）；op 抛错时向上抛出，不吞异常。
 */
export async function measureWithFrame<T>(
  op: () => Promise<T>,
  frameFn: () => Promise<void> = doubleRaf
): Promise<{ ms: number; result: T }> {
  const start = performance.now()
  const result = await op()
  await frameFn()
  const ms = performance.now() - start
  return { ms, result }
}
