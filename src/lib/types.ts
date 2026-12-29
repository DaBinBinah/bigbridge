export type KeyStatus = "unknown" | "ok" | "cooling" | "invalid";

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
}

export interface Platform {
  id: number;
  preset: string;
  name: string;
  apiUrl: string;
  format: "openai" | "claude";
  enabled: boolean;
  model: string;
  models: string[];
  lastError: string;
  restUntil: number | null;
  keys: KeyView[];
}

export interface Settings {
  port: number;
  closeToTray: boolean;
  proxyEnabled: boolean;
  proxyUrl: string;
  language: "zh" | "en";
  theme: "system" | "light" | "dark";
  strategy: "rotate" | "drain";
}

export interface Snapshot {
  platforms: Platform[];
  status: { running: boolean; error: string };
  current: { platform: string; keyLabel: string } | null;
  settings: Settings;
  today: { requests: number; switches: number };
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
}

export interface NewPlatform {
  preset: string;
  name: string;
  apiUrl: string;
  format: "openai" | "claude";
  model: string;
  models: string[];
  keys: string;
}
