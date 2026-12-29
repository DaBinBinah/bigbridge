import { daysLeft, expiryView, fromText, isExpired, stopAt, type Expiry, type ExpiryTone } from "./expiry";
import { reasonText, type Lang, type T } from "./i18n";
import type { KeyView, Platform, RequestRecord } from "./types";

export type Tone = "ok" | "rest" | "bad" | "off";
export interface Look {
  tone: Tone;
  text: string;
}

/** 还要多久：40 秒、4 分钟、1 小时 5 分钟。 */
export function howLong(ms: number, t: T): string {
  const s = Math.max(1, Math.ceil(ms / 1000));
  if (s < 60) return t("nSec", { n: s });
  const m = Math.floor(s / 60);
  if (m < 60) return t("nMin", { n: m });
  const h = t("nHour", { n: Math.floor(m / 60) });
  return m % 60 ? `${h} ${t("nMin", { n: m % 60 })}` : h;
}

export const restLeft = (k: KeyView, now: number) => Math.max(0, (k.cooldownUntil ?? 0) - now);
export const keyExpired = (k: KeyView, now: number) => isExpired(fromText(k.expiry), new Date(now));

/** 开着、没过期、没失效。正在休息的也算，它会自己回来。 */
export const canUseKey = (k: KeyView, now: number) => k.enabled && k.status !== "invalid" && !keyExpired(k, now);

const alive = (p: Platform, now: number) => p.keys.filter((k) => canUseKey(k, now));

/** 能用的 Key 都在休息，或者平台出错正在休息。 */
export const resting = (p: Platform, now: number) => (p.restUntil ?? 0) > now || alive(p, now).every((k) => restLeft(k, now) > 0);
/** 是因为额度用完才休息的。 */
export const usedUp = (p: Platform, now: number) => {
  const all = alive(p, now);
  return all.length > 0 && all.every((k) => restLeft(k, now) > 0 && k.reason === "quota");
};

/** 平台那一行的状态。short 是托盘小窗里的短写法。 */
export function platformLook(p: Platform, now: number, t: T, short = false): Look {
  const on = p.keys.filter((k) => k.enabled);
  if (!p.enabled || (p.keys.length > 0 && !on.length)) return { tone: "off", text: t("off") };
  if (!on.length) return { tone: "off", text: t("untested") };
  if (on.every((k) => keyExpired(k, now))) return { tone: "bad", text: t(short ? "expired" : "expiredSwap") };

  const live = alive(p, now);
  if (!live.length) return { tone: "bad", text: t(short ? "invalid" : "invalidSwap") };
  const ready = live.filter((k) => !restLeft(k, now));
  const platformRest = Math.max(0, (p.restUntil ?? 0) - now);
  if (platformRest || !ready.length) {
    const left = howLong(Math.max(platformRest, Math.min(...live.map((k) => restLeft(k, now)))), t);
    return { tone: "rest", text: t(short ? "backIn" : usedUp(p, now) ? "usedUp" : "resting", { t: left }) };
  }
  if (ready.every((k) => k.status === "unknown")) return { tone: "off", text: t("untested") };
  if (short) {
    const e = earliest(p, now);
    const n = e && daysLeft(e, new Date(now));
    if (n !== null && n <= 7) return { tone: "ok", text: n ? t("okLeft", { n }) : t("okToday") };
    return { tone: "ok", text: t("available") };
  }
  const part = ready.length < p.keys.length ? ` · ${ready.length} / ${p.keys.length}` : "";
  return { tone: "ok", text: t("available") + part };
}

const dates = (p: Platform) => {
  const on = p.keys.filter((k) => k.enabled);
  return (on.length ? on : p.keys).map((k) => fromText(k.expiry));
};
const isDate = (e: unknown): e is Expiry => !!e && e !== "never";

/** 还没过期的里面，最早到期的那个日期。 */
function earliest(p: Platform, now: number): Expiry | null {
  const at = new Date(now);
  const list = dates(p).filter(isDate).filter((e) => !isExpired(e, at));
  return list.sort((a, b) => stopAt(a) - stopAt(b))[0] ?? null;
}

/** 平台那一行下面的有效期。 */
export function platformExpiry(p: Platform, now: number, t: T, lang: Lang): { text: string; tone: ExpiryTone } | null {
  const all = dates(p);
  if (!all.length) return null;
  const at = new Date(now);
  const first = earliest(p, now);
  if (first) {
    const v = expiryView(first, at, lang);
    return all.length > 1 ? { ...v, text: t("earliest", { t: v.text.replace(/^Expires /, "") }) } : v;
  }
  if (all.every(isDate)) return expiryView(all.filter(isDate).sort((a, b) => stopAt(b) - stopAt(a))[0], at, lang);
  const rest = all.filter((e) => !isDate(e));
  return expiryView(rest.every((e) => e === "never") ? "never" : null, at, lang);
}

export function keyLook(k: KeyView, now: number, t: T, using = false): Look {
  if (!k.enabled) return { tone: "off", text: t("off") };
  if (keyExpired(k, now)) return { tone: "bad", text: t("expired") };
  if (k.status === "invalid") return { tone: "bad", text: t("dead") };
  if (restLeft(k, now)) return { tone: "rest", text: t("restingShort") };
  if (using) return { tone: "ok", text: t("using") };
  return k.status === "unknown" ? { tone: "off", text: t("untested") } : { tone: "ok", text: t("available") };
}

/** “智谱 主号 被限流，换到 硅基流动 小号”；同一个平台里换就不重复写平台名。 */
export function switchText(r: RequestRecord, t: T): string {
  const oneSite = r.switches.every((s) => s.platform === r.platform);
  const who = (x: { platform: string; keyLabel: string }) => (oneSite ? x.keyLabel : `${x.platform} ${x.keyLabel}`);
  return r.switches
    .map((s, i) => t("switchLine", { from: who(s), why: reasonText(t, s.reason), to: who(r.switches[i + 1] ?? r) }))
    .join(t("sep"));
}

export const host = (url: string) => {
  try {
    return new URL(url).host;
  } catch {
    return url;
  }
};

/** 850 毫秒 → 0.9 */
export const seconds = (ms: number) => (ms / 1000).toFixed(ms < 100_000 ? 1 : 0);
