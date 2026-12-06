// 一次性联调探针：用本机真实配置实调细纲批 prompt，验证「10 章/批 + max_tokens=4000」是否能完整返回 JSON。
// 只读 config.json / blueprint.json，不写任何用户数据。用法：node tools/probe-chapter-batch.mjs [start] [end] [maxTokens]
import fs from 'node:fs'
import path from 'node:path'

const DATA = path.join(process.env.APPDATA ?? '', 'com.novelworkshop.app')
const BOOK = process.argv[5] ?? '673534ac-e05c-490d-930a-459e6b37e885'
const start = Number(process.argv[2] ?? 0) // 0-based
const end = Number(process.argv[3] ?? 9)
const maxTokens = Number(process.argv[4] ?? 4000)

const cfg = JSON.parse(fs.readFileSync(path.join(DATA, 'config.json'), 'utf8'))
const bp = JSON.parse(
  fs.readFileSync(path.join(DATA, 'novels', BOOK, 'blueprint.json'), 'utf8')
)

const coreBrief = `书名《${bp.title}》｜类型：${bp.genre}｜主角：${bp.protagonist}｜核心冲突：${bp.conflict}｜世界观：${bp.worldBrief}`
const prevTitles = (bp.chapters ?? [])
  .slice(Math.max(0, start - 3), start)
  .map((c) => c.title)
const prev = prevTitles.length
  ? `前文最近几章的标题（剧情须自然衔接）：${prevTitles.join('、')}`
  : '本章从第 1 章开始，是全书开篇。'

const system =
  '你是网文主编。为这本书逐章编写章节细纲。只输出 JSON：{"chapters":[{"title":"章节标题（6~12 字）","summary":"本章剧情要点（80~150 字：事件+推进+小高潮）","hookType":"悬念反转|危机|谜团|情绪爆点"}]}。要求：剧情严格承接卷梗概与故事宪法；每章必须推进主线、有具体事件；章节内容前后衔接连续。'

const user =
  `作者的想法：\n${(bp.premise ?? '').trim()}\n\n核心设定：${coreBrief}\n\n` +
  `故事宪法：${(bp.constitution ?? '').slice(0, 600)}\n\n卷梗概：${bp.volumeSummary}\n\n` +
  `全书共 ${bp.chapterCount} 章，每章约 2500 字。本次编写第 ${start + 1}~${end + 1} 章（共 ${end - start + 1} 章）。${prev}\n\n` +
  `请输出这 ${end - start + 1} 章的细纲 JSON。`

console.log(`>>> 区间 第${start + 1}~${end + 1} 章（${end - start + 1} 章）max_tokens=${maxTokens}`)

const res = await fetch(`${cfg.baseUrl.replace(/\/$/, '')}/chat/completions`, {
  method: 'POST',
  headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${cfg.apiKey}` },
  body: JSON.stringify({
    model: cfg.model,
    messages: [
      { role: 'system', content: system },
      { role: 'user', content: user }
    ],
    max_tokens: maxTokens,
    temperature: 0.7,
    stream: false
  })
})

if (!res.ok) {
  console.log('HTTP', res.status, (await res.text()).slice(0, 300))
  process.exit(1)
}
const j = await res.json()
const choice = j.choices?.[0]
const text = choice?.message?.content ?? ''
console.log('finish_reason =', choice?.finish_reason)
console.log('usage =', JSON.stringify(j.usage))
let ok = false
let count = 0
try {
  const v = JSON.parse(
    text.trim().replace(/^```(?:json)?/i, '').replace(/```$/, '').trim()
  )
  count = v.chapters?.length ?? 0
  ok = count >= end - start + 1
} catch {
  ok = false
}
console.log(`解析：${ok ? 'OK' : '失败'}（返回 ${count} 章，期望 ${end - start + 1} 章）`)
console.log('输出前 160 字：', text.slice(0, 160).replace(/\n/g, ' '))
console.log('输出末 80 字：', text.slice(-80).replace(/\n/g, ' '))
