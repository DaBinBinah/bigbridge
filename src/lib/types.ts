export type KeyStatus = "unknown" | "ok" | "cooling" | "invalid";
export type Format = "openai" | "claude";

export interface KeyView {
  id: number;
  label: string;
  masked: string;
  enabled: boolean;
  status: KeyStatus;
  reason: string;
  cooldownUntil: number | null;
  lastError: string;
  lastUsedAt: number | null;
  /** 写法见 expiry.ts 的 saveText */
  expiry: string;
}

export interface Model {
  name: string;
  /** 用户手动加的，可以删 */
  manual: boolean;
  untested: boolean;
}

export interface Platform {
  id: number;
  preset: string;
  name: string;
  apiUrl: string;
  format: Format;
  enabled: boolean;
  model: string;
  models: Model[];
  /** 平台自己给出过模型列表 */
  listed: boolean;
  /** 默认模型平台上没有，被自动换掉了；now 是空的表示没有能换的 */
  modelNote: { gone: string; now: string } | null;
  lastError: string;
  restUntil: number | null;
  keys: KeyView[];
}

export type Strategy = "rotate" | "drain" | "one";

export interface Settings {
  port: number;
  closeToTray: boolean;
  remindExpiry: boolean;
  proxyEnabled: boolean;
  proxyUrl: string;
  language: "zh" | "en";
  theme: "system" | "light" | "dark";
  /** 轮流用 | 用完再换 | 单独用 */
  strategy: Strategy;
}

export interface Totals {
  today: number;
  week: number;
  month: number;
  quarter: number;
  year: number;
  all: number;
}

/** 单独用时选中的平台或 Key，两个里只有一个 */
export type Only = { platform: number; key?: undefined } | { key: number; platform?: undefined };

export interface Snapshot {
  platforms: Platform[];
  status: { running: boolean; error: string };
  current: { platform: string; keyLabel: string; keyId: number } | null;
  /** 不是单独用时是 null */
  only: Only | null;
  /** 单独用的那个不能用了，已经停下。until 是恢复的时间，要用户自己处理的是 null */
  stopped: { name: string; reason: "quota" | "rate_limit" | "forbidden" | "error" | "expired" | "invalid" | "off" | "empty"; until: number | null } | null;
  /** 软件自己改了用法，看过后清掉 */
  notice: { kind: "moved" | "deleted"; name: string; strategy: Strategy } | null;
  settings: Settings;
  today: { requests: number; switches: number };
  tokens: Totals;
  /** 有没有别的软件用大桥成功过 */
  connected: boolean;
  address: string;
  localKey: string;
  version: string;
  update: Update | null;
}

/** 有新版本时才有 */
export interface Update {
  version: string;
  /** 这次更新了什么，一行一条 */
  notes: string;
  /** 一共多少字节，不知道是 null */
  size: number | null;
  got: number;
  phase: "found" | "downloading" | "ready" | "installing" | "failed";
  /** 没成功的原因代号，文字是 i18n 里的 u_… */
  reason: string;
}

export interface SwitchStep {
  platform: string;
  keyLabel: string;
  reason: string;
}

export interface RequestRecord {
  id: number;
  ts: number;
  platform: string;
  keyLabel: string;
  model: string;
  actualModel: string;
  result: string;
  statusCode: number | null;
  durationMs: number;
  switches: SwitchStep[];
  tokens: number;
  tokensEstimated: boolean;
}

export interface NewKey {
  key: string;
  expiry: string;
  ok: boolean;
}

export interface SaveItem {
  preset: string;
  name: string;
  apiUrl: string;
  format: Format;
  model: string;
  /** 平台返回的 */
  models: string[];
  /** 粘贴内容里写的 */
  asked: string[];
  keys: NewKey[];
}

/** 自动测试的结果 */
export interface Outcome {
  ok: boolean;
  apiUrl: string;
  format: Format;
  model: string;
  models: string[];
  /** 平台明确说没有的 */
  missing: string[];
  ms: number;
  reason: string;
  detail: string;
}

/** 从托盘小窗或菜单能直接翻到的页 */
export type Page = "home" | "add" | "connect" | "records" | "settings" | "about";
