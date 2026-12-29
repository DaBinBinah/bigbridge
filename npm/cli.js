#!/usr/bin/env node
// 从官网的下载地址取安装包，核对校验码，对了才打开。不收集任何数据。
import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdtempSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const SITE = "https://bigbridge.szb123.com/download";

/** 下载并核对，返回安装包的位置。校验码不对就不留下文件。 */
export async function fetchInstaller(base, file, dir = mkdtempSync(path.join(tmpdir(), "bigbridge-"))) {
  const r = await fetch(`${base}/${file.name}`);
  if (!r.ok) throw new Error(`没下载成功（${r.status}）`);
  const body = Buffer.from(await r.arrayBuffer());
  if (createHash("sha256").update(body).digest("hex") !== file.sha256) throw new Error("下载的文件和校验码对不上，没有打开它");
  const to = path.join(dir, file.name);
  writeFileSync(to, body);
  return to;
}

async function main() {
  const { base, mac, win } = JSON.parse(readFileSync(new URL("files.json", import.meta.url), "utf8"));
  const file = { darwin: mac, win32: win }[process.platform];
  if (!file) throw new Error("现在只有 Mac 和 Windows 的安装包");
  console.log(`正在下载大桥 BigBridge：${file.name}（${file.size}）`);
  const to = await fetchInstaller(base, file);
  console.log(`下载好了，校验码也对：${to}`);
  const [cmd, args] = process.platform === "darwin" ? ["open", [to]] : [to, []];
  await new Promise((ok, no) => spawn(cmd, args, { detached: true, stdio: "ignore" }).on("error", no).on("spawn", ok).unref());
  console.log(process.platform === "darwin" ? "已经打开，把 BigBridge 拖进“应用程序”就装好了" : "已经打开，跟着提示点下去就行");
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main().catch((e) => {
    console.error(`${e.message}\n可以到官网下载：${SITE}`);
    process.exitCode = 1;
  });
}
