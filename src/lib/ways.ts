import { expiryView, fromText } from "./expiry";
import type { T } from "./i18n";
import { canUseKey, resting, usedUp } from "./status";
import type { KeyView, Platform, Snapshot } from "./types";

/** 能排上号的平台：开着，至少有一把 Key 没过期、没失效。正在休息的也算。 */
export const canUse = (p: Platform, now: number) => p.enabled && p.keys.some((k) => canUseKey(k, now));

export const soonKey = (k: KeyView, now: number) => canUseKey(k, now) && expiryView(fromText(k.expiry), new Date(now)).tone === "soon";

/** 从上往下给能用的平台编号，从 1 开始。 */
export function ranks(platforms: Platform[], now: number): Map<number, number> {
  return new Map(platforms.filter((p) => canUse(p, now)).map((p, i) => [p.id, i + 1]));
}

/** 单独用选中的平台。选的是某把 Key 时，算它所在的平台。 */
export const chosen = (d: Snapshot) => d.platforms.find((p) => p.id === d.only?.platform || p.keys.some((k) => k.id === d.only?.key));

/** “正在用”下面那句话。 */
export function usingWhy(d: Snapshot, now: number, t: T): string {
  if (d.settings.strategy === "one") return t("usingOne");
  if (d.platforms.flatMap((p) => (p.enabled ? p.keys.filter((k) => canUseKey(k, now)) : [])).length < 2) return t("usingAlone");
  const p = d.platforms.find((x) => x.keys.some((k) => k.id === d.current?.keyId));
  const k = p?.keys.find((x) => x.id === d.current?.keyId);
  if (d.settings.strategy === "rotate") return t(k && soonKey(k, now) ? "usingSoon" : "usingSub");
  const all = ranks(d.platforms, now);
  const n = p && all.get(p.id);
  if (!n || all.size < 2) return t("usingSub");
  if (n === 1) return t("usingFirst");
  // 换到了后面：说清楚前面那个怎么了
  const top = d.platforms.find((x) => all.get(x.id) === 1)!;
  return resting(top, now) ? t(usedUp(top, now) ? "usingAfterUsedUp" : "usingAfterRest", { name: top.name, n }) : t("usingSub");
}
