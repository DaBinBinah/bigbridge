import { describe, expect, it } from "vitest";
import { day, key, platform, records } from "@/test/sample";
import { fromText, saveText } from "./expiry";
import { dicts, reasonText, translator } from "./i18n";
import { cardText } from "./share";
import { howLong, keyLook, platformExpiry, platformLook, switchText } from "./status";
import { tokenText } from "./tokens";

const t = translator("zh");
const now = +new Date(2026, 11, 29, 13);
const look = (over: Parameters<typeof platform>[0]) => platformLook(platform(over), now, t);
const cooling = (ms: number) => key({ status: "cooling", reason: "rate_limit", cooldownUntil: now + ms });
const until = (expiry: string) => key({ expiry });

describe("平台状态", () => {
  it("全部可用时只写“可用”", () => {
    expect(look({ keys: [key(), key()] })).toEqual({ tone: "ok", text: "可用" });
  });
  it("有的 Key 在休息，写出几把可用", () => {
    expect(look({ keys: [key(), key(), cooling(5000)] })).toEqual({ tone: "ok", text: "可用 · 2 / 3" });
  });
  it("关掉的、失效的、过期的 Key 也算在总数里", () => {
    expect(look({ keys: [key(), key({ enabled: false }), key({ status: "invalid" }), until("2026-12-28")] }).text).toBe("可用 · 1 / 4");
  });
  it("全在休息时，按最早回来的那把算", () => {
    expect(look({ keys: [cooling(600_000), cooling(272_000)] })).toEqual({ tone: "rest", text: "休息中 · 4 分钟后回来" });
  });
  it("有的失效、有的休息，算休息中", () => {
    expect(look({ keys: [key({ status: "invalid" }), cooling(60_000)] }).tone).toBe("rest");
  });
  it("平台整体休息时，Key 没问题也算休息", () => {
    expect(look({ restUntil: now + 40_000 }).text).toBe("休息中 · 40 秒后回来");
  });
  it("休息时间一到就恢复可用", () => {
    expect(look({ keys: [cooling(0)], restUntil: now }).tone).toBe("ok");
  });
  it("Key 全失效", () => {
    expect(look({ keys: [key({ status: "invalid" })] })).toEqual({ tone: "bad", text: "Key 失效，点这里换" });
    expect(look({ keys: [key({ status: "invalid" })], restUntil: now + 9000 }).tone).toBe("bad");
    expect(look({ keys: [key({ status: "invalid" }), until("2026-12-28")] }).text).toBe("Key 失效，点这里换");
  });
  it("全部过期才算已过期", () => {
    expect(look({ keys: [until("2026-12-28"), until("2026-12-01")] })).toEqual({ tone: "bad", text: "已过期，点这里换" });
    expect(look({ keys: [until("2026-12-28"), until("never")] }).tone).toBe("ok");
    expect(look({ keys: [until("2026-12-29")] }).tone).toBe("ok");
  });
  it("平台关掉，或 Key 全关掉", () => {
    expect(look({ enabled: false }).text).toBe("已关闭");
    expect(look({ keys: [key({ enabled: false })] }).text).toBe("已关闭");
  });
  it("没用过，或还没有 Key", () => {
    expect(look({ keys: [key({ status: "unknown" })] })).toEqual({ tone: "off", text: "未测试" });
    expect(look({ keys: [] }).text).toBe("未测试");
  });
  it("托盘小窗里写得更短", () => {
    const short = (over: Parameters<typeof platform>[0]) => platformLook(platform(over), now, t, true).text;
    expect(short({ keys: [until("2026-12-31"), key()] })).toBe("可用，剩 2 天");
    expect(short({ keys: [until("2026-12-29")] })).toBe("可用，今天到期");
    expect(short({ keys: [until("2027-03-31")] })).toBe("可用");
    expect(short({ keys: [cooling(272_000)] })).toBe("4 分钟后回来");
    expect(short({ keys: [until("2026-12-28")] })).toBe("已过期");
  });
});

describe("有效期那一行", () => {
  const line = (...e: string[]) => platformExpiry(platform({ keys: e.map(until) }), now, t, "zh");
  it("只有一把就写它自己的", () => {
    expect(line("2027-03-31")).toEqual({ text: "2027-03-31 到期，剩 92 天", tone: "normal" });
    expect(line("never")!.text).toBe("长期有效");
    expect(line("")!.text).toBe("没填有效期");
  });
  it("多把时写最早到期的那把，跳过已经过期的", () => {
    expect(line("2027-06-30", "2026-12-28", "2026-12-31", "never")).toEqual({ text: "最早 2026-12-31 到期，剩 2 天", tone: "soon" });
  });
  it("没填不等于长期有效", () => {
    expect(line("never", "never")!.text).toBe("长期有效");
    expect(line("never", "")!.text).toBe("没填有效期");
  });
  it("全部过期时写最后过期的那天", () => {
    expect(line("2026-12-01", "2026-12-28")).toEqual({ text: "2026-12-28 已过期", tone: "expired" });
  });
  it("存取写法来回不变", () => {
    for (const s of ["", "never", "2026-12-31", "2026-12-31 18:00"]) expect(saveText(fromText(s))).toBe(s);
  });
  it("测试数据里的日期算得对", () => {
    expect(day(now, 3)).toBe("2027-01-01");
  });
});

describe("Key 状态", () => {
  it("过期比别的状态优先，关掉的最优先", () => {
    expect(keyLook(until("2026-12-28"), now, t)).toEqual({ tone: "bad", text: "已过期" });
    expect(keyLook({ ...until("2026-12-28"), enabled: false }, now, t).text).toBe("已关闭");
    expect(keyLook(cooling(41_000), now, t, true)).toEqual({ tone: "rest", text: "休息中" });
    expect(keyLook(key(), now, t, true).text).toBe("正在用");
  });
  it("时间说人话", () => {
    expect([1, 59_000, 60_000, 299_000, 3_600_000, 3_900_000].map((n) => howLong(n, t))).toEqual(["1 秒", "59 秒", "1 分钟", "4 分钟", "1 小时", "1 小时 5 分钟"]);
  });
});

describe("Token 数字", () => {
  it("中文按万和亿", () => {
    const cases: [number, string][] = [
      [0, "0"], [8640, "8,640"], [9999, "9,999"], [10_000, "1 万"], [86_400, "8.6 万"], [152_000, "15.2 万"], [999_999, "99.9 万"],
      [1_860_000, "186 万"], [13_400_000, "1,340 万"], [99_999_999, "9,999 万"], [100_000_000, "1 亿"], [123_000_000, "1.2 亿"], [12_300_000_000, "123 亿"],
    ];
    for (const [n, want] of cases) expect(tokenText(n, "zh"), String(n)).toBe(want);
  });
  it("英文按 K、M、B", () => {
    expect([8640, 86_400, 1_860_000, 1.2e9].map((n) => tokenText(n, "en"))).toEqual(["8,640", "86.4K", "1.8M", "1.2B"]);
  });
  it("分享图上只有这些字", () => {
    const c = { today: 86_400, all: 13_400_000, big: "today", date: "2026-12-29", lang: "zh" } as const;
    expect(Object.values(cardText(c)).flat()).toEqual(["大桥 BigBridge", "2026-12-29", "我今天用了", "8.6 万", "累计", "1,340 万", "免费 AI 额度，大桥全接上", "bigbridge.szb123.com"]);
    expect(cardText({ ...c, big: "all" })).toMatchObject({ lead: "我一共用了", big: "1,340 万", small: ["今天", "8.6 万"] });
  });
});

describe("文案", () => {
  it("切换过程写清楚", () => {
    const r = records(now)[3];
    expect(switchText(r, t)).toBe("OpenRouter 主号 额度用完，换到 硅基流动 主号");
    r.switches.push({ platform: "Groq", keyLabel: "主号", reason: "expired" });
    expect(switchText(r, t)).toBe("OpenRouter 主号 额度用完，换到 Groq 主号，Groq 主号 过期，换到 硅基流动 主号");
    expect(switchText(records(now)[1], t)).toBe("备用 被限流，换到 小号");
  });
  it("中英文的占位符一一对应", () => {
    const holes = (s: string) => (s.match(/\{\w+\}/g) ?? []).sort();
    for (const k of Object.keys(dicts.zh) as (keyof typeof dicts.zh)[]) {
      expect(holes(dicts.en[k]), k).toEqual(holes(dicts.zh[k]));
    }
  });
  it("界面里没有难懂的词", () => {
    const all = Object.values(dicts.zh).join("\n");
    for (const w of [/base ?url/i, /endpoint/i, /provider/i, /熔断/, /转发/, /429/, /401/]) expect(all).not.toMatch(w);
  });
  it("没见过的原因代号原样显示", () => {
    expect(reasonText(t, "whatever")).toBe("whatever");
  });
});
