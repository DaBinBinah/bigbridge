// 大桥 BigBridge：一键识别。只在本机运行，不联网，不把内容发给任何人。
// 输入：用户整段粘贴的文字。输出：识别到的平台、地址、Key、模型。

import { findExpiries, type Expiry } from "./expiry.ts";

export type Preset = { id: string; name: string; url: string; hosts: string[]; keyPattern?: RegExp };
export type Found = {
  presetId: string | null; // null = 自定义平台
  name: string;
  url: string; // 空 = 没找到地址，需要用户选平台或补地址
  keys: string[];
  models: string[];
  expiry: Record<string, Expiry>; // 每把 Key 的有效期，没认出来就没有这一项
  format: "openai" | "claude" | "unknown"; // unknown 时联网测试再定
  warnings: ("insecure-http" | "missing-key" | "missing-url")[];
};

export const PRESETS: Preset[] = [
  { id: "zhipu", name: "智谱 GLM", url: "https://open.bigmodel.cn/api/paas/v4", hosts: ["bigmodel.cn"], keyPattern: /^[0-9a-f]{32}\.[A-Za-z0-9]{16}$/ },
  { id: "siliconflow", name: "硅基流动", url: "https://api.siliconflow.cn/v1", hosts: ["siliconflow.cn"] },
  { id: "modelscope", name: "魔搭 ModelScope", url: "https://api-inference.modelscope.cn/v1", hosts: ["modelscope.cn"], keyPattern: /^ms-[A-Za-z0-9-]{20,}$/ },
  { id: "openrouter", name: "OpenRouter", url: "https://openrouter.ai/api/v1", hosts: ["openrouter.ai"], keyPattern: /^sk-or-/ },
  { id: "groq", name: "Groq", url: "https://api.groq.com/openai/v1", hosts: ["groq.com"], keyPattern: /^gsk_/ },
  { id: "gemini", name: "Google Gemini", url: "https://generativelanguage.googleapis.com/v1beta/openai", hosts: ["generativelanguage.googleapis.com"], keyPattern: /^AIza/ },
  { id: "cerebras", name: "Cerebras", url: "https://api.cerebras.ai/v1", hosts: ["cerebras.ai"], keyPattern: /^csk-/ },
  { id: "nvidia", name: "NVIDIA", url: "https://integrate.api.nvidia.com/v1", hosts: ["nvidia.com"], keyPattern: /^nvapi-/ },
  { id: "mistral", name: "Mistral", url: "https://api.mistral.ai/v1", hosts: ["mistral.ai"] },
];

const KEY_PREFIXED = /(?<![A-Za-z0-9_-])(?:sk-|gsk_|csk-|nvapi-|ms-|AIza)[A-Za-z0-9_-]{16,}/g;
const KEY_ZHIPU = /(?<![A-Za-z0-9])[0-9a-f]{32}\.[A-Za-z0-9]{16}(?![A-Za-z0-9])/g;
const KEY_LABELLED =
  /(?:api[\s_-]*key|auth[\s_-]*token|access[\s_-]*token|secret[\s_-]*key|\bkey|\btoken|bearer|密钥|秘钥|令牌)["'`]?\s*(?:[:=]|是|为|\s)\s*(?:bearer\s+)?["'`]?([A-Za-z0-9][A-Za-z0-9._-]{15,})/gi;
const MODEL_LABELLED =
  /(?:\bmodels?(?:[\s_-]*(?:name|id|list)s?)?|模型(?:名称|名|ID|列表)?)["'`]?\s*[:=]\s*\[?\s*(?:[-*•]\s+)?["'`]?([A-Za-z0-9][A-Za-z0-9._:\/-]{1,80})(?![A-Za-z0-9._:\/(-])/gi;
// 标签后面接着写的第二个、第三个模型：用逗号、顿号、空格隔开，或者换行一行一个
const MODEL_NEXT = /["'`]?(\s*[,、;|]\s*|[ \t]+|[ \t]*\n\s*)(?:[-*•]\s+)?["'`]?([A-Za-z0-9][A-Za-z0-9._:\/-]{0,80})(?![A-Za-z0-9._:\/(-])(?!["'`]?\s*[:=])/y;
const URL_RE = /https?:\/\/[A-Za-z0-9.\-\[\]:]+(?:\/[A-Za-z0-9._~%\-\/]*)?/gi;
// 说明文档、控制台一类的网址不是接口地址
const NOT_API = /(?:^|[./-])(?:docs?|console|dashboard|cloud|www|help|blog)\.|\/(?:docs?|keys?|apikeys?|console|login|register|pricing|tokens?|usercenter|settings|account)(?:\/|$)/i;

export function clean(text: string): string {
  return text
    .normalize("NFKC") // 全角冒号、字母、数字变半角
    .replace(/[\u200B-\u200D\u2060\uFEFF]/g, "") // 复制时混进来的隐形字符
    .replace(/[“”„]/g, '"')
    .replace(/[‘’]/g, "'")
    .replace(/\\\//g, "/")
    .replace(/\r\n?/g, "\n");
}

/** 去掉用户多复制的接口路径，只留基础地址。 */
export function normalizeUrl(raw: string): string {
  return raw
    .replace(/[.,;]+$/, "")
    .replace(/\/+$/, "")
    .replace(/\/(?:chat\/completions|completions|responses|messages|models|embeddings)$/i, "")
    .replace(/\/+$/, "");
}

function hostOf(url: string): string {
  try { return new URL(url).hostname.toLowerCase(); } catch { return ""; }
}
function presetByUrl(url: string): Preset | undefined {
  const h = hostOf(url);
  return PRESETS.find((p) => p.hosts.some((d) => h === d || h.endsWith("." + d)));
}
const isLocal = (h: string) => h === "localhost" || h === "127.0.0.1" || h === "[::1]";
const uniq = (a: string[]) => [...new Set(a)];

type Hit = { at: number; value: string };
function hits(re: RegExp, text: string, group = 0): Hit[] {
  return [...text.matchAll(re)].map((m) => ({ at: (m.index ?? 0) + m[0].indexOf(m[group]), value: m[group] }));
}

/** 接在后面的词像不像模型名：不能是 Key、日期、数字，也不能是普通单词。 */
function looksLikeModel(v: string, gap: string): boolean {
  if (!/[A-Za-z]/.test(v) || /^\d+[a-z]?$/i.test(v) || /^\d{4}-\d/.test(v)) return false;
  if (new RegExp(KEY_PREFIXED.source).test(v) || new RegExp(KEY_ZHIPU.source).test(v) || /^[0-9a-f-]{32,}$/i.test(v) || /[A-Za-z0-9]{20,}/.test(v)) return false;
  return gap.includes("、") || /[\d\-\/]/.test(v);
}

/** 一个标签后面写的全部模型名。 */
function modelsAfter(text: string, first: Hit): Hit[] {
  const out = [first];
  MODEL_NEXT.lastIndex = first.at + first.value.length;
  for (let m = MODEL_NEXT.exec(text); m && looksLikeModel(m[2], m[1]); m = MODEL_NEXT.exec(text)) {
    out.push({ at: MODEL_NEXT.lastIndex - m[2].length, value: m[2] });
  }
  return out;
}

export function parsePaste(input: string, now = new Date()): Found[] {
  const text = clean(input);

  const urlHits = hits(URL_RE, text)
    .map((h) => ({ at: h.at, raw: h.value, value: normalizeUrl(h.value) }))
    .filter((h) => hostOf(h.value) && !NOT_API.test(h.value));
  // 先把网址涂掉再找 Key，避免把网址里的字当成 Key
  const noUrl = text.replace(URL_RE, (s) => " ".repeat(s.length));

  const keyHits: Hit[] = [];
  for (const h of [...hits(KEY_PREFIXED, noUrl), ...hits(KEY_ZHIPU, noUrl), ...hits(KEY_LABELLED, noUrl, 1)]) {
    if (/^(?:your|xxx|example|api)[-_]?/i.test(h.value) || /x{6,}|\*{3,}|\.{3}/i.test(h.value)) continue; // 示例占位
    if (!keyHits.some((k) => k.value === h.value)) keyHits.push(h);
  }
  keyHits.sort((a, b) => a.at - b.at);
  const modelHits = hits(MODEL_LABELLED, noUrl, 1)
    .flatMap((h) => modelsAfter(noUrl, h))
    .filter((h) => !keyHits.some((k) => k.value === h.value));
  // 一行里只有一个网址或 Key 时，也算
  if (!keyHits.length) {
    for (const line of noUrl.split("\n")) {
      const v = line.trim();
      if (/^[A-Za-z0-9][A-Za-z0-9._-]{23,}$/.test(v) && /\d/.test(v) && /[A-Za-z]/.test(v)) keyHits.push({ at: noUrl.indexOf(v), value: v });
    }
  }

  const groups: (Found & { at: number })[] = [];
  const claudeHint = /ANTHROPIC_|anthropic-version|\/v1\/messages/i.test(text);
  const add = (url: string, at: number, raw = ""): Found & { at: number } => {
    const p = presetByUrl(url);
    // 内置平台只在路径不完整时补全，用户给的完整路径保留
    const finalUrl = p && new URL(url).pathname.length <= 1 ? p.url : url;
    const same = groups.find((g) => g.url === finalUrl);
    if (same) return same;
    const claude = /\/messages\/?$/i.test(raw) || /\/anthropic(?:\/|$)/i.test(url);
    const g = {
      at, presetId: p?.id ?? null, name: p?.name ?? hostOf(url), url: finalUrl, keys: [], models: [], expiry: {},
      format: claude ? "claude" : /\/(?:chat\/completions|responses)\/?$/i.test(raw) || (p && !claude) ? "openai" : claudeHint ? "claude" : "unknown",
      warnings: finalUrl.startsWith("http://") && !isLocal(hostOf(url)) ? ["insecure-http"] : [],
    } as Found & { at: number };
    groups.push(g);
    return g;
  };
  urlHits.forEach((u) => add(u.value, u.at, u.raw));

  const nearest = (at: number) => {
    const before = groups.filter((g) => g.url && g.at <= at).sort((a, b) => b.at - a.at)[0];
    return before ?? groups.filter((g) => g.url).sort((a, b) => a.at - b.at)[0];
  };
  const urlGroups = groups.length;
  for (const k of keyHits) {
    const p = PRESETS.find((x) => x.keyPattern?.test(k.value));
    // Key 的样子能认出平台，就归到那个平台；只有一个地址时听地址的（可能是中转站）
    let g = p && groups.find((x) => x.presetId === p.id);
    if (!g && urlGroups !== 1 && p) g = add(p.url, k.at);
    if (!g && urlGroups > 0) g = nearest(k.at);
    if (!g) {
      g = groups.find((x) => !x.url);
      if (!g) groups.push((g = { at: k.at, presetId: null, name: "", url: "", keys: [], models: [], expiry: {}, format: "unknown", warnings: ["missing-url"] }));
    }
    g.keys = uniq([...g.keys, k.value]);
  }
  for (const m of modelHits) {
    const g = nearest(m.at) ?? groups[0];
    if (g) g.models = uniq([...g.models, m.value]);
  }
  // 有效期：同一行的优先，其次是这把 Key 后面、下一把 Key 前面的，最后是整段共用的一个
  const dates = findExpiries(noUrl, now);
  const lineOf = (at: number) => noUrl.slice(0, at).split("\n").length;
  const taken = new Set<number>();
  keyHits.forEach((k, i) => {
    const next = keyHits[i + 1]?.at ?? Infinity;
    const d = dates.find((x) => lineOf(x.at) === lineOf(k.at) && (x.at > k.at ? x.at < next : i === 0 || x.at > keyHits[i - 1].at))
      ?? dates.find((x) => x.at > k.at && x.at < next);
    const g = groups.find((x) => x.keys.includes(k.value));
    if (d && g) { g.expiry[k.value] = d.value; taken.add(d.at); }
  });
  if (dates.length === 1 && (taken.size === 0 || (keyHits.length > 1 && dates[0].at > keyHits[keyHits.length - 1].at && lineOf(dates[0].at) !== lineOf(keyHits[keyHits.length - 1].at))))
    for (const g of groups) for (const k of g.keys) g.expiry[k] = dates[0].value;

  for (const g of groups) if (!g.keys.length) g.warnings.push("missing-key");
  return groups.map(({ at: _at, ...g }) => g);
}

/** 界面上只显示遮住的 Key。 */
export const maskKey = (k: string) => (k.length < 12 ? "••••" : `${k.slice(0, 4)}…${k.slice(-4)}`);
