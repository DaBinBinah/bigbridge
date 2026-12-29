import { test } from "node:test";
import assert from "node:assert/strict";
import { parsePaste, maskKey } from "./parse.ts";
const K = "sk-" + "a1B2c3D4".repeat(4), K2 = "sk-" + "z9Y8x7W6".repeat(4);
const one = (s: string) => { const r = parsePaste(s); assert.equal(r.length, 1, JSON.stringify(r)); return r[0]; };

test("中文标签，全角冒号", () => { const r = one(`接口地址：https://api.example.com/v1\n密钥：${K}\n模型：qwen-plus`);
  assert.deepEqual([r.url, r.keys, r.models, r.presetId], ["https://api.example.com/v1", [K], ["qwen-plus"], null]); });
test("网址和 Key 挤在一行，没有标签", () => { const r = one(`https://api.example.com ${K}`); assert.deepEqual([r.url, r.keys], ["https://api.example.com", [K]]); });
test("curl 命令", () => { const r = one(`curl https://api.siliconflow.cn/v1/chat/completions -H "Authorization: Bearer ${K}" -H "Content-Type: application/json" -d '{"model":"Qwen/Qwen3-8B","messages":[]}'`);
  assert.deepEqual([r.presetId, r.url, r.keys, r.models, r.format], ["siliconflow", "https://api.siliconflow.cn/v1", [K], ["Qwen/Qwen3-8B"], "openai"]); });
test("环境变量，Claude 格式", () => { const r = one(`export ANTHROPIC_BASE_URL=https://relay.example.com\nexport ANTHROPIC_AUTH_TOKEN=${K}`); assert.deepEqual([r.url, r.keys, r.format], ["https://relay.example.com", [K], "claude"]); });
test("Python 代码", () => { const r = one(`client = OpenAI(api_key="${K}", base_url="https://api.example.com/v1/")\nmodel="deepseek-chat"`); assert.deepEqual([r.url, r.keys, r.models], ["https://api.example.com/v1", [K], ["deepseek-chat"]]); });
test("JSON 转义斜杠", () => { const r = one(`{"baseUrl":"https:\\/\\/api.example.com\\/v1","apiKey":"${K}"}`); assert.deepEqual([r.url, r.keys], ["https://api.example.com/v1", [K]]); });
test("Claude 接口路径", () => { const r = one(`https://api.example.com/v1/messages\n${K}`); assert.deepEqual([r.url, r.format], ["https://api.example.com/v1", "claude"]); });
test("只有 Key，能认出平台", () => { assert.equal(one("gsk_" + "a1B2".repeat(12)).presetId, "groq"); assert.equal(one("sk-or-v1-" + "a1b2".repeat(16)).presetId, "openrouter"); assert.equal(one("AIza" + "Sy12".repeat(9)).presetId, "gemini"); assert.equal(one("0123456789abcdef0123456789abcdef.AbCdEfGh12345678").presetId, "zhipu"); });
test("只有普通 sk-，不乱猜平台", () => { const r = one(K); assert.deepEqual([r.presetId, r.url, r.warnings], [null, "", ["missing-url"]]); });
test("只有地址，提示缺 Key", () => { assert.deepEqual(one("https://api.example.com/v1").warnings, ["missing-key"]); });
test("一个地址多把 Key，去重", () => { assert.deepEqual(one(`https://api.example.com/v1\n${K}\n${K2}\n${K}`).keys, [K, K2]); });
test("一次粘贴多个平台", () => { const g = "gsk_" + "a1B2".repeat(12); const r = parsePaste(`https://api.siliconflow.cn/v1 ${K}\nhttps://api.groq.com/openai/v1 ${g}`);
  assert.deepEqual(r.map((x) => [x.presetId, x.keys]), [["siliconflow", [K]], ["groq", [g]]]); });
test("两个中转站各配自己的 Key", () => { const r = parsePaste(`A站 https://a.example.com/v1\nkey: ${K}\nB站 https://b.example.com/v1\nkey: ${K2}`); assert.deepEqual(r.map((x) => x.keys), [[K], [K2]]); });
test("中转站的 Key 像别的平台，听地址的", () => { const k = "sk-or-v1-" + "a1b2".repeat(16); const r = one(`https://relay.example.com/v1\n${k}`); assert.deepEqual([r.presetId, r.keys], [null, [k]]); });
test("假冒域名不当成内置平台", () => { assert.equal(one(`https://api.siliconflow.cn.evil.example/v1 ${K}`).presetId, null); });
test("忽略说明文档网址", () => { const r = one(`文档 https://docs.example.com/guide 地址 https://api.example.com/v1 key ${K}`); assert.equal(r.url, "https://api.example.com/v1"); });
test("忽略示例占位 Key", () => { assert.deepEqual(one("base_url=https://api.example.com/v1 api_key=sk-xxxxxxxxxxxxxxxxxxxxxxxx").warnings, ["missing-key"]); });
test("隐形字符", () => { assert.deepEqual(one(`https://api.example.com/v1\u200B\n${K}\uFEFF`).keys, [K]); });
test("http 提醒，本机不提醒", () => { assert.deepEqual(one(`http://1.2.3.4:3000/v1 ${K}`).warnings, ["insecure-http"]); assert.deepEqual(one(`http://localhost:11434/v1 ${K}`).warnings, []); });
test("句末标点不算进网址", () => { assert.equal(one(`地址是 https://api.example.com/v1，密钥是 ${K}。`).url, "https://api.example.com/v1"); });
test("无关文字", () => { assert.deepEqual(parsePaste("今天天气不错"), []); assert.deepEqual(parsePaste(""), []); });
test("超长内容不卡", () => { const t = Date.now(); parsePaste("a-b_c.d ".repeat(20000)); assert.ok(Date.now() - t < 1000); });
test("遮住 Key", () => { assert.ok(!maskKey(K).includes(K.slice(5, 20))); });
test("几个模型名全部认出来", () => {
  const all = ["qwen-plus", "qwen-turbo", "qwen3/max"];
  for (const s of ["模型：qwen-plus、qwen-turbo、qwen3/max", "模型：qwen-plus，qwen-turbo，qwen3/max", "模型：qwen-plus qwen-turbo qwen3/max", "模型列表：\nqwen-plus\nqwen-turbo\nqwen3/max", "models:\n- qwen-plus\n- qwen-turbo\n- qwen3/max", '"models": ["qwen-plus", "qwen-turbo", "qwen3/max"]', "模型：qwen-plus\n模型：qwen-turbo\n模型：qwen3/max"])
    assert.deepEqual(one(`https://api.example.com/v1\n${K}\n${s}\n有效期：2026-12-31`).models, all, s);
  assert.deepEqual(one(`https://api.example.com/v1\n${K}\n模型：kimi、qwen-plus`).models, ["kimi", "qwen-plus"]);
});
test("模型名后面的别的内容不算模型，更不能把 Key 当成模型", () => {
  for (const s of [`模型：qwen-plus\n${K}\n${K2}`, `模型：qwen-plus 2026-12-31 到期\n${K}`, `模型：qwen-plus key: ${K}`, `{"model":"qwen-plus","max-tokens":16,"messages":[],"apiKey":"${K}"}`, `model="qwen-plus", temperature=0.7, api_key="${K}"`, `模型：qwen-plus 128k 速度很快\n${K}`, `模型：qwen-plus\nkey: a1b2c3d4e5f6-a1b2c3d4e5f6\na1b2c3d4e5f6-a1b2c3d4e5f6\n${K}`])
    assert.deepEqual(one(`https://api.example.com/v1\n${s}`).models, ["qwen-plus"], s);
});
