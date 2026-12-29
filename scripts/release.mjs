// 发布脚本：只在本机生成 release 文件夹，不上传、不发布。
// 用法：npm run release                         打 Mac 包
//       npm run release -- --win <安装包.exe>   顺便带上在 Windows 上打好的安装包
import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import path from "node:path";
import { createInterface } from "node:readline";
import { pathToFileURL } from "node:url";
import { checkBase, checkSign, manifest, notesOf } from "./release-lib.mjs";

const root = path.resolve(import.meta.dirname, "..");
const at = (...p) => path.join(root, ...p);
const read = (...p) => readFileSync(at(...p), "utf8");
const keyFile = process.env.BIGBRIDGE_SIGNING_KEY || path.join(homedir(), "bigbridge-key", "bigbridge.key");
const tauri = at("node_modules/@tauri-apps/cli/tauri.js");

class Stop extends Error {}
const stop = (text) => {
  throw new Stop(text);
};
/** 每次只把密码给要用它的那一步，不写进命令、日志和文件。 */
const run = (cmd, args, secret = {}, quiet = false) => {
  const { TAURI_SIGNING_PRIVATE_KEY_PASSWORD: _, ...env } = process.env;
  const r = spawnSync(cmd, args, { cwd: root, stdio: quiet ? "pipe" : "inherit", env: { ...env, ...secret } });
  return r.status === 0;
};

/** 在终端里问密码，打字时不显示。 */
function askPassword() {
  if (!process.stdin.isTTY) stop("请在自己的“终端”里运行这个命令，要输入私钥的密码。");
  return new Promise((done) => {
    const rl = createInterface({ input: process.stdin, output: process.stdout, terminal: true });
    rl.question("请输入私钥的密码（打字时不显示）：", (v) => {
      rl.close();
      console.log();
      done(v);
    });
    rl._writeToOutput = () => {};
  });
}

async function main() {
  const args = process.argv.slice(2);
  const win = args[0] === "--win" ? path.resolve(process.env.INIT_CWD ?? process.cwd(), args[1] ?? "") : "";
  if (args.length && !(args.length === 2 && win)) stop("用法：npm run release，或者 npm run release -- --win Windows安装包的位置");
  if (process.platform !== "darwin") stop("请在 Mac 上运行：Mac 包只能在 Mac 上打，Windows 安装包用 --win 带进来。");

  // ---------- 先把该有的都检查一遍，免得打包半天才发现缺东西 ----------
  const conf = JSON.parse(read("src-tauri/tauri.conf.json"));
  const version = conf.version;
  const others = [JSON.parse(read("package.json")).version, read("src-tauri/Cargo.toml").match(/^version = "(.+)"/m)[1]];
  if (others.some((v) => v !== version)) stop(`三个文件里的版本号不一样：tauri.conf.json 是 ${version}，package.json 是 ${others[0]}，Cargo.toml 是 ${others[1]}。先改成一样的。`);
  const base = checkBase(JSON.parse(read("release.config.json")).downloadBase);
  if (!base) stop("还没填安装包的下载网址。请打开 release.config.json，把 R2 的网址填到 downloadBase，例如 https://bigbridge-dl.szb123.com");
  const notes = notesOf(read("docs/更新说明.md"), version);
  if (!notes) stop(`docs/更新说明.md 里还没有 ${version} 这一段。先写上这次更新了什么，一行一条，开头用“- ”。`);
  if (!existsSync(keyFile) || !existsSync(`${keyFile}.pub`)) {
    stop(`没找到签名用的私钥：${keyFile}\n还没生成的话，在终端运行：\n  (umask 077; mkdir -p ~/bigbridge-key; ./node_modules/.bin/tauri signer generate -w ~/bigbridge-key/bigbridge.key)`);
  }
  if (path.resolve(keyFile).startsWith(root + path.sep)) stop("私钥不能放在项目文件夹里，请挪到外面。");
  const pubkey = readFileSync(`${keyFile}.pub`, "utf8").trim();
  const inApp = conf.plugins.updater.pubkey;
  if (inApp && inApp !== pubkey) {
    stop("这把私钥和软件里写的公钥不是一对。用它签名，已经装好的用户会收不到更新。请找回原来的私钥。");
  }
  const winName = `BigBridge_${version}_x64-setup.exe`;
  if (win && path.basename(win) !== winName) stop(`Windows 安装包的文件名应该是 ${winName}，现在是 ${path.basename(win) || "空的"}。版本要一样。`);
  if (win && !existsSync(win)) stop(`没找到 Windows 安装包：${win}`);
  if (win && !inApp) stop("软件里还没有公钥，这个 Windows 安装包装好后收不到更新。先运行一次 npm run release，再重新打 Windows 包。");

  const secret = {
    TAURI_SIGNING_PRIVATE_KEY_PATH: keyFile,
    TAURI_SIGNING_PRIVATE_KEY_PASSWORD: process.env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD ?? (await askPassword()),
  };
  const out = at("release");
  rmSync(out, { recursive: true, force: true });
  mkdirSync(out);
  const sign = (file) => {
    rmSync(`${file}.sig`, { force: true });
    if (!run(process.execPath, [tauri, "signer", "sign", "--app-version", version, file], secret, true)) return "";
    const text = readFileSync(`${file}.sig`, "utf8").trim();
    return checkSign(pubkey, text, readFileSync(file), version) ? text : "";
  };
  // 先签一个小文件，密码不对马上就知道
  const probe = path.join(out, "试签");
  writeFileSync(probe, "1");
  if (!sign(probe)) stop("签名没成功。多半是密码不对，再试一次。");
  rmSync(probe);
  rmSync(`${probe}.sig`);
  if (!inApp) {
    writeFileSync(at("src-tauri/tauri.conf.json"), read("src-tauri/tauri.conf.json").replace('"pubkey": ""', `"pubkey": "${pubkey}"`));
    console.log("已经把公钥写进 tauri.conf.json（公钥可以公开，私钥没有动）。");
  }

  // ---------- 打 Mac 包 ----------
  console.log(`\n开始打 ${version} 的 Mac 包，要几分钟。`);
  const node = `"${process.execPath}"`;
  const extra = {
    build: { beforeBuildCommand: `${node} node_modules/typescript/bin/tsc --noEmit && ${node} node_modules/vite/bin/vite.js build` },
    bundle: { createUpdaterArtifacts: true },
  };
  const target = "universal-apple-darwin";
  const bundle = at("src-tauri/target", target, "release/bundle");
  rmSync(path.join(bundle, "macos"), { recursive: true, force: true });
  rmSync(path.join(bundle, "dmg"), { recursive: true, force: true });
  const config = ["--target", target, "--config", JSON.stringify(extra)];
  // 编译时会跑很多别人的代码，不给它密码；做更新包那一步才给
  if (!run(process.execPath, [tauri, "build", "--no-bundle", ...config])) stop("编译没成功，原因看上面。");
  const secretForBundle = { TAURI_SIGNING_PRIVATE_KEY: keyFile, TAURI_SIGNING_PRIVATE_KEY_PASSWORD: secret.TAURI_SIGNING_PRIVATE_KEY_PASSWORD, CI: "true" };
  if (!run(process.execPath, [tauri, "bundle", "--bundles", "app,dmg", ...config], secretForBundle)) stop("打包没成功，原因看上面。");

  const dmg = `BigBridge_${version}_universal.dmg`;
  const macUp = `BigBridge_${version}_universal.app.tar.gz`;
  copyFileSync(path.join(bundle, "dmg", dmg), path.join(out, dmg));
  copyFileSync(path.join(bundle, "macos/BigBridge.app.tar.gz"), path.join(out, macUp));
  const items = [{ targets: ["darwin-aarch64", "darwin-x86_64"], name: macUp }];
  if (win) {
    copyFileSync(win, path.join(out, winName));
    items.push({ targets: ["windows-x86_64"], name: winName });
  }
  for (const i of items) {
    const file = path.join(out, i.name);
    i.signature = sign(file);
    if (!i.signature) stop(`${i.name} 的签名没有通过检查，不能发布。`);
    i.size = statSync(file).size;
  }
  writeFileSync(path.join(out, "latest.json"), `${JSON.stringify(manifest({ version, notes, base, date: new Date(), items }), null, 2)}\n`);

  // ---------- 告诉用户怎么传 ----------
  const mb = (f) => `${(statSync(path.join(out, f)).size / 1e6).toFixed(1)} MB`;
  const first = [[dmg, "给新用户下载的 Mac 安装包"], [macUp, "Mac 更新包"], ...(win ? [[winName, "Windows 安装包，也是更新包"]] : [])];
  console.log(`
做好了，都在 ${out}
什么都没有上传。请按顺序来：

第一步，先传到 R2（传完能用 ${base}/文件名 下载）：
${first.map(([f, what]) => `  · ${f}（${what}，${mb(f)}）`).join("\n")}

第二步，确认上面的网址都能下载以后，最后才传：
  · latest.json → 官网，网址要是 https://bigbridge.szb123.com/latest.json

顺序不能反：先传 latest.json，用户会看到更新却下载不了。
.sig 是签名，内容已经写进 latest.json，不用传。${win ? "" : "\n这次没有 Windows 包，所以 Windows 用户不会收到这次更新。"}`);
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch((e) => {
    console.error(e instanceof Stop ? `\n停下来了：${e.message}` : e);
    process.exit(1);
  });
}
