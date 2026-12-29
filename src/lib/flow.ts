// 添加平台的过程：粘贴 → 就差一步（缺东西时）→ 认出来了。
// 只放在内存里：用户中途去设置页开代理再回来，内容还在；保存或关闭后清空。
import { create } from "zustand";
import presets from "@/config/platforms.json";
import { api } from "./api";
import { saveText, type Validity } from "./expiry";
import type { TextKey } from "./i18n";
import { parsePaste, type Found } from "./parse";
import { refresh, useStore } from "./store";
import type { Format, Outcome } from "./types";

export interface Test {
  state: "wait" | "testing" | "ok" | "fail";
  ms: number;
  reason: string;
  detail: string;
}
export interface DraftKey {
  key: string;
  expiry: Validity;
  /** 有效期是从粘贴内容里认出来的 */
  found: boolean;
  /** 已经有这把时，写在哪里 */
  known: string | null;
  test: Test;
}
export interface Draft {
  id: number;
  preset: string;
  name: string;
  apiUrl: string;
  format: Format | "unknown";
  model: string;
  /** 模型是用户在这里换的，就只测它 */
  picked: boolean;
  /** 能选的模型 */
  models: string[];
  /** 平台返回的模型 */
  listed: string[];
  /** 粘贴内容里写的模型，去掉了平台说没有的 */
  asked: string[];
  /** 网址没有加密，等用户点“继续” */
  insecure: boolean;
  keys: DraftKey[];
}
interface Flow {
  step: "paste" | "ask" | "parsed";
  text: string;
  error: TextKey | "";
  busy: boolean;
  items: Draft[];
}

const blank: Flow = { step: "paste", text: "", error: "", busy: false, items: [] };
export const useFlow = create<Flow>(() => blank);
const set = useFlow.setState;
const get = useFlow.getState;

const wait: Test = { state: "wait", ms: 0, reason: "", detail: "" };
let nextId = 1;
/** 每次重新开始就加一，旧的测试结果回来时不再理会。 */
let round = 0;

export function reset(keepText = false) {
  round++;
  set({ ...blank, text: keepText ? get().text : "" });
}

function draft(f: Found): Draft {
  const en = useStore.getState().data?.settings.language === "en";
  const preset = presets.find((p) => p.id === f.presetId);
  return {
    id: nextId++,
    preset: f.presetId ?? "",
    name: (en && preset?.nameEn) || f.name.replace(/^(?:api|www)\./, ""),
    apiUrl: f.url,
    format: f.format,
    model: f.models[0] ?? "",
    picked: false,
    models: f.models,
    listed: [],
    asked: f.models,
    insecure: f.warnings.includes("insecure-http"),
    keys: f.keys.map((key) => ({ key, expiry: f.expiry[key] ?? null, found: !!f.expiry[key], known: null, test: wait })),
  };
}

const patch = (id: number, p: Partial<Draft>) => set((s) => ({ items: s.items.map((d) => (d.id === id ? { ...d, ...p } : d)) }));
const patchKeys = (id: number, which: DraftKey[], p: Partial<DraftKey>) =>
  set((s) => ({
    items: s.items.map((d) => (d.id === id ? { ...d, keys: d.keys.map((k) => (which.some((w) => w.key === k.key) ? { ...k, ...p } : k)) } : d)),
  }));

/** 认一段文字。输入框是空的就先读剪贴板。 */
export async function recognize(typed: string) {
  const text = typed.trim() ? typed : await api.readClipboard().catch(() => "");
  if (!text.trim()) return set({ error: "clipEmpty" });
  set({ text });
  const found = parsePaste(text);
  const full = found.filter((f) => f.keys.length);
  // 一把 Key 都没有时，拿第一个网址去问；有 Key 时，多出来的网址多半是说明文字里的
  const items = (full.length ? full : found.slice(0, 1)).map(draft);
  if (!items.length) return set({ error: "notFound" });
  round++;
  set({ items, error: "" });
  await next();
}

export const missing = (d: Draft): "url" | "key" | "" => (!d.apiUrl ? "url" : !d.keys.length ? "key" : "");

/** 补上缺的网址或 Key。 */
export async function answer(typed: string) {
  const text = typed.trim() ? typed : await api.readClipboard().catch(() => "");
  if (!text.trim()) return set({ error: "clipEmpty" });
  const d = get().items.find(missing);
  if (!d) return;
  if (missing(d) === "url") {
    let f = parsePaste(text).find((x) => x.url);
    // 只写了域名，没带 https://
    if (!f && /^[a-z0-9-]+(?:\.[a-z0-9-]+)+(?:[/:]\S*)?$/i.test(text.trim())) f = parsePaste(`https://${text.trim()}`)[0];
    if (!f?.url) return set({ error: "urlNotFound" });
    const n = draft(f);
    const more = n.keys.filter((k) => !d.keys.some((x) => x.key === k.key));
    patch(d.id, {
      ...n,
      id: d.id,
      keys: [...d.keys.map((k) => ({ ...k, expiry: k.expiry ?? f.expiry[k.key] ?? null })), ...more],
      asked: [...new Set([...d.asked, ...n.asked])],
      model: d.model || n.model,
    });
  } else {
    const keys = pickKeys(text);
    if (!keys.length) return set({ error: "keyNotFound" });
    patch(d.id, { keys: keys.map((k) => ({ ...k, found: !!k.expiry, known: null, test: wait })) });
  }
  set({ error: "" });
  await next();
}

/** 从一段文字里只找 Key 和它的有效期；认不出样子时，一行一把。 */
export function pickKeys(text: string): { key: string; expiry: Validity }[] {
  const found = parsePaste(text).flatMap((f) => f.keys.map((key) => ({ key, expiry: f.expiry[key] ?? null })));
  if (found.length) return found;
  const lines = text.split("\n").map((l) => l.trim().replace(/^["'`]|["'`,;]+$/g, ""));
  return [...new Set(lines)].filter((l) => /^[\x21-\x7e]{12,}$/.test(l) && !/^https?:/i.test(l)).map((key) => ({ key, expiry: null }));
}

async function next() {
  const my = round;
  if (get().items.some(missing)) return set({ step: "ask" });
  const all = get().items.flatMap((d) => d.keys.map((k) => k.key));
  const known = await api.findKnown(all).catch(() => []);
  if (my !== round) return;
  const where = (key: string) => known[all.indexOf(key)] ?? null;
  set((s) => ({ step: "parsed", items: s.items.map((d) => ({ ...d, keys: d.keys.map((k) => ({ ...k, known: where(k.key) })) })) }));
  await Promise.all(get().items.filter((d) => !d.insecure).map((d) => test(d.id)));
}

/** 用户看过“没有加密”的提醒，决定继续。 */
export function trust(id: number) {
  patch(id, { insecure: false });
  void test(id);
}

const resultOf = (r: Outcome): Test => ({ state: r.ok ? "ok" : "fail", ms: r.ms, reason: r.reason, detail: r.detail });
/** 这几种结果说明网址和格式已经找对了 */
const REACHED = ["rate_limit", "quota", "forbidden"];

/** 测试一个平台里还没通过的 Key。每把只发给它自己的网址。 */
export async function test(id: number) {
  const my = round;
  const d = get().items.find((x) => x.id === id);
  if (!d || d.insecure) return;
  const todo = d.keys.filter((k) => !k.known && k.test.state !== "ok" && k.test.state !== "testing");
  if (!todo.length) return;
  patchKeys(id, todo, { test: { ...wait, state: "testing" } });
  const now = () => get().items.find((x) => x.id === id)!;
  // 粘贴的模型还没试过哪个能用时，几个都给后端，它会挨个试
  const chosen = () => now().picked || !now().asked.includes(now().model) || now().keys.some((k) => k.test.state === "ok");
  const one = async (k: DraftKey): Promise<Outcome | null> => {
    const { apiUrl, format, model, asked } = now();
    const r = await api
      .probe({ apiUrl, format, key: k.key, models: model && chosen() ? [model] : asked })
      .catch((e): Partial<Outcome> => ({ ok: false, ms: 0, reason: "", detail: String(e), models: [] }));
    if (my !== round) return null;
    const out = r as Outcome;
    if (out.missing?.length) {
      const left = (l: string[]) => l.filter((m) => !out.missing.includes(m));
      patch(id, { asked: left(now().asked), models: left(now().models) });
    }
    if (out.models.length) patch(id, { listed: out.models, models: [...new Set([...now().asked, ...out.models])] });
    if (out.ok || REACHED.includes(out.reason)) patch(id, { apiUrl: out.apiUrl, format: out.format, model: out.model });
    patchKeys(id, [k], { test: resultOf(out) });
    return out;
  };
  // 先用一把找出正确的网址、格式和模型，剩下的再一起测
  let settled = d.keys.some((k) => k.test.state === "ok");
  while (todo.length && !settled) {
    const r = await one(todo.shift()!);
    if (!r) return;
    settled = r.ok || REACHED.includes(r.reason);
    if (r.reason === "network" || r.reason === "timeout") {
      patchKeys(id, todo, { test: resultOf(r) });
      return;
    }
  }
  await Promise.all(todo.map(one));
}

export const rename = (id: number, name: string) => patch(id, { name });
export const setExpiry = (id: number, k: DraftKey, expiry: Validity) => patchKeys(id, [k], { expiry, found: false });

/** 换了模型就用新模型再测一次。 */
export function setModel(id: number, model: string) {
  const d = get().items.find((x) => x.id === id);
  if (!d || !model || model === d.model) return;
  patch(id, { model, picked: true });
  patchKeys(id, d.keys, { test: wait });
  void test(id);
}

/** 保存认出来的全部平台，已经有的 Key 跳过。返回加了几把。 */
export async function save(): Promise<number> {
  set({ busy: true });
  try {
    const items = get()
      .items.map((d) => ({ ...d, keys: d.keys.filter((k) => !k.known) }))
      .filter((d) => d.keys.length && !d.insecure);
    const r = await api.savePlatforms(
      items.map((d) => ({
        preset: d.preset,
        name: d.name.trim() || d.apiUrl,
        apiUrl: d.apiUrl,
        format: d.format === "claude" ? "claude" : "openai",
        model: d.model,
        models: d.listed,
        asked: d.asked,
        keys: d.keys.map((k) => ({ key: k.key, expiry: saveText(k.expiry), ok: k.test.state === "ok" })),
      })),
    );
    reset();
    await refresh();
    return r.added;
  } finally {
    set({ busy: false });
  }
}
