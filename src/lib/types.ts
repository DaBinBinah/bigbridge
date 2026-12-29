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

export interface Settings {
  port: number;
  closeToTray: boolean;
  remindExpiry: boolean;
  proxyEnabled: boolean;
  proxyUrl: string;
  language: "zh" | "en";
  theme: "system" | "light" | "dark";
  strategy: "rotate" | "drain";
}

export interface Totals {
  today: number;
  week: number;
  month: number;
  quarter: number;
  year: number;
  all: number;
}

/** “先用这个”指定的平台或 Key，两个里只有一个 */
export type Pin = { platform: number; key?: undefined } | { key: number; platform?: undefined };

export interface Snapshot {
  platforms: Platform[];
  status: { running: boolean; error: string };
  current: { platform: string; keyLabel: string; keyId: number } | null;
  pinned: Pin | null;
  /** 指定被自动取消了，看过后清掉 */
  pinLost: { name: string; reason: "expired" | "off" | "deleted" | "empty" } | null;
  settings: Settings;
  today: { requests: number; switches: number };
  tokens: Totals;
  /** 有没有别的软件用大桥成功过 */
  connected: boolean;
  address: string;
  localKey: string;
  version: string;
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
