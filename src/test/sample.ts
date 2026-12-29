import type { KeyView, Model, Platform, RequestRecord, Snapshot } from "@/lib/types";

let nextId = 1;

export const key = (over: Partial<KeyView> = {}): KeyView => ({
  id: nextId++,
  label: "主号",
  masked: "sk-a…9f2c",
  enabled: true,
  status: "ok",
  reason: "",
  cooldownUntil: null,
  lastError: "",
  lastUsedAt: null,
  expiry: "",
  ...over,
});

export const model = (name: string, over: Partial<Model> = {}): Model => ({ name, manual: false, untested: false, ...over });

export const platform = (over: Partial<Platform> = {}): Platform => ({
  id: nextId++,
  preset: "zhipu",
  name: "智谱 GLM",
  apiUrl: "https://open.bigmodel.cn/api/paas/v4",
  format: "openai",
  enabled: true,
  model: "glm-4.5-flash",
  models: [model("glm-4.5-flash"), model("glm-4.6")],
  listed: true,
  modelNote: null,
  lastError: "",
  restUntil: null,
  keys: [key()],
  ...over,
});

/** 从 now 起第 n 天的日期 */
export const day = (now: number, n: number) => {
  const d = new Date(now);
  d.setDate(d.getDate() + n);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
};

/** 和设计稿一样的五个平台。 */
export function sample(now: number): Snapshot {
  return {
    platforms: [
      platform({ id: 101, keys: [key({ id: 1, expiry: "never" }), key({ id: 2, label: "小号", masked: "9c1e…77ab", expiry: "never" })] }),
      platform({
        id: 102,
        preset: "siliconflow",
        name: "硅基流动",
        apiUrl: "https://api.siliconflow.cn/v1",
        model: "Qwen/Qwen3-8B",
        models: ["Qwen/Qwen3-8B", "Qwen/Qwen3-32B", "deepseek-ai/DeepSeek-V3"].map((m) => model(m)),
        keys: [
          key({ id: 3, masked: "sk-7…3e1a", expiry: day(now, 2) }),
          key({ id: 4, label: "小号", masked: "sk-b…90cd", expiry: day(now, 183) }),
          key({ id: 5, label: "备用", masked: "sk-2…f47b", expiry: "never", status: "cooling", reason: "rate_limit", cooldownUntil: now + 41_000, lastError: "请求太多，平台让先等一会儿" }),
        ],
      }),
      platform({
        id: 103,
        preset: "openrouter",
        name: "OpenRouter",
        apiUrl: "https://openrouter.ai/api/v1",
        keys: [key({ id: 6, masked: "sk-o…b3e1", expiry: day(now, 92), status: "cooling", reason: "rate_limit", cooldownUntil: now + 272_000 })],
      }),
      platform({ id: 104, preset: "groq", name: "Groq", apiUrl: "https://api.groq.com/openai/v1", keys: [key({ id: 7, masked: "gsk_…Zk2P", expiry: day(now, -1) })] }),
      platform({
        id: 105,
        preset: "modelscope",
        name: "魔搭 ModelScope",
        apiUrl: "https://api-inference.modelscope.cn/v1",
        enabled: false,
        keys: [key({ id: 8, masked: "ms-1…c0de" })],
      }),
    ],
    status: { running: true, error: "" },
    current: { platform: "智谱 GLM", keyLabel: "主号", keyId: 1 },
    only: null,
    stopped: null,
    notice: null,
    settings: { port: 8866, closeToTray: true, remindExpiry: true, proxyEnabled: false, proxyUrl: "", language: "zh", theme: "system", strategy: "rotate" },
    today: { requests: 128, switches: 6 },
    tokens: { today: 86_400, week: 152_000, month: 1_860_000, quarter: 5_200_000, year: 13_400_000, all: 13_400_000 },
    connected: false,
    address: "http://127.0.0.1:8866/v1",
    localKey: "bb-4…c81f",
    version: "0.1.0",
    update: null,
  };
}

export function records(now: number): RequestRecord[] {
  const row = (id: number, ago: number, who: string, actualModel: string, tokens: number, sec: number, over: Partial<RequestRecord> = {}): RequestRecord => {
    const [platform, keyLabel] = who.split("·");
    return { id, ts: now - ago * 60_000, platform, keyLabel, model: "auto", actualModel, result: "ok", statusCode: 200, durationMs: sec * 1000, switches: [], tokens, tokensEstimated: false, ...over };
  };
  const from = (who: string, reason: string) => {
    const [platform, keyLabel] = who.split("·");
    return { switches: [{ platform, keyLabel, reason }] };
  };
  return [
    row(6, 0, "智谱 GLM·主号", "GLM-4.5-Flash", 1280, 1.2),
    row(5, 1, "硅基流动·小号", "Qwen/Qwen3-8B", 3460, 0.9, from("硅基流动·备用", "rate_limit")),
    row(4, 4, "智谱 GLM·主号", "GLM-4.5-Flash", 2150, 1.4),
    row(3, 7, "硅基流动·主号", "Qwen/Qwen3-8B", 5920, 1.1, from("OpenRouter·主号", "quota")),
    row(2, 8, "智谱 GLM·小号", "GLM-4.5-Flash", 860, 1.3, from("Groq·主号", "expired")),
    row(1, 14, "智谱 GLM·主号", "GLM-4.5-Flash", 410, 8, { result: "interrupted", tokensEstimated: true }),
  ];
}
