import { describe, expect, it } from "vitest";
import { key, platform, records } from "@/test/sample";
import { dicts, reasonText, translator } from "./i18n";
import { clock, keyLook, platformLook, switchText } from "./status";

const t = translator("zh");
const now = 1_000_000;
const look = (over: Parameters<typeof platform>[0]) => platformLook(platform(over), now, t);
const cooling = (ms: number) => key({ status: "cooling", reason: "rate_limit", cooldownUntil: now + ms });

describe("平台状态", () => {
  it("全部可用时只写“可用”", () => {
    expect(look({ keys: [key(), key()] })).toEqual({ tone: "ok", text: "可用" });
  });
  it("有的 Key 在休息，写出几把可用", () => {
    expect(look({ keys: [key(), key(), cooling(5000)] })).toEqual({ tone: "ok", text: "可用 · 2 / 3" });
  });
  it("关掉的和失效的 Key 也算在总数里", () => {
    expect(look({ keys: [key(), key({ enabled: false }), key({ status: "invalid" })] }).text).toBe("可用 · 1 / 3");
  });
  it("全在休息时，倒计时按最早回来的那把算", () => {
    expect(look({ keys: [cooling(600_000), cooling(272_000)] })).toEqual({ tone: "rest", text: "休息中 · 04:32 后回来" });
  });
  it("有的失效、有的休息，算休息中", () => {
    expect(look({ keys: [key({ status: "invalid" }), cooling(60_000)] }).tone).toBe("rest");
  });
  it("平台整体休息时，Key 没问题也算休息", () => {
    expect(look({ restUntil: now + 60_000 }).text).toBe("休息中 · 01:00 后回来");
  });
  it("休息时间一到就恢复可用", () => {
    expect(look({ keys: [cooling(0)], restUntil: now }).tone).toBe("ok");
  });
  it("Key 全失效", () => {
    expect(look({ keys: [key({ status: "invalid" })] })).toEqual({ tone: "bad", text: "Key 失效，点开更换" });
    expect(look({ keys: [key({ status: "invalid" })], restUntil: now + 9000 }).tone).toBe("bad");
  });
  it("平台关掉，或 Key 全关掉", () => {
    expect(look({ enabled: false }).text).toBe("已关闭");
    expect(look({ keys: [key({ enabled: false })] }).text).toBe("已关闭");
  });
  it("没用过，或还没有 Key", () => {
    expect(look({ keys: [key({ status: "unknown" })] })).toEqual({ tone: "off", text: "未测试" });
    expect(look({ keys: [] }).text).toBe("未测试");
  });
});

describe("Key 状态", () => {
  it("休息时写出原因和倒计时", () => {
    expect(keyLook(cooling(41_000), now, t)).toEqual({ tone: "rest", text: "限流 · 00:41 后回来" });
  });
  it("额度用完可能要等几个小时", () => {
    expect(clock(3_723_000)).toBe("1:02:03");
  });
});

describe("文案", () => {
  it("切换过程写清楚", () => {
    const r = records(now)[0];
    expect(switchText(r, t)).toBe("智谱 主号 限流，换到 硅基流动 小号");
    r.switches.push({ platform: "Groq", keyLabel: "主号", reason: "invalid" });
    expect(switchText(r, t)).toBe("智谱 主号 限流，换到 Groq 主号，Groq 主号 Key 失效，换到 硅基流动 小号");
  });
  it("中英文的占位符一一对应", () => {
    const holes = (s: string) => (s.match(/\{\w+\}/g) ?? []).sort();
    for (const k of Object.keys(dicts.zh) as (keyof typeof dicts.zh)[]) {
      expect(holes(dicts.en[k]), k).toEqual(holes(dicts.zh[k]));
    }
  });
  it("没见过的原因代号原样显示", () => {
    expect(reasonText(t, "whatever")).toBe("whatever");
  });
});
