// 发布脚本里能单独测试的部分。
import { createHash, createPublicKey, verify } from "node:crypto";

/** 下载网址：没填返回空；去掉末尾的斜杠。 */
export function checkBase(v) {
  const base = String(v ?? "").trim().replace(/\/+$/, "");
  if (base && !/^https:\/\/[^\s/]+/.test(base)) throw new Error(`下载网址要以 https:// 开头，现在是 ${base}`);
  return base;
}

/** 取出这个版本的更新说明，一行一条。 */
export function notesOf(text, version) {
  const part = text.split(/^## /m).slice(1).find((p) => p.split("\n", 1)[0].trim() === version);
  return (part ?? "").split("\n").slice(1).map((l) => l.trim()).filter((l) => /^- \S/.test(l)).join("\n");
}

const lines = (b64) => Buffer.from(b64, "base64").toString("utf8").split("\n");
/** 前面这一段是公钥固定的开头，后面接 32 字节 */
const SPKI = Buffer.from("302a300506032b6570032100", "hex");

/** 用公钥检查一遍签名：和用户电脑上的检查一样，包括版本号。 */
export function checkSign(pubkey, signature, file, version) {
  try {
    const pub = Buffer.from(lines(pubkey)[1], "base64");
    const [, sigLine, comment, globalLine] = lines(signature);
    const sig = Buffer.from(sigLine, "base64");
    const key = createPublicKey({ key: Buffer.concat([SPKI, pub.subarray(10)]), format: "der", type: "spki" });
    const trusted = comment.replace(/^trusted comment: /, "");
    return (
      sig.subarray(0, 2).toString() === "ED" &&
      sig.subarray(2, 10).equals(pub.subarray(2, 10)) &&
      verify(null, createHash("blake2b512").update(file).digest(), key, sig.subarray(10)) &&
      verify(null, Buffer.concat([sig.subarray(10), Buffer.from(trusted)]), key, Buffer.from(globalLine, "base64")) &&
      trusted.split("\t").includes(`version:${version}`)
    );
  } catch {
    return false;
  }
}

/** latest.json 的内容：只写真正打包了的系统。 */
export function manifest({ version, notes, base, date, items }) {
  const platforms = {};
  for (const { targets, name, signature, size } of items) {
    for (const t of targets) platforms[t] = { signature, url: `${base}/${encodeURIComponent(name)}`, size };
  }
  return { version, notes, pub_date: date.toISOString(), platforms };
}
