import { emit } from "@tauri-apps/api/event";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import App from "./App";
import type { Snapshot } from "./lib/types";
import { useStore } from "./lib/store";
import { records, sample } from "./test/sample";

let data: Snapshot;
let calls: [string, unknown][];
let fail: Record<string, string>;

beforeEach(() => {
  data = sample(Date.now());
  calls = [];
  fail = {};
  useStore.setState({ data: null, error: "" });
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {}, removeEventListener() {} }));
  mockIPC((cmd, args) => {
    calls.push([cmd, args]);
    if (fail[cmd]) throw fail[cmd];
    if (cmd === "get_snapshot") return structuredClone(data);
    if (cmd === "list_records") return records(Date.now());
    if (cmd === "get_autostart") return false;
    if (cmd === "fetch_models") return ["glm-4.5-flash", "glm-4.6"];
    if (cmd === "add_keys") return [2, 1];
    if (cmd === "test_key") return "ok";
    if (cmd === "add_platform") return 200;
  }, { shouldMockEvents: true });
});
afterEach(async () => {
  cleanup();
  // 等界面退订完事件，再拆掉模拟后端
  await new Promise((r) => setTimeout(r));
  clearMocks();
  vi.unstubAllGlobals();
});

const sent = (cmd: string) => calls.filter(([c]) => c === cmd).map(([, a]) => a);
const open = async () => {
  render(<App />);
  await screen.findByRole("heading", { name: "大桥" });
};

it("主页显示地址、平台、五种状态和今天的数字，画好后才叫窗口出来", async () => {
  await open();
  for (const text of ["http://127.0.0.1:8866/v1", "智谱 GLM · 主号", "可用 · 2 / 3", "Key 失效，点开更换", "已关闭", "今天 128 次请求 · 自动换了 6 次"]) {
    expect(screen.getByText(text)).toBeInTheDocument();
  }
  expect(screen.getByText(/休息中 · 04:3\d 后回来/)).toBeInTheDocument();
  expect(sent("window_ready")).toHaveLength(1);
});

it("后端说有变化，界面马上跟着变", async () => {
  await open();
  data.today.requests = 129;
  await act(() => emit("changed"));
  expect(await screen.findByText("今天 129 次请求 · 自动换了 6 次")).toBeInTheDocument();
});

it("没有平台时先引导放 Key", async () => {
  data.platforms = [];
  await open();
  expect(screen.getByText("先放一把 Key 进来")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "添加平台" }));
  expect(await screen.findByText("选一个平台")).toBeInTheDocument();
});

it("端口被占用时说明原因，并能去设置里换", async () => {
  data.status = { running: false, error: "端口 8866 被别的软件占用了，请换一个" };
  await open();
  expect(screen.getByText(data.status.error)).toBeInTheDocument();
  expect(screen.getByText("没有启动")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "去设置" }));
  const port = await screen.findByLabelText("端口");
  fireEvent.change(port, { target: { value: "9000" } });
  fireEvent.blur(port);
  await waitFor(() => expect(sent("save_settings")).toEqual([{ patch: { port: 9000 } }]));
});

it("不合理的端口不会保存", async () => {
  await open();
  fireEvent.click(screen.getByRole("radio", { name: "设置" }));
  const port = await screen.findByLabelText("端口");
  fireEvent.change(port, { target: { value: "80" } });
  fireEvent.blur(port);
  expect(await screen.findByText("端口请填 1024 到 65535 之间的数字")).toBeInTheDocument();
  expect(port).toHaveValue("8866");
  expect(sent("save_settings")).toHaveLength(0);
});

it("添加平台：填 Key、获取模型、选一个、提交", async () => {
  data.platforms = [];
  await open();
  fireEvent.click(screen.getByRole("button", { name: "添加平台" }));
  fireEvent.click(await screen.findByRole("button", { name: /智谱 GLM/ }));
  const add = screen.getByRole("button", { name: "添加" });
  expect(add).toBeDisabled();
  fireEvent.change(screen.getByLabelText("Key"), { target: { value: "k-one\nk-two" } });
  fireEvent.click(screen.getByRole("button", { name: "获取列表" }));
  fireEvent.mouseDown(await screen.findByRole("option", { name: "glm-4.6" }));
  expect(add).toBeEnabled();
  fireEvent.click(add);
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(sent("add_platform")).toEqual([
    {
      input: {
        preset: "zhipu",
        name: "智谱 GLM",
        apiUrl: "https://open.bigmodel.cn/api/paas/v4",
        format: "openai",
        keys: "k-one\nk-two",
        model: "glm-4.6",
        models: ["glm-4.5-flash", "glm-4.6"],
      },
    },
  ]);
});

it("添加失败时窗口不关，填的内容还在", async () => {
  data.platforms = [];
  fail.add_platform = "地址不对";
  await open();
  fireEvent.click(screen.getByRole("button", { name: "添加平台" }));
  fireEvent.click(await screen.findByRole("button", { name: /Groq/ }));
  fireEvent.change(screen.getByLabelText("Key"), { target: { value: "k-one" } });
  fireEvent.change(screen.getByLabelText("默认模型"), { target: { value: "my-model" } });
  fireEvent.click(screen.getByRole("button", { name: "添加" }));
  expect(await screen.findByText("地址不对")).toBeInTheDocument();
  expect(screen.getByLabelText("Key")).toHaveValue("k-one");
});

it("抽屉里能测试、改备注、关掉、更换和加 Key", async () => {
  await open();
  fireEvent.click(screen.getByText("Groq"));
  const box = within(await screen.findByRole("dialog"));
  expect(box.getByText("gsk_…Zk2P")).toBeInTheDocument();

  fireEvent.click(box.getByRole("button", { name: "重新测试" }));
  await waitFor(() => expect(sent("test_key")).toEqual([{ id: 7 }]));

  fireEvent.click(box.getByRole("button", { name: "主号" }));
  fireEvent.change(box.getByLabelText("点一下改备注"), { target: { value: "公司" } });
  fireEvent.keyDown(box.getByLabelText("点一下改备注"), { key: "Enter" });
  fireEvent.click(box.getByRole("switch", { name: "主号" }));
  await waitFor(() => expect(sent("update_key")).toEqual([{ id: 7, label: "公司" }, { id: 7, enabled: false }]));

  fireEvent.click(box.getByRole("button", { name: "更换" }));
  fireEvent.change(box.getByLabelText("粘贴新的 Key"), { target: { value: "gsk_new" } });
  fireEvent.click(box.getByRole("button", { name: "保存" }));
  await waitFor(() => expect(sent("replace_key")).toEqual([{ id: 7, key: "gsk_new" }]));

  fireEvent.change(box.getByLabelText("添加 Key"), { target: { value: "a\nb\nb" } });
  fireEvent.click(box.getByRole("button", { name: "添加" }));
  expect(await screen.findByText("加了 2 把，1 把重复的已跳过")).toBeInTheDocument();
  expect(sent("add_keys")).toEqual([{ platformId: 104, text: "a\nb\nb" }]);
});

it("删除平台前要确认", async () => {
  await open();
  fireEvent.click(screen.getByText("硅基流动"));
  fireEvent.click(await screen.findByRole("button", { name: "删除这个平台" }));
  const ask = await screen.findByRole("alertdialog");
  expect(ask).toHaveTextContent("它的 3 把 Key 会一起删掉");
  expect(sent("delete_platform")).toHaveLength(0);
  fireEvent.click(within(ask).getByRole("button", { name: "删除" }));
  await waitFor(() => expect(sent("delete_platform")).toEqual([{ id: 102 }]));
});

it("点开关只改开关，不会打开抽屉", async () => {
  await open();
  fireEvent.click(screen.getByRole("switch", { name: "启用 Groq" }));
  await waitFor(() => expect(sent("update_platform")).toEqual([{ id: 104, patch: { enabled: false } }]));
  expect(screen.queryByRole("dialog")).toBeNull();
});

it("能切换用法，能暂停", async () => {
  await open();
  fireEvent.click(screen.getByRole("radio", { name: "用完再换" }));
  await waitFor(() => expect(sent("save_settings")).toEqual([{ patch: { strategy: "drain" } }]));
  fireEvent.click(screen.getByRole("button", { name: "运行中" }));
  await waitFor(() => expect(sent("stop_server")).toHaveLength(1));
});

it("记录写清楚换到了哪把，清空前要确认", async () => {
  await open();
  fireEvent.click(screen.getByRole("radio", { name: "记录" }));
  expect(await screen.findByText("智谱 主号 限流，换到 硅基流动 小号")).toBeInTheDocument();
  expect(screen.getByText("请求有问题")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "清空" }));
  const ask = await screen.findByRole("alertdialog");
  fireEvent.click(within(ask).getByRole("button", { name: "清空" }));
  await waitFor(() => expect(sent("clear_records")).toHaveLength(1));
});

it("深色和英文按设置生效", async () => {
  await open();
  expect(document.documentElement).not.toHaveClass("dark");
  data.settings = { ...data.settings, theme: "dark", language: "en" };
  await act(async () => useStore.setState({ data: structuredClone(data) }));
  expect(document.documentElement).toHaveClass("dark");
  expect(document.documentElement.lang).toBe("en");
  expect(screen.getByRole("heading", { name: "BigBridge" })).toBeInTheDocument();
});
