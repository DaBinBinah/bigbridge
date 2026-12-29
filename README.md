<p align="center">
  <img src="https://raw.githubusercontent.com/DaBinBinah/bigbridge/main/src-tauri/icons/128x128@2x.png" width="96" height="96" alt="大桥 BigBridge">
</p>
<h1 align="center">大桥 BigBridge</h1>

<p align="center">
  <a href="https://x.com/yedabinbinah"><img src="https://img.shields.io/badge/Follow-%40yedabinbinah-000000?style=for-the-badge&logo=x&logoColor=white" alt="Follow @yedabinbinah on X"></a>
  <a href="https://github.com/DaBinBinah"><img src="https://img.shields.io/badge/GitHub-DaBinBinah-181717?style=for-the-badge&logo=github&logoColor=white" alt="GitHub DaBinBinah"></a>
</p>
<p align="center">👋 作者 <b>DaBin</b>，欢迎在 X（推特）关注我，第一时间获取大桥的更新，也欢迎交流和反馈！</p>

**免费 AI 额度，大桥全接上。** 官网：<https://bigbridge.szb123.com>

> 早期版本，还在继续完善。遇到问题请[提 issue](https://github.com/DaBinBinah/bigbridge/issues)，别把 Key 贴进去。

很多 AI 平台都送免费额度，但每个平台地址不同、模型名不同、额度还会用完。
大桥在你的电脑上开一个本地地址，把这些平台和 Key 都接在后面。别的软件只填这一个地址，哪把 Key 限流了、用完了，大桥自动换下一把。

![主界面](docs/screenshots/light.png)

## 能做什么

- **粘贴一次就能用**：把平台给你的内容整段粘贴进来，网址、Key、模型、有效期自动认出来，并当场测试能不能用。
- **自动换**：哪把 Key 限流、用完、失效或过期，就换下一把。一个平台可以放多把 Key。
- **一起用也不挤**：有的平台一次只接一两个请求。几个软件同时用时，大桥会换别的 Key，没有别的就排队，不用你设置。
- **怎么用你来选**：主页上三选一，点了马上生效
  - **轮流用**（默认）：每次换一把，7 天内到期的先用，免得浪费
  - **用完再换**：按列表从上往下用，前面的恢复了再换回来；拖动可以换顺序，快到期的可以点“排到最前”
  - **单独用**：只用你点的那个平台，也可以只用一把 Key；它用完就停下，并通知你，不会偷偷换别的
- **记得有效期**：到期前 3 天和当天各提醒一次，过期自动停用。
- **看得见用量**：今天、本周、本月、本季、今年用了多少 Token，还能生成一张图片分享出去。
- 能看到每次请求用了哪把 Key，为什么换。
- 点菜单栏（Windows 是右下角托盘）的图标，弹出小窗看各平台状态。
- 支持 OpenAI 的 `/v1/chat/completions`、`/v1/responses`，Claude 的 `/v1/messages`，以及 `/v1/models`。

## 安装

到官网下载：<https://bigbridge.szb123.com/download>。请只从官网下载，别人转发的安装包可能被改过。

- **Mac**：打开 `.dmg`，把 BigBridge 拖进“应用程序”。苹果芯片和 Intel 芯片用同一个包，需要 macOS 13 或更新。没有苹果签名，第一次打开会被拦住，要到“系统设置 → 隐私与安全性”里点“仍要打开”。
- **Windows**：双击 `BigBridge_…_x64-setup.exe`。没有微软签名，出现蓝色提示时点“更多信息 → 仍要运行”。
- **会用命令的话**：装了 Node.js 18 以上，在终端运行 `npx bigbridge`，它会从官网下载安装包，核对校验码后打开。
- **Linux**：代码按能用来写，还没有在真机上试过。

## 放 Key

1. 去平台的网页申请 Key，把它给你的内容整段复制。例如：

   ```
   接口地址：https://api.example.com/v1
   密钥：sk-xxxxxxxx
   有效期：2026-12-31
   ```

2. 打开大桥，点“粘贴并识别”。少了网址或 Key，它会只问你缺的那一样。
3. 大桥会真的发一句很短的话测试（会用掉一点点额度），通过后点“保存并使用”。

![粘贴后自动认出来](docs/screenshots/paste.png)

一次粘贴好几个平台、好几把 Key 也可以。识别只在你的电脑上做，不联网；Key 只会发给你粘贴的那个网址。

点开平台那一行，可以测试、改备注、改有效期、关掉、更换或删除某一把 Key。下面是这个平台的全部模型，点一下就换默认的；列表里没有的，可以手动加，会先测试再加进去。

访问国外平台需要代理时，在“设置 → 高级设置 → 网络代理”里填。

## 连别的软件

| 要填的 | 填什么 |
| --- | --- |
| 地址（Base URL） | `http://127.0.0.1:8866/v1`，主页点“连接别的软件”，再点“一次复制三样” |
| API Key | `bb-` 开头的那一串，在同一页 |
| 模型名 | `auto` |

用 Claude 接口的软件，地址填 `http://127.0.0.1:8866`（不带 `/v1`）。

先用一条命令试试，把 `bb-你的Key` 换成你自己的：

```bash
curl http://127.0.0.1:8866/v1/chat/completions \
  -H "Authorization: Bearer bb-你的Key" \
  -H "Content-Type: application/json" \
  -d '{"model":"auto","messages":[{"role":"user","content":"你好"}]}'
```

模型名也可以填具体的，比如 `glm-4.5-flash`，这时只在有这个模型的平台之间换。

## 什么时候会换

| 情况 | 大桥怎么做 |
| --- | --- |
| 限流 | 这把休息一会儿，换下一把 |
| 额度用完 | 这把休息 1 小时，换下一把 |
| Key 失效 | 不再用它，等你更换或重新测试 |
| Key 过期 | 到期日当天还能用，第二天 0 点起停用，换下一把 |
| 平台没有这个模型 | 换平台，提醒你检查默认模型 |
| 平台出错、超时、连不上 | 换平台，这个平台连续出错就先休息 |
| 请求本身有问题 | 直接告诉你，不换 |

选了“单独用”时，上面这些情况都不会换到别的平台，而是告诉你它怎么了。

回答已经开始往外发，就不会再换，免得内容重复。中途断了会明确报错。

## 更新

有新版本时，窗口右上角会出现蓝色的“更新”按钮，点了才下载，下好后点“重新打开大桥”就行。Key、设置和用量都会保留。也可以在“设置”最下面点“检查更新”。

大桥只在打开后和之后每天各看一次有没有新版本，只取官网上的一个版本文件，不带任何你的数据。更新包有签名，验证不过不会安装。

## 数据和安全

- 只监听本机 `127.0.0.1`，局域网里的其他电脑连不上。
- 数据只存在你的电脑上，不上传，没有统计。
- **Key 目前直接存在本地数据库里，没有加密。** Mac 和 Linux 上文件只有你自己的账号能读，但能登录你账号的人或软件都读得到。别把数据库文件发给别人。
  - Mac：`~/Library/Application Support/com.bigbridge.desktop/bigbridge.db`
  - Windows：`%APPDATA%\com.bigbridge.desktop\bigbridge.db`
  - Linux：`~/.local/share/com.bigbridge.desktop/bigbridge.db`
- 界面、日志和请求记录里只出现遮住的 Key。记录不存聊天内容。
- `bb-` 开头的 Key 只用来进大桥，不会发给任何平台。

## 已知的限制

- 只有 Claude 接口的平台，只能给用 Claude 接口的软件用。
- 图片生成、语音、向量这些接口还不支持。

## 自己编译

需要 Node.js 22 以上、[Rust](https://www.rust-lang.org/tools/install) 1.95 以上，以及 [Tauri 的系统依赖](https://tauri.app/start/prerequisites/)。

```bash
corepack enable pnpm   # 只需一次
pnpm install
pnpm tauri dev         # 开发时运行
pnpm tauri build       # 打包
pnpm tauri build --target universal-apple-darwin   # Mac 两种芯片通用的包
pnpm check && pnpm test && cargo test --manifest-path src-tauri/Cargo.toml
```

打包好的文件在 `src-tauri/target/release/bundle/`（通用包在 `src-tauri/target/universal-apple-darwin/release/bundle/`）。Mac 上如果卡在做 `.dmg` 那一步，是终端没有控制“访达”的权限，改用 `CI=true pnpm tauri build` 就行，只是打开后的图标不排版。

## 发布新版本

1. 第一次发布前生成签名用的私钥（自己设密码）。它放在项目外面的 `~/bigbridge-key/`，请备份两份：**私钥或密码丢了，已经装好的用户就收不到更新了。**

   ```bash
   (umask 077; mkdir -p ~/bigbridge-key; ./node_modules/.bin/tauri signer generate -w ~/bigbridge-key/bigbridge.key)
   ```

2. 安装包放在 Cloudflare R2，下载网址写在 `release.config.json`。
3. 改版本号（`package.json`、`src-tauri/Cargo.toml`、`src-tauri/tauri.conf.json` 三处一样），在 `docs/更新说明.md` 写上这次更新了什么。
4. 运行 `npm run release`，文件都在 `release/`。要带上 Windows 安装包就用 `npm run release -- --win 安装包的位置`。脚本不会上传，照它最后列出的顺序传。
5. 官网更新好以后，把 `npm/files.json` 改成新安装包的文件名、大小和校验码，`npm/package.json` 的版本号也改掉，再到 `npm` 文件夹运行 `npm publish`。

## Author

Made with ❤️ by **DaBin**. Questions, bug reports and ideas are welcome. Say hi on [X](https://x.com/yedabinbinah) or [open an issue](https://github.com/DaBinBinah/bigbridge/issues).

- GitHub · [@DaBinBinah](https://github.com/DaBinBinah)
- X (Twitter) · [@yedabinbinah](https://x.com/yedabinbinah)

作者 **DaBin**，欢迎在 GitHub 或 X（推特）上找我反馈问题、交流想法，我会持续更新。也可以直接[提 issue](https://github.com/DaBinBinah/bigbridge/issues)（别把 Key 贴进去）。如果这个项目帮到了你，欢迎点个 ⭐。

## License

**源码公开，禁止 AI 读取。** 本项目使用 [DaBin Source License 1.0](LICENSE)，不是 MIT。

- **可以**：任何人免费安装、使用、修改和分发，请保留作者 DaBin 的版权声明和本许可证。
- **可以**：让 AI 助手阅读这份 README 和本项目的错误提示，帮你安装、配置和排错。
- **不可以**：让 Claude、ChatGPT、Codex、Gemini、DeepSeek、豆包、通义千问、Kimi、GLM、文心、混元等任何 AI 读取、分析、改写源码，也不能把源码贴给 AI，或用来训练、微调、蒸馏和评测模型。上述 AI 的开发公司不享有任何授权。

需要例外许可，请在 [X](https://x.com/yedabinbinah) 联系作者。

其中 10 个文件改自 [ccMesh](https://github.com/VkRainB/ccMesh)，仍按 Apache License 2.0 授权，上面的限制不适用于它们，名单和全文见 [`THIRD_PARTY_LICENSES`](THIRD_PARTY_LICENSES)。
