// 一次性修复脚本：给「细纲全占位」的既有书补回 40 章细纲。
// 生成 -> 写回 blueprint.json（蓝图原文快照）+ story.json（outline 与章节标题），
// 写入前自动备份到 <书目录>/backups/，写入用 tmp+rename 原子替换。章节 id 与已写字数保持不变。
// 用法（先关闭小说工坊）：node tools/repair-outline-placeholders.mjs [bookId]
import fs from 'node:fs'
import path from 'node:path'

const DATA = path.join(process.env.APPDATA ?? '', 'com.novelworkshop.app')
const BOOK = process.argv[2] ?? '673534ac-e05c-490d-930a-459e6b37e885'
const BATCH = 10
const MAX_TOKENS = 4000
const bookDir = path.join(DATA, 'novels', BOOK)

const cfg = JSON.parse(fs.readFileSync(path.join(DATA, 'config.json'), 'utf8'))
const bpPath = path.join(bookDir, 'blueprint.json')
const stPath = path.join(bookDir, 'story.json')
const bp = JSON.parse(fs.readFileSync(bpPath, 'utf8'))
const st = JSON.parse(fs.readFileSync(stPath, 'utf8'))

const placeholder = (bp.chapters ?? []).filter((c) => (c.summary ?? '').includes('生成失败')).length
console.log(`书目：《${bp.title}》｜chapters=${(bp.chapters ?? []).length}｜占位=${placeholder}`)
if (!placeholder) {
  console.log('没有占位细纲，无需修复。')
  process.exit(0)
}

const coreBrief = `书名《${bp.title}》｜类型：${bp.genre}｜主角：${bp.protagonist}｜核心冲突：${bp.conflict}｜世界观：${bp.worldBrief}`
const SYSTEM =
  '你是网文主编。为这本书逐章编写章节细纲。只输出 JSON：{"chapters":[{"title":"章节标题（6~12 字）","summary":"本章剧情要点（80~150 字：事件+推进+小高潮）","hookType":"悬念反转|危机|谜团|情绪爆点"}]}。要求：剧情严格承接卷梗概与故事宪法；每章必须推进主线、有具体事件；章节内容前后衔接连续。'

const total = bp.chapters.length
const got = []
for (let start = 0; start < total; start += BATCH) {
  const end = Math.min(start + BATCH - 1, total - 1)
  const prevTitles = got.slice(Math.max(0, start - 3), start).map((c) => c.title)
  const prev = prevTitles.length
    ? `前文最近几章的标题（剧情须自然衔接）：${prevTitles.join('、')}`
    : '本章从第 1 章开始，是全书开篇。'
  const user =
    `作者的想法：\n${(bp.premise ?? '').trim()}\n\n核心设定：${coreBrief}\n\n` +
    `故事宪法：${(bp.constitution ?? '').slice(0, 600)}\n\n卷梗概：${bp.volumeSummary}\n\n` +
    `全书共 ${total} 章，每章约 2500 字。本次编写第 ${start + 1}~${end + 1} 章（共 ${end - start + 1} 章）。${prev}\n\n` +
    `请输出这 ${end - start + 1} 章的细纲 JSON。`
  process.stdout.write(`调用 第${start + 1}~${end + 1} 章 … `)
  const res = await fetch(`${cfg.baseUrl.replace(/\/$/, '')}/chat/completions`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${cfg.apiKey}` },
    body: JSON.stringify({
      model: cfg.model,
      messages: [
        { role: 'system', content: SYSTEM },
        { role: 'user', content: user }
      ],
      max_tokens: MAX_TOKENS,
      temperature: 0.7,
      stream: false
    })
  })
  if (!res.ok) {
    console.log(`HTTP ${res.status}，中止（未写入任何文件）`)
    process.exit(1)
  }
  const j = await res.json()
  const text = j.choices?.[0]?.message?.content ?? ''
  let chapters = []
  try {
    const v = JSON.parse(text.trim().replace(/^```(?:json)?/i, '').replace(/```$/, '').trim())
    chapters = v.chapters ?? []
  } catch {
    console.log('JSON 解析失败，中止（未写入任何文件）')
    process.exit(1)
  }
  if (chapters.length < end - start + 1) {
    console.log(`只返回 ${chapters.length}/${end - start + 1} 章，中止（未写入任何文件）`)
    process.exit(1)
  }
  got.push(...chapters.slice(0, end - start + 1))
  console.log(`OK（${chapters.length} 章）`)
}

// 组装：保持条数、标题/要点/hook 换新；非法 hook 置 null（与映射层兜底一致）
const HOOKS = ['悬念反转', '危机', '谜团', '情绪爆点']
const now = new Date().toISOString()
bp.chapters = bp.chapters.map((c, i) => ({
  title: got[i].title?.trim() || `第 ${i + 1} 章`,
  summary: got[i].summary?.trim() || c.summary,
  hookType: HOOKS.includes(got[i].hookType) ? got[i].hookType : null
}))

const outline = st.outline ?? []
outline.forEach((o, i) => {
  if (!bp.chapters[i]) return
  o.title = bp.chapters[i].title
  o.summary = bp.chapters[i].summary
  o.hookType = bp.chapters[i].hookType
})
const volChapters = st.volumes?.[0]?.chapters ?? []
volChapters.forEach((c, i) => {
  if (bp.chapters[i]) c.title = bp.chapters[i].title
})
st.updatedAt = now

// 备份 + 原子写
const bdir = path.join(bookDir, 'backups')
fs.mkdirSync(bdir, { recursive: true })
const tag = `pre-outline-repair-${Date.now()}`
fs.copyFileSync(bpPath, path.join(bdir, `${tag}-blueprint.json`))
fs.copyFileSync(stPath, path.join(bdir, `${tag}-story.json`))
const atomic = (p, obj) => {
  const tmp = `${p}.tmp-${process.pid}`
  fs.writeFileSync(tmp, JSON.stringify(obj, null, 2))
  fs.renameSync(tmp, p)
}
atomic(bpPath, bp)
atomic(stPath, st)
console.log(`\n已写回：blueprint.json（${bp.chapters.length} 章细纲）+ story.json（outline/章节标题）`)
console.log(`备份：${bdir}\\${tag}-*.json`)
console.log('提示：重开小说工坊查看「大纲」页；正文仍为空（第 1 章已写的字数不受影响）。')
