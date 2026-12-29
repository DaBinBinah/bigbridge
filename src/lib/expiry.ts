// 大桥 BigBridge：Key 的有效期。
// 只写日期时，当天全天可用，第二天 0 点（用户电脑的时区）起停用。
export type Expiry = {
  date: string; // YYYY-MM-DD，用户电脑的时区
  time?: string; // HH:MM，平台给了具体时间才有
  estimated?: boolean; // 由“有效期 30 天”推算，要请用户确认
};
/** 没填是 null，用户选了“长期有效”是 "never"。两者界面文字不同，都不会自动停用。 */
export type Validity = Expiry | "never" | null;
export type ExpiryHit = { at: number; end: number; value: Expiry };

const pad = (n: number) => String(n).padStart(2, "0");
export const toDate = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
function make(y: number, m: number, d: number): string {
  const x = new Date(y, m - 1, d);
  return x.getFullYear() === y && x.getMonth() === m - 1 && x.getDate() === d ? toDate(x) : ""; // 2 月 30 日这类不存在的日期
}

const LABEL = /有效期|有效|到期|过期|失效|截止|截至|期限|\bexpir\w*|\bvalid\b/gi;
const MONTHS = "jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec";
const DATES: [RegExp, (m: RegExpMatchArray, now: Date) => Expiry | null][] = [
  // 2026-12-31T16:00:00Z、2026-12-31 23:59
  [/(?<!\d)(20\d\d)-(\d{1,2})-(\d{1,2})[T ](\d{1,2}):(\d{2})(?::\d{2}(?:\.\d+)?)?\s*(Z|[+-]\d{2}:?\d{2})?/g, (m) => {
    if (m[6]) {
      const z = m[6] === "Z" ? "Z" : m[6].replace(/^([+-]\d{2}):?(\d{2})$/, "$1:$2");
      const t = new Date(`${m[1]}-${pad(+m[2])}-${pad(+m[3])}T${pad(+m[4])}:${m[5]}:00${z}`);
      return isNaN(+t) ? null : { date: toDate(t), time: `${pad(t.getHours())}:${pad(t.getMinutes())}` };
    }
    const date = make(+m[1], +m[2], +m[3]);
    return date && +m[4] < 24 && +m[5] < 60 ? { date, time: `${pad(+m[4])}:${m[5]}` } : null;
  }],
  [/(?<!\d)(20\d\d)\s*[-\/.年]\s*(\d{1,2})\s*[-\/.月]\s*(\d{1,2})(?!\d)\s*[日号]?/g, (m) => { const date = make(+m[1], +m[2], +m[3]); return date ? { date } : null; }],
  [new RegExp(`\\b(${MONTHS})[a-z]*\\.?\\s+(\\d{1,2})(?:st|nd|rd|th)?,?\\s+(20\\d\\d)\\b`, "gi"), (m) => { const date = make(+m[3], MONTHS.split("|").indexOf(m[1].toLowerCase()) + 1, +m[2]); return date ? { date } : null; }],
  [new RegExp(`\\b(\\d{1,2})\\s+(${MONTHS})[a-z]*\\.?,?\\s+(20\\d\\d)\\b`, "gi"), (m) => { const date = make(+m[3], MONTHS.split("|").indexOf(m[2].toLowerCase()) + 1, +m[1]); return date ? { date } : null; }],
  // 没写年份：取今天起最近的那一天，请用户确认
  [/(?<![\d年]\s?)(\d{1,2})\s*月\s*(\d{1,2})\s*[日号]/g, (m, now) => {
    const y = now.getFullYear(); let date = make(y, +m[1], +m[2]);
    if (date && date < toDate(now)) date = make(y + 1, +m[1], +m[2]);
    return date ? { date, estimated: true } : null;
  }],
  // 有效期 30 天：从今天算起，请用户确认
  [/(?<!\d)(\d{1,4})\s*(天|日内|个月|days?|months?)/gi, (m, now) => {
    const n = +m[1]; if (!n) return null;
    if (/天|日内|day/i.test(m[2])) return { date: toDate(new Date(now.getFullYear(), now.getMonth(), now.getDate() + n)), estimated: true };
    const last = new Date(now.getFullYear(), now.getMonth() + n + 1, 0).getDate(); // 1 月 31 日加 1 个月是 2 月底
    return { date: toDate(new Date(now.getFullYear(), now.getMonth() + n, Math.min(now.getDate(), last))), estimated: true };
  }],
];

/** 只认“有效期、到期、expires”附近的日期，其他日期不算。text 要先用 clean() 处理。 */
export function findExpiries(text: string, now = new Date()): ExpiryHit[] {
  const out: ExpiryHit[] = [];
  let start = 0;
  for (const line of text.split("\n")) {
    const labels = [...line.matchAll(LABEL)].map((m) => [m.index ?? 0, (m.index ?? 0) + m[0].length]);
    const found: ExpiryHit[] = [];
    if (labels.length) for (const [re, fn] of DATES) for (const m of line.matchAll(re)) {
      const a = m.index ?? 0, b = a + m[0].length;
      if (found.some((f) => a < f.end && b > f.at)) continue;
      const near = labels.some(([s, e]) => (a >= e && a - e <= 30) || (s >= b && s - b <= 8));
      const value = near ? fn(m, now) : null;
      if (value) found.push({ at: a, end: b, value });
    }
    found.sort((x, y) => x.at - y.at);
    // “2026-12-01 至 2026-12-31”取后一个
    for (let i = 0; i < found.length; i++) {
      const n = found[i + 1];
      if (n && /^\s*(?:至|到|~|-|–|—|to|until)\s*$/i.test(line.slice(found[i].end, n.at))) continue;
      out.push({ at: start + found[i].at, end: start + found[i].end, value: found[i].value });
    }
    start += line.length + 1;
  }
  return out;
}

/** 停用的时刻（毫秒）。到了这个时刻就不能再用。 */
export function stopAt(e: Expiry): number {
  const [y, m, d] = e.date.split("-").map(Number);
  if (!e.time) return +new Date(y, m - 1, d + 1);
  const [h, min] = e.time.split(":").map(Number);
  return +new Date(y, m - 1, d, h, min);
}
export const isExpired = (e: Validity, now = new Date()) => !!e && e !== "never" && +now >= stopAt(e);

/** 离到期日还有几天，今天到期是 0。按日历算，不受夏令时影响。 */
export function daysLeft(e: Expiry, now = new Date()): number {
  const [y, m, d] = e.date.split("-").map(Number);
  return Math.round((Date.UTC(y, m - 1, d) - Date.UTC(now.getFullYear(), now.getMonth(), now.getDate())) / 864e5);
}

const WORDS = {
  zh: { none: "没填有效期", never: "长期有效", gone: (d: string) => `${d} 已过期`, today: (t = "") => (t ? `今天 ${t} 到期` : "今天到期"), left: (d: string, n: number) => `${d} 到期，剩 ${n} 天` },
  en: { none: "No expiry date", never: "Never expires", gone: (d: string) => `Expired ${d}`, today: (t = "") => (t ? `Expires today ${t}` : "Expires today"), left: (d: string, n: number) => `Expires ${d}, ${n} day${n > 1 ? "s" : ""} left` },
};
export type ExpiryTone = "normal" | "soon" | "expired";

/** 界面文字和颜色。所有页面都用这一个函数，保证写法一样。 */
export function expiryView(e: Validity, now = new Date(), lang: keyof typeof WORDS = "zh"): { text: string; tone: ExpiryTone } {
  const w = WORDS[lang];
  if (!e) return { text: w.none, tone: "normal" };
  if (e === "never") return { text: w.never, tone: "normal" };
  if (isExpired(e, now)) return { text: w.gone(e.date), tone: "expired" };
  const n = daysLeft(e, now);
  if (n === 0) return { text: w.today(e.time), tone: "soon" };
  return { text: w.left(e.date, n), tone: n <= 7 ? "soon" : "normal" };
}

/** 存进数据库的写法：空 = 没填，never，2026-12-31，2026-12-31 18:00。 */
export const saveText = (e: Validity) => (!e ? "" : e === "never" ? e : e.time ? `${e.date} ${e.time}` : e.date);
export function fromText(s: string): Validity {
  if (!s || s === "never") return s ? "never" : null;
  const [date, time] = s.split(" ");
  return time ? { date, time } : { date };
}
