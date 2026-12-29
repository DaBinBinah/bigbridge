import { emit } from "@tauri-apps/api/event";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import App from "./App";
import { reset } from "./lib/flow";
import { dicts } from "./lib/i18n";
import { useStore } from "./lib/store";
import type { Outcome, Snapshot, Update } from "./lib/types";
import { day, model, records, sample } from "./test/sample";

const K1 = "sk-" + "a1B2c3D4".repeat(4);
const K2 = "sk-" + "z9Y8x7W6".repeat(4);
const URL1 = "https://api.example.com/v1";

type Probe = { apiUrl: string; key: string; format: string; models: string[] };
let data: Snapshot;
let calls: [string, unknown][];
let fail: Record<string, string>;
let clip: string;
let known: Record<string, string>;
let addModel: (name: string) => string;
let probe: (i: Probe) => Partial<Outcome>;
let check: () => Promise<boolean>;
/** 换顺序时先等它，用来看保存之前界面变了没有 */
let hold: Promise<void> | null;

const pass = (i: Probe): Outcome => ({ ok: true, apiUrl: i.apiUrl, format: "openai", model: i.models[0] ?? "qwen-plus", models: ["qwen-plus", "qwen-max"], missing: [], ms: 800, reason: "", detail: "" });
const no = (reason: string, detail = ""): Partial<Outcome> => ({ ok: false, apiUrl: URL1, format: "openai", model: "", models: [], ms: 0, reason, detail });

beforeEach(() => {
  data = sample(Date.now());
  calls = [];
  fail = {};
  clip = "";
  known = {};
  addModel = () => "ok";
  probe = pass;
  check = async () => false;
  hold = null;
  reset();
  useStore.setState({ data: null, error: "" });
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {}, removeEventListener() {} }));
  mockIPC(
    (cmd, args) => {
      const a = args as any;
      calls.push([cmd, a]);
      if (fail[cmd]) throw fail[cmd];
      if (cmd === "get_snapshot") return structuredClone(data);
      if (cmd === "reorder_platforms" && hold) return hold;
      if (cmd === "list_records") return records(Date.now());
      if (cmd === "get_autostart") return false;
      if (cmd === "read_clipboard") return clip;
      if (cmd === "find_known") return a.keys.map((k: string) => known[k] ?? null);
      if (cmd === "probe_platform") return { ...pass(a.input), ...probe(a.input) };
      if (cmd === "save_platforms") {
        data.platforms = sample(Date.now()).platforms;
        return { added: a.items.flatMap((i: any) => i.keys).length, duplicate: 0 };
      }
      if (cmd === "check_update") return check();
      if (cmd === "fetch_models") return null;
      const p = data.platforms.find((x) => x.id === a?.platformId);
      if (cmd === "set_default_model") {
        p!.model = a.name;
        return "ok";
      }
      if (cmd === "add_models") {
        return a.names.map((name: string) => {
          const result = addModel(name);
          if (result === "ok" || result === "unsure") p!.models.push(model(name, { manual: true, untested: result === "unsure" }));
          return { name, result };
        });
      }
      if (cmd === "add_keys") return [a.keys.length, 0];
      if (cmd === "test_key") return "ok";
      if (cmd === "set_key_expiry") return null;
    },
    { shouldMockEvents: true },
  );
});
afterEach(async () => {
  cleanup();
  // 等界面退订完事件，再拆掉模拟后端
  await new Promise((r) => setTimeout(r));
  clearMocks();
  vi.unstubAllGlobals();
});

const sent = (cmd: string) => calls.filter(([c]) => c === cmd).map(([, a]) => a) as any[];
const button = (name: string | RegExp) => screen.getByRole("button", { name });
const click = async (name: string | RegExp) => fireEvent.click(await screen.findByRole("button", { name }));
const tab = (name: string) => fireEvent.click(screen.getByRole("radio", { name }));
const open = async () => {
  render(<App />);
  await screen.findByRole("heading", { name: "大桥" });
};
/** 从空软件开始，剪贴板里放好内容，点一次“粘贴并识别”。 */
const paste = async (text: string) => {
  clip = text;
  data.platforms = [];
  await open();
  await click("粘贴并识别");
};
const saved = () => sent("save_platforms")[0].items;

// ---------- 主页 ----------

it("主页显示平台、六种状态、有效期和今天的数字，画好后才叫窗口出来", async () => {
  await open();
  const now = Date.now();
  for (const text of [
    "正在用 智谱 GLM · 主号", "长期有效", "可用 · 2 / 3", `最早 ${day(now, 2)} 到期，剩 2 天`, "休息中 · 4 分钟后回来", `${day(now, 92)} 到期，剩 92 天`,
    "已过期，点这里换", `${day(now, -1)} 已过期`, "已关闭", "没填有效期", "今天 128 次请求 · 自动换了 6 次",
  ]) {
    expect(screen.getByText(text)).toBeInTheDocument();
  }
  expect(sent("window_ready")).toHaveLength(1);
});

it("后端说有变化，界面马上跟着变", async () => {
  await open();
  data.today.requests = 129;
  await act(() => emit("changed"));
  expect(await screen.findByText("今天 129 次请求 · 自动换了 6 次")).toBeInTheDocument();
});

it("回到窗口时重新读一遍，过夜后有效期不会停在昨天", async () => {
  await open();
  const n = sent("get_snapshot").length;
  fireEvent(window, new Event("focus"));
  await waitFor(() => expect(sent("get_snapshot").length).toBeGreaterThan(n));
});

it("端口被占用时说明原因，点一下就到改端口的地方", async () => {
  data.status = { running: false, error: "端口 8866 被别的软件占用了，请换一个" };
  await open();
  expect(screen.getByText(data.status.error)).toBeInTheDocument();
  expect(screen.getByText("没有启动")).toBeInTheDocument();
  await click("去设置");
  fireEvent.change(await screen.findByLabelText("端口"), { target: { value: "9900" } });
  fireEvent.blur(screen.getByLabelText("端口"));
  await waitFor(() => expect(sent("save_settings")).toEqual([{ patch: { port: 9900 } }]));
});

it("点开关只改开关，不会打开抽屉；能暂停", async () => {
  await open();
  fireEvent.click(screen.getByRole("switch", { name: "启用 Groq" }));
  await waitFor(() => expect(sent("update_platform")).toEqual([{ id: 104, patch: { enabled: false } }]));
  expect(screen.queryByRole("dialog")).toBeNull();
  await click("运行中");
  await waitFor(() => expect(sent("stop_server")).toHaveLength(1));
});

// ---------- Key 怎么用 ----------

/** 平台那一行里名字旁边的标签和按钮 */
const marks = (name: string) => {
  const li = screen.getAllByText(name).map((x) => x.closest("li")).find(Boolean)!;
  return ["快到期，先用", "第 1 个用", "第 2 个用", "第 3 个用", "第 4 个用", "排到最前", "用这个", "单独用它"].filter((x) => within(li).queryByText(x));
};
const SITES = ["智谱 GLM", "硅基流动", "OpenRouter", "Groq", "魔搭 ModelScope"];
const now = () => Date.now();
const use = (platform: string, keyLabel: string, keyId: number) => (data.current = { platform, keyLabel, keyId });
const way = (strategy: Snapshot["settings"]["strategy"]) => (data.settings.strategy = strategy);
const usedUp = { status: "cooling", reason: "quota", cooldownUntil: Date.now() + 58 * 60_000 } as const;

it("主页三选一，点了马上保存；设置页不再有这一行", async () => {
  await open();
  expect(screen.getByRole("radio", { name: "轮流用" })).toBeChecked();
  expect(screen.getByText("每次换一把，快到期的先用")).toBeInTheDocument();
  way("drain");
  tab("用完再换");
  expect(await screen.findByText("从上往下用，拖动可以换顺序")).toBeInTheDocument();
  data.only = { platform: 101 };
  way("one");
  tab("单独用");
  expect(await screen.findByText("只用你点的那一个")).toBeInTheDocument();
  expect(sent("set_strategy")).toEqual([{ to: "drain" }, { to: "one" }]);
  tab("设置");
  expect(screen.queryByText("Key 怎么用")).toBeNull();
});

it("轮流用：只给因为快到期而先用的那个标橙色标签", async () => {
  await open();
  expect(screen.getByText("用完会自动换下一把，不用管它")).toBeInTheDocument();
  expect(SITES.map(marks).flat()).toEqual([]);
  use("硅基流动", "主号", 3);
  await act(() => emit("changed"));
  expect(await screen.findByText("它快到期了，先用它，免得浪费")).toBeInTheDocument();
  expect(SITES.map(marks)).toEqual([[], ["快到期，先用"], [], [], []]);
});

it("用完再换：给能用的编号，快到期又不在最前的能点“排到最前”，不会打开详情", async () => {
  way("drain");
  await open();
  expect(screen.getByText("它是第 1 个，用完了自动换第 2 个")).toBeInTheDocument();
  expect(SITES.map(marks)).toEqual([["第 1 个用"], ["第 2 个用", "排到最前"], ["第 3 个用"], [], []]);
  expect(screen.getByText("第 1 个用")).toHaveClass("text-link");
  expect(screen.getByText("第 2 个用")).toHaveClass("text-sub");
  // 后端存好之前，编号已经先变了
  let done = () => {};
  hold = new Promise<void>((r) => (done = r));
  await click("把 硅基流动 排到最前");
  await waitFor(() => expect(SITES.map(marks)).toEqual([["第 2 个用"], ["第 1 个用"], ["第 3 个用"], [], []]));
  expect(sent("reorder_platforms")).toEqual([{ ids: [102, 101, 103, 104, 105] }]);
  expect(screen.queryByRole("dialog")).toBeNull();
  data.platforms = [data.platforms[1], data.platforms[0], ...data.platforms.slice(2)];
  await act(async () => done());
});

it("用完再换：第 1 个用完了，说清楚先用第几个，恢复后会换回来", async () => {
  way("drain");
  Object.assign(data.platforms[0].keys[0], usedUp);
  Object.assign(data.platforms[0].keys[1], usedUp);
  use("硅基流动", "主号", 3);
  await open();
  expect(screen.getByText("智谱 GLM 用完了，先用第 2 个，等它恢复再换回来")).toBeInTheDocument();
  expect(screen.getByText("用完了 · 58 分钟后回来")).toBeInTheDocument();
  expect(SITES.map(marks)).toEqual([["第 1 个用"], ["第 2 个用"], ["第 3 个用"], [], []]);
  expect(screen.getByText("第 2 个用")).toHaveClass("text-link");
  // 只是请求太多，就说在休息
  data.platforms[0].keys[0].reason = "rate_limit";
  await act(() => emit("changed"));
  expect(await screen.findByText("智谱 GLM 在休息，先用第 2 个，等它恢复再换回来")).toBeInTheDocument();
});

it("单独用：选中的一直有标签，点“用这个”换一个，不会打开详情", async () => {
  way("one");
  data.only = { platform: 101 };
  await open();
  expect(screen.getByText("只用这一个，用完就停")).toBeInTheDocument();
  expect(SITES.map(marks)).toEqual([["单独用它"], ["用这个"], ["用这个"], [], []]);
  await click("单独用 硅基流动");
  await waitFor(() => expect(sent("use_only")).toEqual([{ target: { platform: 102 } }]));
  expect(screen.queryByRole("dialog")).toBeNull();
  // 选的是某把 Key，标签在它的平台上；关掉了也还在
  data.only = { key: 8 };
  await act(() => emit("changed"));
  await waitFor(() => expect(SITES.map(marks)).toEqual([["用这个"], ["用这个"], ["用这个"], [], ["单独用它"]]));
});

it("单独用的停下了：红点、原因和“改成轮流用”；恢复时间到了自己重新读", async () => {
  way("one");
  data.only = { platform: 101 };
  data.current = null;
  data.stopped = { name: "智谱 GLM", reason: "quota", until: now() + 58 * 60_000 };
  await open();
  expect(screen.getByText("智谱 GLM 用完了，已经停下")).toBeInTheDocument();
  expect(screen.getByText("58 分钟后恢复，会自动接着用")).toBeInTheDocument();
  expect(marks("智谱 GLM")).toEqual(["单独用它"]);
  await click("改成轮流用");
  await waitFor(() => expect(sent("set_strategy")).toEqual([{ to: "rotate" }]));
  data.stopped = { name: "智谱 GLM", reason: "expired", until: null };
  await act(() => emit("changed"));
  expect(await screen.findByText("智谱 GLM 过期了，已经停下")).toBeInTheDocument();
  expect(screen.getByText("你选了单独用，所以没有换别的")).toBeInTheDocument();
  // 快到点的休息：到点后不用等别的事，自己变回来
  Object.assign(data.platforms[0].keys[0], { ...usedUp, cooldownUntil: now() + 300 });
  await act(() => emit("changed"));
  data.stopped = null;
  use("智谱 GLM", "主号", 1);
  expect(await screen.findByText("正在用 智谱 GLM · 主号")).toBeInTheDocument();
});

it("只有一把 Key：提示再加一把，不标也不编号；网址点开才有", async () => {
  data.platforms = [{ ...data.platforms[0], keys: [data.platforms[0].keys[0]] }];
  for (const w of ["rotate", "drain", "one"] as const) {
    way(w);
    data.only = w === "one" ? { platform: 101 } : null;
    await open();
    expect(screen.getByText("再加一把 Key，就能换着用了")).toBeInTheDocument();
    expect(screen.getByText(w === "one" ? "只用这一个，用完就停" : "现在只有这一把能用")).toBeInTheDocument();
    expect(marks("智谱 GLM")).toEqual([]);
    cleanup();
  }
  await open();
  expect(screen.queryByText(/open\.bigmodel\.cn/)).toBeNull();
  await click("打开 智谱 GLM");
  const box = within(await screen.findByRole("dialog"));
  expect(box.getByText(/open\.bigmodel\.cn/)).toBeInTheDocument();
  expect(box.queryByText("只用这把")).toBeNull();
});

it("详情：单独用时每把 Key 能点“只用这把”，再点一下恢复；别的用法没有", async () => {
  data.platforms[1].keys[2].enabled = false;
  const box = await drawer("硅基流动");
  expect(box.queryByText("只用这把")).toBeNull();
  way("one");
  data.only = { platform: 102 };
  await act(() => emit("changed"));
  await waitFor(() => expect(box.getAllByText("只用这把")).toHaveLength(2));
  data.only = { key: 4 };
  fireEvent.click(box.getByRole("button", { name: "只用 小号" }));
  await waitFor(() => expect(box.getByRole("button", { name: "只用 小号" })).toHaveAttribute("aria-pressed", "true"));
  fireEvent.click(box.getByRole("button", { name: "只用 小号" }));
  await waitFor(() => expect(sent("use_only")).toEqual([{ target: { key: 4 } }, { target: { platform: 102 } }]));
});

it("软件自己改了用法时主页提示一次，点“知道了”就没了", async () => {
  data.notice = { kind: "moved", name: "智谱 GLM", strategy: "drain" };
  await open();
  expect(screen.getByText("以前的“先用这个”换成了“用完再换”，智谱 GLM 已经排到最上面")).toBeInTheDocument();
  data.notice = { kind: "deleted", name: "Groq", strategy: "drain" };
  await act(() => emit("changed"));
  expect(await screen.findByText("Groq 删除了，已经换回“用完再换”")).toBeInTheDocument();
  data.notice = null;
  await click("知道了");
  await waitFor(() => expect(screen.queryByText(/已经换回/)).toBeNull());
  expect(sent("dismiss_notice")).toHaveLength(1);
});

// ---------- 粘贴 ----------

it("从空软件开始，点两次就能保存并可用，然后自动到连接页", async () => {
  await paste(`接口地址：${URL1}\n密钥：${K1}\n模型：qwen-plus\n有效期：2099年12月31号`);
  expect(await screen.findByText("已经连通，可以用")).toBeInTheDocument();
  expect(screen.getByText("刚刚发了一句话测试，0.8 秒收到回答")).toBeInTheDocument();
  expect(screen.getByText("example.com")).toBeInTheDocument();
  expect(screen.getByLabelText("有效期")).toHaveValue("2099-12-31");
  expect(document.body.textContent).not.toContain(K1);
  await click("保存并使用");
  expect(await screen.findByRole("heading", { name: "连接别的软件" })).toBeInTheDocument();
  expect(saved()).toEqual([
    { preset: "", name: "example.com", apiUrl: URL1, format: "openai", model: "qwen-plus", models: ["qwen-plus", "qwen-max"], asked: ["qwen-plus"], keys: [{ key: K1, expiry: "2099-12-31", ok: true }] },
  ]);
});

it("直接按粘贴键也会自动识别，不读剪贴板", async () => {
  data.platforms = [];
  await open();
  const box = screen.getByLabelText("把平台给你的内容，整段粘贴进来");
  fireEvent.paste(box);
  fireEvent.change(box, { target: { value: `${URL1} ${K1}` } });
  expect(await screen.findByText("已经连通，可以用")).toBeInTheDocument();
  expect(sent("read_clipboard")).toHaveLength(0);
});

it("打开软件时不偷看剪贴板；没复制或认不出时说清楚", async () => {
  await paste("");
  expect(await screen.findByRole("alert")).toHaveTextContent("还没有复制文字");
  clip = "今天天气不错";
  await click("粘贴并识别");
  await waitFor(() => expect(screen.getByRole("alert")).toHaveTextContent("没认出网址和 Key"));
  cleanup();
  calls = [];
  await open();
  expect(sent("read_clipboard")).toHaveLength(0);
});

it("只有普通 Key 时只问网址，问到之前不联网", async () => {
  await paste(K1);
  expect(await screen.findByRole("heading", { name: "就差一步" })).toBeInTheDocument();
  expect(screen.getByText("sk-a…c3D4")).toBeInTheDocument();
  expect(sent("probe_platform")).toHaveLength(0);
  clip = "不是网址";
  await click("粘贴并继续");
  expect(await screen.findByRole("alert")).toHaveTextContent("没找到网址");
  fireEvent.change(screen.getByLabelText("再粘贴一下网址"), { target: { value: "api.example.com/v1" } });
  await click("粘贴并继续");
  expect(await screen.findByText("已经连通，可以用")).toBeInTheDocument();
  expect(sent("probe_platform").map((p) => [p.input.apiUrl, p.input.key])).toEqual([[URL1, K1]]);
});

it("只有网址时问 Key", async () => {
  await paste(URL1);
  fireEvent.change(await screen.findByLabelText("再粘贴一下 Key"), { target: { value: K1 } });
  await click("粘贴并继续");
  expect(await screen.findByText("已经连通，可以用")).toBeInTheDocument();
});

it("一次粘贴多个平台全部列出，每把 Key 只发给自己的网址，一起保存", async () => {
  await paste(`A站 https://a.example.com/v1\nkey: ${K1}\nB站 https://b.example.com/v1\nkey: ${K2}`);
  expect(await screen.findByText("认出来了 2 个平台，请看一眼")).toBeInTheDocument();
  await waitFor(() => expect(screen.getAllByText("已经连通，可以用")).toHaveLength(2));
  expect(sent("probe_platform").map((p) => [p.input.apiUrl, p.input.key])).toEqual([["https://a.example.com/v1", K1], ["https://b.example.com/v1", K2]]);
  await click("保存并使用");
  await waitFor(() => expect(saved().map((i: any) => i.keys.length)).toEqual([1, 1]));
});

it("同一个平台两把 Key：先用一把找对网址，再测另一把，各有各的有效期", async () => {
  probe = (i) => (i.key === K2 ? no("invalid") : { apiUrl: `${URL1}` });
  await paste(`https://api.example.com\n${K1} 2099-01-01到期\n${K2}`);
  expect(await screen.findByText("2 把 Key 里有 1 把能用")).toBeInTheDocument();
  expect(sent("probe_platform")[1].input).toMatchObject({ apiUrl: URL1, format: "openai", models: ["qwen-plus"], key: K2 });
  const [first, second] = screen.getAllByLabelText("有效期");
  expect([first, second].map((e) => (e as HTMLInputElement).value)).toEqual(["2099-01-01", ""]);
  fireEvent.click(screen.getAllByRole("button", { name: "长期有效" })[1]);
  await click("保存并使用");
  await waitFor(() => expect(saved()[0].keys).toEqual([{ key: K1, expiry: "2099-01-01", ok: true }, { key: K2, expiry: "never", ok: false }]));
});

it("测试没通过也不丢内容，说清原因，能再试也能先保存", async () => {
  probe = () => no("network", "error 111");
  await paste(`${URL1} ${K1}`);
  expect(await screen.findByText("连不上这个网址")).toBeInTheDocument();
  expect(screen.queryByText("error 111")).toBeNull();
  await click("查看详情");
  expect(screen.getByText("error 111")).toBeInTheDocument();
  // 去设置里看一眼再回来，内容还在
  tab("设置");
  tab("平台");
  expect(await screen.findByText("连不上这个网址")).toBeInTheDocument();
  probe = pass;
  await click("再试一次");
  expect(await screen.findByText("已经连通，可以用")).toBeInTheDocument();
});

it("没通过也可以先保存", async () => {
  probe = () => no("rate_limit");
  await paste(`${URL1} ${K1}`);
  expect(await screen.findByText("Key 没问题，只是现在用得太勤")).toBeInTheDocument();
  await click("先保存");
  await waitFor(() => expect(saved()[0].keys).toEqual([{ key: K1, expiry: "", ok: false }]));
});

it("平台没给模型列表时才问模型名，填完自动再测", async () => {
  probe = (i) => (i.models.length ? {} : no("need_model"));
  await paste(`${URL1} ${K1}`);
  fireEvent.change(await screen.findByLabelText("填一个模型名"), { target: { value: "my-model" } });
  await click("测试");
  expect(await screen.findByText("已经连通，可以用")).toBeInTheDocument();
  expect(sent("probe_platform").at(-1).input.models).toEqual(["my-model"]);
});

it("没有加密的网址，用户点继续之前不把 Key 发出去", async () => {
  await paste(`http://1.2.3.4:3000/v1 ${K1}`);
  expect(await screen.findByText("这个网址没有加密，Key 可能被别人看到")).toBeInTheDocument();
  expect(sent("probe_platform")).toHaveLength(0);
  expect(button("保存并使用")).toBeDisabled();
  await click("继续");
  expect(await screen.findByText("已经连通，可以用")).toBeInTheDocument();
});

it("已经有的 Key 不重复测、不重复加", async () => {
  known = { [K1]: "example.com 主号" };
  await paste(`${URL1}\n${K1}`);
  expect((await screen.findAllByText("这把已经有了")).length).toBeGreaterThan(0);
  expect(sent("probe_platform")).toHaveLength(0);
  await click("知道了");
  expect(sent("save_platforms")).toHaveLength(0);
});

it("推算出来的有效期请用户确认，7 天和 30 天从今天算起", async () => {
  await paste(`${URL1}\n${K1}\n有效期10天`);
  expect(await screen.findByText(/这是推算出来的，请确认一下日期。还剩/)).toBeInTheDocument();
  await click("7 天");
  expect(screen.getByLabelText("有效期")).toHaveValue(day(Date.now(), 7));
  fireEvent.change(screen.getByLabelText("有效期"), { target: { value: "2099/2/3" } });
  fireEvent.blur(screen.getByLabelText("有效期"));
  await waitFor(() => expect(screen.getByLabelText("有效期")).toHaveValue("2099-02-03"));
  fireEvent.change(screen.getByLabelText("有效期"), { target: { value: "随便" } });
  fireEvent.blur(screen.getByLabelText("有效期"));
  expect(await screen.findByText("日期没看懂，例子：2026-12-31")).toBeInTheDocument();
  expect(screen.getByLabelText("有效期")).toHaveValue("2099-02-03");
});

it("保存失败时内容还在；关闭后清空，不留 Key", async () => {
  fail.save_platforms = "数据库打不开";
  await paste(`${URL1} ${K1}`);
  await screen.findByText("已经连通，可以用");
  await click("保存并使用");
  expect(await screen.findByText("数据库打不开")).toBeInTheDocument();
  expect(screen.getByText("sk-a…c3D4")).toBeInTheDocument();
  await click("关闭");
  expect(screen.getByLabelText("把平台给你的内容，整段粘贴进来")).toHaveValue("");
});

it("旧的测试结果回来得晚，不会盖住新粘贴的", async () => {
  let done = (_: unknown) => {};
  probe = () => new Promise((r) => (done = r)) as any;
  await paste(`${URL1} ${K1}`);
  await screen.findByText("正在测试…");
  await click("关闭");
  await act(async () => done(null));
  expect(screen.getByText("粘贴一次，就能用")).toBeInTheDocument();
});

// ---------- 抽屉 ----------

const drawer = async (name: string) => {
  await open();
  fireEvent.click(screen.getByText(name));
  return within(await screen.findByRole("dialog"));
};

it("抽屉里能测试、改备注、关掉、改有效期、更换", async () => {
  const box = await drawer("Groq");
  expect(box.getByText("gsk_…Zk2P")).toBeInTheDocument();
  fireEvent.click(box.getByRole("button", { name: "测试" }));
  await waitFor(() => expect(sent("test_key")).toEqual([{ id: 7 }]));

  fireEvent.click(box.getByRole("button", { name: "主号" }));
  fireEvent.change(box.getByLabelText("点一下改备注"), { target: { value: "公司" } });
  fireEvent.keyDown(box.getByLabelText("点一下改备注"), { key: "Enter" });
  fireEvent.click(box.getByRole("switch", { name: "启用 主号" }));
  await waitFor(() => expect(sent("update_key")).toEqual([{ id: 7, label: "公司" }, { id: 7, enabled: false }]));

  fireEvent.click(box.getByRole("button", { name: "改 主号 的有效期" }));
  fireEvent.click(await box.findByRole("button", { name: "长期有效" }));
  await waitFor(() => expect(sent("set_key_expiry")).toEqual([{ id: 7, expiry: "never" }]));

  fireEvent.click(box.getByRole("button", { name: "换一把" }));
  fireEvent.change(box.getByLabelText("粘贴新的 Key"), { target: { value: `${K1} 有效期 2099-01-02` } });
  fireEvent.click(box.getByRole("button", { name: "保存" }));
  await waitFor(() => expect(sent("replace_key")).toEqual([{ id: 7, key: { key: K1, expiry: "2099-01-02", ok: false } }]));
});

it("再加 Key：整段粘贴能认；别的网站的内容不收", async () => {
  const box = await drawer("硅基流动");
  expect(box.getByText("Key · 3 把")).toBeInTheDocument();
  // 平时收起来，点了才展开
  expect(box.queryByRole("textbox")).toBeNull();
  fireEvent.click(box.getByRole("button", { name: "再加 Key" }));
  const area = box.getByRole("textbox", { name: "再加 Key" });
  fireEvent.change(area, { target: { value: `${URL1}\n${K1}` } });
  fireEvent.click(box.getByRole("button", { name: "添加" }));
  expect(await screen.findByText(/这段内容是 api.example.com 的/)).toBeInTheDocument();
  expect(sent("add_keys")).toHaveLength(0);
  fireEvent.change(area, { target: { value: `密钥：${K1}\n${K2} 2099-05-01到期` } });
  fireEvent.click(box.getByRole("button", { name: "添加" }));
  await waitFor(() => expect(sent("add_keys")).toEqual([{ platformId: 102, keys: [{ key: K1, expiry: "", ok: false }, { key: K2, expiry: "2099-05-01", ok: false }] }]));
  await waitFor(() => expect(area).not.toBeInTheDocument());
});

const rows = (box: Awaited<ReturnType<typeof drawer>>) => box.getAllByRole("radio").map((r) => r.textContent);

it("平台有 3 个模型就显示 3 个，点一下就换默认，能撤销", async () => {
  data.platforms[0].models = ["qwen-plus", "qwen-turbo", "qwen-max"].map((m) => model(m));
  data.platforms[0].model = "qwen-plus";
  const box = await drawer("智谱 GLM");
  expect(box.getByText("模型 · 3 个")).toBeInTheDocument();
  expect(rows(box)).toEqual(["qwen-plus", "qwen-turbo", "qwen-max"]);
  expect(box.getByRole("radio", { name: "qwen-plus" })).toBeChecked();
  expect(box.getAllByText("默认")).toHaveLength(1);
  // 打开时问过后端要不要拉列表、默认模型对不对
  await waitFor(() => expect([sent("fetch_models"), sent("check_model")]).toEqual([[{ platformId: 101, force: false }], [{ platformId: 101 }]]));
  fireEvent.click(box.getByRole("radio", { name: "qwen-max" }));
  expect(await screen.findByText("默认模型已换成 qwen-max")).toBeInTheDocument();
  await waitFor(() => expect(box.getByRole("radio", { name: "qwen-max" })).toBeChecked());
  fireEvent.click(await screen.findByRole("button", { name: "撤销" }));
  await waitFor(() => expect(box.getByRole("radio", { name: "qwen-plus" })).toBeChecked());
  expect(sent("set_default_model").map((a) => a.name)).toEqual(["qwen-max", "qwen-plus"]);
  // 抽屉没有被关掉；页面上也没有能随手改默认模型的输入框
  expect(box.queryByRole("textbox")).toBeNull();
});

it("超过 5 个先显示 4 个，默认的排第一；全部展开后能搜索，搜索不会改模型", async () => {
  data.platforms[0].models = Array.from({ length: 12 }, (_, i) => model(`m-${i + 1}`));
  data.platforms[0].model = "m-9";
  const box = await drawer("智谱 GLM");
  expect(rows(box)).toEqual(["m-9", "m-1", "m-2", "m-3"]);
  fireEvent.click(box.getByRole("button", { name: "查看全部 12 个" }));
  expect(rows(box)).toHaveLength(12);
  const search = box.getByLabelText("搜索模型");
  fireEvent.change(search, { target: { value: "333" } });
  fireEvent.keyDown(search, { key: "Enter" });
  expect(box.queryAllByRole("radio")).toHaveLength(0);
  fireEvent.change(search, { target: { value: "M-1" } });
  fireEvent.keyDown(search, { key: "Enter" });
  expect(rows(box)).toEqual(["m-1", "m-10", "m-11", "m-12"]);
  expect(sent("set_default_model")).toHaveLength(0);
});

it("重新获取失败时说清楚，列表和默认都不变", async () => {
  const box = await drawer("硅基流动");
  const before = rows(box);
  const button = await box.findByRole("button", { name: "重新获取" });
  fail.fetch_models = "平台没有回应";
  fireEvent.click(button);
  expect(await screen.findByText("平台没有回应")).toBeInTheDocument();
  expect(sent("fetch_models").at(-1)).toEqual({ platformId: 102, force: true });
  expect(rows(box)).toEqual(before);
  expect(box.getByRole("radio", { name: "Qwen/Qwen3-8B" })).toBeChecked();
});

it("平台没给列表时直接展开输入框，一次粘贴 3 个全部加上", async () => {
  Object.assign(data.platforms[0], { listed: false, model: "qwen-plus", models: [model("qwen-plus")] });
  const box = await drawer("智谱 GLM");
  const area = await box.findByLabelText("这个平台没给模型列表，把模型名粘贴进来，几个一起也行");
  expect(box.queryByRole("button", { name: "手动加模型" })).toBeNull();
  fireEvent.change(area, { target: { value: "a-1，b-2、c-3\n a-1" } });
  fireEvent.click(box.getByRole("button", { name: "测试并添加" }));
  await waitFor(() => expect(rows(box)).toEqual(["qwen-plus", "a-1", "b-2", "c-3"]));
  expect(sent("add_models")).toEqual([{ platformId: 101, names: ["a-1", "b-2", "c-3"] }]);
  expect(box.getAllByText("刚加上")).toHaveLength(3);
  expect(area).toHaveValue("");
  expect(box.getByRole("radio", { name: "qwen-plus" })).toBeChecked();
});

it("加 333 被拒绝：不进列表，默认不变，名字留在框里；测不准的标“未测试”", async () => {
  addModel = (n) => (n === "333" ? "missing" : "unsure");
  const box = await drawer("智谱 GLM");
  fireEvent.click(await box.findByRole("button", { name: "手动加模型" }));
  const area = box.getByLabelText("把模型名粘贴进来，几个一起也行");
  fireEvent.change(area, { target: { value: "333 slow-1" } });
  fireEvent.click(box.getByRole("button", { name: "测试并添加" }));
  expect(await box.findByText("平台上没有“333”，没有添加。请检查名字")).toBeInTheDocument();
  expect(area).toHaveValue("333");
  expect(rows(box)).toEqual(["glm-4.5-flash", "glm-4.6", "slow-1"]);
  expect(box.getByText("未测试")).toBeInTheDocument();
  expect(box.getByRole("radio", { name: "glm-4.5-flash" })).toBeChecked();
  expect(sent("set_default_model")).toHaveLength(0);
});

it("手动加的能删，平台给的没有删除按钮，默认的要先换", async () => {
  data.platforms[0].models = [model("glm-4.5-flash"), model("mine", { manual: true }), model("mine-2", { manual: true })];
  data.platforms[0].model = "mine";
  const box = await drawer("智谱 GLM");
  expect(box.queryByRole("button", { name: "删除 glm-4.5-flash" })).toBeNull();
  expect(box.getByRole("button", { name: "删除 mine" })).toBeDisabled();
  fireEvent.click(box.getByRole("button", { name: "删除 mine-2" }));
  await waitFor(() => expect(sent("remove_model")).toEqual([{ platformId: 101, name: "mine-2" }]));
});

it("默认模型被自动换掉时提示一次", async () => {
  data.platforms[0].modelNote = { gone: "333", now: "glm-4.6" };
  data.platforms[1].modelNote = { gone: "444", now: "" };
  await open();
  expect(await screen.findByText("“智谱 GLM”上没有模型“333”，默认模型已自动换成 glm-4.6")).toBeInTheDocument();
  expect(screen.getByText(/没有模型“444”，已经删掉，.*手动加一个模型/)).toBeInTheDocument();
  await act(() => emit("changed"));
  expect(screen.getAllByText(/没有模型“333”/)).toHaveLength(1);
  fireEvent.click(screen.getAllByRole("button", { name: "知道了" })[0]);
  await waitFor(() => expect(sent("dismiss_model_note")).toHaveLength(1));
});

it("粘贴内容里的几个模型名全部保存，平台说没有的不存", async () => {
  probe = (i) => (i.models[0] === "333" ? { model: "b-2", models: [], missing: ["333"] } : {});
  await paste(`${URL1}\n${K1}\n模型：333、b-2、c-3`);
  expect(await screen.findByText("已经连通，可以用")).toBeInTheDocument();
  expect(sent("probe_platform")[0].input.models).toEqual(["333", "b-2", "c-3"]);
  await click("保存并使用");
  await waitFor(() => expect(saved()[0]).toMatchObject({ model: "b-2", models: [], asked: ["b-2", "c-3"] }));
});

it("删除平台前要确认", async () => {
  const box = await drawer("硅基流动");
  fireEvent.click(box.getByRole("button", { name: "删除这个平台" }));
  const ask = await screen.findByRole("alertdialog");
  expect(ask).toHaveTextContent("它的 3 把 Key 会一起删掉");
  expect(sent("delete_platform")).toHaveLength(0);
  fireEvent.click(within(ask).getByRole("button", { name: "删除" }));
  await waitFor(() => expect(sent("delete_platform")).toEqual([{ id: 102 }]));
});

// ---------- 连接、记录、分享、设置、关于、托盘 ----------

it("连接页能复制三样；收到成功的请求后变绿", async () => {
  data.today.requests = 0;
  await open();
  await click("连接别的软件");
  expect(await screen.findByText("bb-4…c81f")).toBeInTheDocument();
  expect(screen.getByText("还没收到别的软件的请求，收到后这里会变绿")).toBeInTheDocument();
  for (const n of ["复制网址", "复制Key", "复制模型", "一次复制三样"]) await click(n);
  await waitFor(() => expect(sent("copy_connection").map((a) => a.what)).toEqual(["url", "key", "model", "all"]));
  data.today.requests = 1;
  await act(() => emit("changed"));
  expect(await screen.findByText(/收到请求了，但还没有成功/)).toBeInTheDocument();
  data.connected = true;
  await act(() => emit("changed"));
  expect(await screen.findByText("接通了，可以用了")).toBeInTheDocument();
});

it("记录写清楚换到了哪把和用了多少，清空前要确认", async () => {
  await open();
  tab("记录");
  expect(await screen.findByText("备用 被限流，换到 小号")).toBeInTheDocument();
  for (const text of ["8.6 万", "15.2 万", "186 万", "520 万", "1,340 万", "1,280", "约 410", "断开了", "8.0 秒"]) expect(screen.getByText(text)).toBeInTheDocument();
  await click("清空记录");
  const ask = await screen.findByRole("alertdialog");
  fireEvent.click(within(ask).getByRole("button", { name: "清空" }));
  await waitFor(() => expect(sent("clear_records")).toHaveLength(1));
});

it("分享的数字和记录页一致；今天是 0 就显示累计；从没用过不能分享", async () => {
  await open();
  tab("记录");
  await click("分享");
  expect(await screen.findByRole("img", { name: "我今天用了 8.6 万 Token，累计 1,340 万 Token" })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("radio", { name: "累计" }));
  expect(screen.getByRole("img", { name: "我一共用了 1,340 万 Token，今天 8.6 万 Token" })).toBeInTheDocument();
  await click("关闭");
  data.tokens.today = 0;
  await act(() => emit("changed"));
  await click("分享");
  expect(await screen.findByRole("img", { name: /我一共用了/ })).toBeInTheDocument();
  await click("关闭");
  data.tokens.all = 0;
  await act(() => emit("changed"));
  await waitFor(() => expect(button("分享")).toBeDisabled());
  expect(screen.getByTitle("用过一次就能分享了")).toBeInTheDocument();
});

it("设置：关提醒、换外观；高级设置默认收起", async () => {
  await open();
  tab("设置");
  expect(screen.queryByLabelText("端口")).toBeNull();
  fireEvent.click(screen.getByRole("switch", { name: "Key 快到期时提醒我" }));
  fireEvent.change(screen.getByLabelText("外观"), { target: { value: "dark" } });
  await waitFor(() => expect(sent("save_settings").map((a) => a.patch)).toEqual([{ remindExpiry: false }, { theme: "dark" }]));
  await click(/高级设置/);
  expect(screen.getByLabelText("端口")).toHaveValue("8866");
});

it("关于页的链接用系统浏览器打开；Mac 菜单能直接翻到这一页", async () => {
  await open();
  await act(() => emit("go", "about"));
  expect(await screen.findByText("版本 0.1.0")).toBeInTheDocument();
  await click(/X（推特）/);
  await waitFor(() => expect(sent("open_link")).toEqual([{ id: "x" }]));
});

it("休息中的 Key 平时不多说，点一下才说原因", async () => {
  await drawer("硅基流动");
  expect(screen.queryByText(/被限流/)).toBeNull();
  await click("休息中");
  expect(await screen.findByText(/被限流，.*后回来/)).toBeInTheDocument();
});

it("托盘小窗显示状态，按钮能用", async () => {
  render(<App tray />);
  expect(await screen.findByText("智谱 GLM · 主号")).toBeInTheDocument();
  for (const text of ["可用，剩 2 天", "4 分钟后回来", "已过期"]) expect(screen.getByText(text)).toBeInTheDocument();
  // 关掉的平台不占小窗的地方
  expect(screen.queryByText("魔搭 ModelScope")).toBeNull();
  await click("连接软件");
  await click("打开大桥");
  fireEvent.click(screen.getByRole("switch", { name: "运行" }));
  await waitFor(() => expect(sent("stop_server")).toHaveLength(1));
  expect(sent("go")).toEqual([{ page: "connect" }, { page: "home" }]);
  document.documentElement.classList.remove("tray");
});

it("深色和英文按设置生效", async () => {
  await open();
  expect(document.documentElement).not.toHaveClass("dark");
  data.settings = { ...data.settings, theme: "dark", language: "en" };
  await act(() => emit("changed"));
  expect(await screen.findByRole("heading", { name: "BigBridge" })).toBeInTheDocument();
  expect(document.documentElement).toHaveClass("dark");
  expect(document.documentElement.lang).toBe("en");
  expect(document.querySelector("header")!.parentElement!.textContent).not.toMatch(/休息|到期|可用/);
});

// ---------- 在线更新 ----------

const found: Update = { version: "0.2.0", notes: "- 模型列表全部显示，点一下就换\n- 可以自己加模型\n", size: 12_239_604, got: 0, phase: "found", reason: "" };
const change = async (u: Partial<Update>) => {
  data.update = { ...data.update!, ...u };
  await act(() => emit("changed"));
};

it("没有新版本时不显示更新按钮；有了也只出现按钮，不弹窗", async () => {
  await open();
  expect(screen.queryByRole("button", { name: "更新" })).toBeNull();
  data.update = found;
  await act(() => emit("changed"));
  expect(await screen.findByRole("button", { name: "更新" })).toBeInTheDocument();
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(sent("download_update")).toHaveLength(0);
});

it("更新小窗写清版本、大小和内容；以后再说只关小窗，按钮还在", async () => {
  data.update = found;
  await open();
  await click("更新");
  const box = within(await screen.findByRole("dialog"));
  for (const text of ["有新版本 0.2.0", "现在是 0.1.0，要下载 12 MB", "模型列表全部显示，点一下就换", "可以自己加模型", "你的 Key 和设置都会保留"]) {
    expect(box.getByText(text)).toBeInTheDocument();
  }
  await click("以后再说");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(button("更新")).toBeInTheDocument();
  expect(sent("download_update")).toHaveLength(0);
  // 不知道大小就不写
  await change({ size: null, notes: "" });
  await click("更新");
  expect(await screen.findByText("现在是 0.1.0")).toBeInTheDocument();
  expect(screen.queryByText("这次更新了")).toBeNull();
});

it("下载有进度、能取消；失败写明原因；下好后由用户点才重新打开", async () => {
  data.update = found;
  await open();
  await click("更新");
  await click("立即更新");
  expect(sent("download_update")).toHaveLength(1);
  await change({ phase: "downloading", got: 7_400_000 });
  expect(await screen.findByText("7.4 MB / 12 MB")).toBeInTheDocument();
  expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "7400000");
  await click("取消");
  expect(sent("cancel_update")).toHaveLength(1);

  await change({ phase: "failed", reason: "signature" });
  expect(await screen.findByText("下载的文件没有通过安全检查，所以没有安装")).toBeInTheDocument();
  await click("再试一次");
  expect(sent("download_update")).toHaveLength(2);

  await change({ phase: "ready", reason: "" });
  expect(await screen.findByText("更新好了")).toBeInTheDocument();
  await click("等一下");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(sent("install_update")).toHaveLength(0);
  await click("更新");
  await click("重新打开大桥");
  expect(sent("install_update")).toHaveLength(1);
  await change({ phase: "installing" });
  await waitFor(() => expect(button("重新打开大桥")).toBeDisabled());
});

it("设置页检查更新：最新版、没连上写在旁边，有新版直接打开小窗", async () => {
  await open();
  tab("设置");
  let answer = (_: boolean) => {};
  check = () => new Promise((r) => (answer = r));
  await click("检查更新");
  expect(await screen.findByText("正在检查")).toBeInTheDocument();
  answer(false);
  expect(await screen.findByText("已经是最新版")).toBeInTheDocument();
  cleanup();

  fail.check_update = "查更新没成功：…";
  await open();
  tab("设置");
  await click("检查更新");
  expect(await screen.findByText("没连上，稍后再试")).toBeInTheDocument();
  expect(screen.queryByText(/查更新没成功/)).toBeNull();
  cleanup();

  fail = {};
  check = async () => {
    data.update = found;
    return true;
  };
  await open();
  tab("设置");
  await click("检查更新");
  expect(await screen.findByText("有新版本 0.2.0")).toBeInTheDocument();
});

it("界面文字每段最后不加句号", () => {
  const ends = Object.values(dicts).flatMap((d) => Object.values(d)).filter((s) => /[^.][。.]$/.test(s));
  expect(ends).toEqual([]);
});
