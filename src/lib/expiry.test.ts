import { test } from "node:test";
import assert from "node:assert/strict";
import { parsePaste } from "./parse.ts";
import { daysLeft, expiryView, findExpiries, isExpired } from "./expiry.ts";
const K = "sk-" + "a1B2c3D4".repeat(4), K2 = "sk-" + "z9Y8x7W6".repeat(4), U = "https://api.example.com/v1";
const now = new Date(2026, 11, 29, 13, 0);
const d = (s: string) => findExpiries(s, now).map((x) => x.value);

test("各种写法", () => {
  for (const s of ["有效期:2026年12月31号", "有效期至 2026-12-31", "2026/12/31 到期", "到期时间:2026.12.31", "Expires: Dec 31, 2026", "valid until 31 December 2026", "过期时间 2026 年 12 月 31 日"])
    assert.deepEqual(d(s), [{ date: "2026-12-31" }], s);
});
test("起止日期取后一个", () => assert.deepEqual(d("有效期:2026-12-01 至 2026-12-31"), [{ date: "2026-12-31" }]));
test("带时间", () => assert.deepEqual(d("到期 2026-12-31 18:30"), [{ date: "2026-12-31", time: "18:30" }]));
test("带时区换成本机时间", () => { const t = new Date("2026-12-31T16:00:00Z"); assert.equal(d('"expires_at":"2026-12-31T16:00:00Z"')[0].date, `${t.getFullYear()}-${String(t.getMonth() + 1).padStart(2, "0")}-${String(t.getDate()).padStart(2, "0")}`); });
test("没写年份", () => { assert.deepEqual(d("12月31日到期"), [{ date: "2026-12-31", estimated: true }]); assert.equal(d("1月5日到期")[0].date, "2027-01-05"); });
test("有效期多少天、几个月", () => { assert.deepEqual(d("有效期30天"), [{ date: "2027-01-28", estimated: true }]); assert.equal(findExpiries("有效期 1 个月", new Date(2027, 0, 31))[0].value.date, "2027-02-28"); });
test("无关日期不算", () => { assert.deepEqual(d("创建时间:2026-12-01"), []); assert.deepEqual(d("model: claude-2026-01-01"), []); assert.deepEqual(d("长期有效"), []); });
test("不存在的日期不算", () => assert.deepEqual(d("有效期至 2026-02-30"), []));
test("12 月 31 日全天能用，1 月 1 日 0 点停", () => { const e = { date: "2026-12-31" };
  assert.equal(isExpired(e, new Date(2026, 11, 31, 23, 59, 59)), false); assert.equal(isExpired(e, new Date(2027, 0, 1, 0, 0, 0)), true); assert.equal(isExpired(null, now), false); });
test("剩余天数和文字", () => { const e = { date: "2026-12-31" }; assert.equal(daysLeft(e, now), 2);
  assert.deepEqual(expiryView(e, now), { text: "2026-12-31 到期，剩 2 天", tone: "soon" }); assert.equal(expiryView(e, new Date(2026, 11, 31, 9)).text, "今天到期");
  assert.equal(expiryView(e, new Date(2027, 0, 1)).tone, "expired"); assert.equal(expiryView({ date: "2027-03-31" }, now).tone, "normal"); assert.equal(expiryView(null, now).text, "没填有效期"); assert.equal(expiryView("never", now).text, "长期有效"); assert.equal(isExpired("never", now), false); });
test("粘贴时一起认出来", () => assert.deepEqual(parsePaste(`地址：${U}\n密钥：${K}\n有效期：2026年12月31号`, now)[0].expiry, { [K]: { date: "2026-12-31" } }));
test("两把 Key 各有日期", () => { for (const s of [`${U}\n${K} 2026-12-31到期\n${K2} 2027-03-31到期`, `${U}\n${K}\n有效期 2026-12-31\n${K2}\n有效期 2027-03-31`])
  assert.deepEqual(parsePaste(s, now)[0].expiry, { [K]: { date: "2026-12-31" }, [K2]: { date: "2027-03-31" } }); });
test("一个日期管所有 Key", () => { for (const s of [`${U} 有效期至 2026-12-31\n${K}\n${K2}`, `${U}\n${K}\n${K2}\n有效期至 2026-12-31`])
  assert.deepEqual(Object.keys(parsePaste(s, now)[0].expiry).sort(), [K, K2].sort()); });
test("只有一把写了日期，不影响另一把", () => assert.deepEqual(parsePaste(`${U}\n${K} 2026-12-31到期\n${K2}`, now)[0].expiry, { [K]: { date: "2026-12-31" } }));
test("没写日期", () => assert.deepEqual(parsePaste(`${U} ${K}`, now)[0].expiry, {}));
