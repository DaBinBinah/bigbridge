import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { checkBase, checkSign, manifest, notesOf } from "./release-lib.mjs";

const sample = (f) => readFileSync(new URL(`../src-tauri/src/update/${f}`, import.meta.url));
const pub = sample("test.pub").toString().trim();
const sign = sample("test.app.tar.gz.sig").toString().trim();
const file = sample("test.app.tar.gz");

test("下载网址没填就是空的，不是 https 就不行", () => {
  assert.equal(checkBase(""), "");
  assert.equal(checkBase(" https://dl.example.com/ "), "https://dl.example.com");
  assert.throws(() => checkBase("http://dl.example.com"));
  assert.throws(() => checkBase("dl.example.com"));
});

test("只取这个版本的更新说明", () => {
  const text = "# 更新说明\n\n说明文字\n\n## 0.1.1\n\n- 甲\n- 乙\n\n## 0.1.0\n\n- 丙\n";
  assert.equal(notesOf(text, "0.1.1"), "- 甲\n- 乙");
  assert.equal(notesOf(text, "0.1.0"), "- 丙");
  assert.equal(notesOf(text, "0.1"), "");
});

test("签名、内容、版本有一样不对就不通过", () => {
  assert.ok(checkSign(pub, sign, file, "0.2.0"));
  assert.ok(!checkSign(pub, sign, file, "0.3.0"));
  assert.ok(!checkSign(pub, sign, Buffer.concat([file, Buffer.from("x")]), "0.2.0"));
  assert.ok(!checkSign(pub, "/tmp/a.sig", file, "0.2.0"));
});

test("latest.json 只有真正打包了的系统，签名是内容", () => {
  const m = manifest({ version: "0.2.0", notes: "- 甲", base: "https://dl.example.com", date: new Date(0), items: [{ targets: ["darwin-aarch64", "darwin-x86_64"], name: "a.tar.gz", signature: sign, size: 5 }] });
  assert.deepEqual(Object.keys(m.platforms), ["darwin-aarch64", "darwin-x86_64"]);
  assert.deepEqual(m.platforms["darwin-aarch64"], { signature: sign, url: "https://dl.example.com/a.tar.gz", size: 5 });
  assert.equal(m.pub_date, "1970-01-01T00:00:00.000Z");
});
