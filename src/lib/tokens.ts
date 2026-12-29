import type { Lang } from "./i18n";

/** 1 万以下写完整数字；以上写“8.6 万”“186 万”“1.2 亿”。只舍不入，不把数字说大。 */
export function tokenText(n: number, lang: Lang): string {
  const steps: [number, string][] = lang === "en" ? [[1e9, "B"], [1e6, "M"], [1e3, "K"]] : [[1e8, " 亿"], [1e4, " 万"]];
  const step = n >= 1e4 && steps.find(([size]) => n >= size);
  if (!step) return n.toLocaleString("en-US");
  const v = n / step[0];
  return (v >= 100 ? Math.floor(v) : Math.floor(v * 10 + 1e-6) / 10).toLocaleString("en-US") + step[1];
}
