import type { KeyView, Platform, RequestRecord, Snapshot } from "@/lib/types";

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
  ...over,
});

export const platform = (over: Partial<Platform> = {}): Platform => ({
  id: nextId++,
  preset: "zhipu",
  name: "智谱 GLM",
  apiUrl: "https://open.bigmodel.cn/api/paas/v4",
  format: "openai",
  enabled: true,
  model: "glm-4.5-flash",
  models: ["glm-4.5-flash", "glm-4.6"],
  lastError: "",
  restUntil: null,
  keys: [key()],
  ...over,
});

/** 和 layout.png 一样的五个平台。 */
export function sample(now: number): Snapshot {
  return {
    platforms: [
      platform({ id: 101, keys: [key({ id: 1 }), key({ id: 2, label: "小号", masked: "9c1e…77ab" })] }),
      platform({
        id: 102,
        preset: "siliconflow",
        name: "硅基流动",
        apiUrl: "https://api.siliconflow.cn/v1",
        keys: [
          key({ id: 3 }),
          key({ id: 4, label: "小号", masked: "sk-q…1x8d", status: "cooling", reason: "rate_limit", cooldownUntil: now + 41_000, lastError: "请求太多，平台让先等一会儿" }),
          key({ id: 5, label: "备用", masked: "sk-m…04tz" }),
        ],
      }),
      platform({
        id: 103,
        preset: "openrouter",
        name: "OpenRouter",
        apiUrl: "https://openrouter.ai/api/v1",
        keys: [key({ id: 6, masked: "sk-o…b3e1", status: "cooling", reason: "rate_limit", cooldownUntil: now + 272_000 })],
      }),
      platform({
        id: 104,
        preset: "groq",
        name: "Groq",
        apiUrl: "https://api.groq.com/openai/v1",
        keys: [key({ id: 7, masked: "gsk_…Zk2P", status: "invalid", reason: "invalid", lastError: "平台说这把 Key 不对（401）" })],
      }),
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
    current: { platform: "智谱 GLM", keyLabel: "主号" },
    settings: { port: 8866, closeToTray: true, proxyEnabled: false, proxyUrl: "", language: "zh", theme: "system", strategy: "rotate" },
    today: { requests: 128, switches: 6 },
    address: "http://127.0.0.1:8866/v1",
    localKey: "bb-7…k3Qd",
    version: "0.1.0",
  };
}

export const records = (now: number): RequestRecord[] => [
  { id: 3, ts: now - 5_000, platform: "硅基流动", keyLabel: "小号", model: "auto", actualModel: "Qwen/Qwen3-8B", result: "ok", statusCode: 200, durationMs: 2340, switches: [{ platform: "智谱", keyLabel: "主号", reason: "rate_limit" }] },
  { id: 2, ts: now - 65_000, platform: "智谱 GLM", keyLabel: "主号", model: "auto", actualModel: "glm-4.5-flash", result: "ok", statusCode: 200, durationMs: 830, switches: [] },
  { id: 1, ts: now - 125_000, platform: "Groq", keyLabel: "主号", model: "llama-3.3-70b-versatile", actualModel: "llama-3.3-70b-versatile", result: "bad_request", statusCode: 400, durationMs: 210, switches: [] },
];
