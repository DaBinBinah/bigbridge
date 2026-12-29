import { reasonText, type T } from "./i18n";
import type { KeyView, Platform, RequestRecord } from "./types";

export type Tone = "ok" | "rest" | "bad" | "off";
export interface Look {
  tone: Tone;
  text: string;
}

/** 倒计时：04:32，超过一小时写成 1:02:03。 */
export function clock(ms: number): string {
  const s = Math.max(0, Math.ceil(ms / 1000));
  const two = (n: number) => String(n).padStart(2, "0");
  const [h, m, sec] = [Math.floor(s / 3600), Math.floor(s / 60) % 60, s % 60];
  return h ? `${h}:${two(m)}:${two(sec)}` : `${two(m)}:${two(sec)}`;
}

export const restLeft = (k: KeyView, now: number) => Math.max(0, (k.cooldownUntil ?? 0) - now);

/** 平台那一行的状态，只有五种：可用、休息中、Key 失效、已关闭、未测试。 */
export function platformLook(p: Platform, now: number, t: T): Look {
  const on = p.keys.filter((k) => k.enabled);
  if (!p.enabled || (p.keys.length > 0 && on.length === 0)) return { tone: "off", text: t("off") };

  const alive = on.filter((k) => k.status !== "invalid");
  const ready = alive.filter((k) => !restLeft(k, now));
  const platformRest = Math.max(0, (p.restUntil ?? 0) - now);
  if (alive.length && (platformRest || !ready.length)) {
    const soonest = Math.min(...alive.map((k) => restLeft(k, now)));
    return { tone: "rest", text: t("resting", { t: clock(Math.max(platformRest, soonest)) }) };
  }
  if (ready.length) {
    if (ready.every((k) => k.status === "unknown")) return { tone: "off", text: t("untested") };
    const part = ready.length < p.keys.length ? ` · ${ready.length} / ${p.keys.length}` : "";
    return { tone: "ok", text: t("available") + part };
  }
  return on.length ? { tone: "bad", text: t("invalid") } : { tone: "off", text: t("untested") };
}

export function keyLook(k: KeyView, now: number, t: T): Look {
  if (!k.enabled) return { tone: "off", text: t("keyOff") };
  if (k.status === "invalid") return { tone: "bad", text: t("keyInvalid") };
  const left = restLeft(k, now);
  if (left) return { tone: "rest", text: t("keyResting", { why: reasonText(t, k.reason), t: clock(left) }) };
  return k.status === "unknown" ? { tone: "off", text: t("untested") } : { tone: "ok", text: t("keyOk") };
}

/** “智谱 主号 限流，换到 硅基流动 小号” */
export function switchText(r: RequestRecord, t: T): string {
  const who = (x: { platform: string; keyLabel: string }) => `${x.platform} ${x.keyLabel}`;
  return r.switches
    .map((s, i) =>
      t("switchLine", { from: who(s), why: reasonText(t, s.reason), to: who(r.switches[i + 1] ?? r) }),
    )
    .join(t("sep"));
}

export const host = (url: string) => {
  try {
    return new URL(url).host;
  } catch {
    return url;
  }
};

/** 128 毫秒 → 0.1 秒 */
export const seconds = (ms: number) => `${(ms / 1000).toFixed(ms < 100_000 ? 1 : 0)} s`;
