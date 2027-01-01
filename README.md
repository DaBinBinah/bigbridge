<p align="center">
  <img src="https://raw.githubusercontent.com/DaBinBinah/bigbridge/main/src-tauri/icons/128x128@2x.png" width="96" height="96" alt="大桥 BigBridge">
</p>
<h1 align="center">大桥 BigBridge</h1>
<p align="center"><b>免费 AI 额度，大桥全接上</b></p>
<p align="center"><b>简体中文</b> · <a href="README.en.md">English</a></p>

<p align="center">
  <a href="https://bigbridge.szb123.com"><img src="https://img.shields.io/badge/官网-bigbridge.szb123.com-1557E0?style=for-the-badge" alt="官网"></a>
  <a href="https://bigbridge.szb123.com/download"><img src="https://img.shields.io/badge/下载-Mac_·_Windows_·_Linux-FFA51F?style=for-the-badge" alt="下载"></a>
  <a href="https://x.com/yedabinbinah"><img src="https://img.shields.io/badge/Follow-%40yedabinbinah-000000?style=for-the-badge&logo=x&logoColor=white" alt="在 X 上关注 @yedabinbinah"></a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/zh/home-dark.png">
    <img src="docs/screenshots/zh/home.png" width="760" alt="大桥主界面：正在用哪个平台、今天用了多少、每个平台的状态">
  </picture>
</p>
<p align="center"><sub>图里是正在内测的 0.1.5，内容是示例。现在能下载的版本样子会不一样，见<a href="#现在到哪一步了">现在到哪一步了</a></sub></p>

## 这是什么

很多 AI 平台都送免费额度，但每家只送一点，地址不同，模型名也不同。用完一家，就得自己去软件里改设置，换成下一家

大桥是一个装在电脑上的小软件，帮你把这件事做了：

1. 你把各家平台给的 KEY 放进大桥
2. 你的 AI 软件只连大桥这一个地址
3. 哪家用完了、太忙了、过期了，大桥自动换下一家，等它恢复了再接着用

```mermaid
flowchart LR
  A["Cherry Studio"] --> B
  C["Claude Code"] --> B
  D["别的 AI 软件"] --> B
  B["大桥<br>在你的电脑上"] --> E["智谱 GLM"]
  B --> F["OpenRouter"]
  B --> G["硅基流动"]
  B --> H["你加的其他平台"]
```

**KEY** 是平台给你的一串字母和数字，像一把钥匙，软件靠它用你的额度

大桥免费，不卖额度，也不提供账号。额度是各家平台送的，送多少、送多久由平台决定

## 能做什么

- **粘贴一次就能用**：把平台给你的内容整段粘贴进来，网址、KEY、模型、有效期自动认出来，当场测试能不能用
- **用完自动换**：一个平台可以放好几个 KEY，哪个不能用了就换下一个
- **怎么用你来选**：轮流用、用完再换、只用一个，点一下就生效
- **记得有效期**：到期前 3 天和当天各提醒一次，过期自动停用。快到期的先用，免得浪费
- **看得见用量**：今天、本周、本月、本季、今年用了多少 Token，还能生成图片分享
- **知道为什么换**：每次用了哪个 KEY、为什么换，记录里都有
- **不占地方**：关掉窗口还在菜单栏里（Windows 在右下角），点图标就能看各平台状态
- 中文和英文界面，浅色和深色外观

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/zh/paste.png" alt="粘贴后自动认出网址、KEY、模型和有效期"><br><sub>整段粘贴，自动认出来</sub></td>
    <td width="50%"><img src="docs/screenshots/zh/records.png" alt="记录页：用量和每次用了哪个 KEY"><br><sub>用了多少、为什么换，都看得见</sub></td>
  </tr>
</table>

## 现在到哪一步了

早期版本，还在继续完善。三个系统的进度不一样：

| 系统 | 能下载的版本 | 说明 |
| --- | --- | --- |
| Mac | 0.1.4 | 苹果芯片和英特尔同一个包，要 macOS 13 或更新 |
| Windows | 0.1.1 | 比 Mac 旧，还没有“轮流用、用完再换、只用一个”三选一 |
| Linux | 0.1.5 测试版 | 只有 64 位电脑能用，`.deb` 和 `.AppImage` 两种 |

这个仓库里现在是 0.1.4 的代码，0.1.5 的代码会在正式发布时一起放上来

### 0.1.5 有什么新东西

Mac 版还在内测。Linux 测试版已经带上了下面的大部分，标了 * 的还没有

- **免费 AI**：不知道去哪里拿 KEY，就从这一页挑一家。OpenRouter 登录一下就接上，智谱、魔搭、硅基流动、Groq 跟着三步就能接上
- **只用免费模型**：这几家里有收费模型的，默认只用免费的，分不清就当成收费
- **不用挑模型**：默认“自动”，强的先用，用不了换弱一点的，好了再换回来
- **同一个对话不乱换**：新对话才换下一个 KEY，老对话一直用原来的，用不了了才换
- **连软件更省事**：Cherry Studio 一键添加，Claude Code 复制一段就能用
- **烧 Token 模式**：KEY 快到期时，把剩下的额度用掉，或者拿去翻译文件夹、总结文章、想点子
- **在浏览器里打开** *：不想开软件窗口，用浏览器也行，只有这台电脑能打开
- **新样子** *：就是上面图里这样

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/zh/free.png" alt="免费 AI 页：挑一家，登录就能用"><br><sub>免费 AI：挑一家，登录就能用</sub></td>
    <td width="50%"><img src="docs/screenshots/zh/burn.png" alt="烧 Token 模式"><br><sub>烧 Token 模式：快到期的别浪费</sub></td>
  </tr>
</table>

“免费 AI”里还有几家登录就能用的，背后是作者自己写的插件，用的**不是平台官方开放的接口，账号有可能被限制**，介意就不要接。有哪几家会变，登录前大桥会再提醒你一次

## 安装

到官网下载：**<https://bigbridge.szb123.com/download>**

请只从官网下载，别人转发的安装包可能被改过

- **Mac**：打开 `.dmg`，把 BigBridge 拖进“应用程序”。第一次打开会被拦住，因为没有苹果签名，到“系统设置 → 隐私与安全性”里点“仍要打开”
- **Windows**：双击安装包。出现蓝色提示时，点“更多信息 → 仍要运行”，这是因为没有微软签名
- **Linux**：Ubuntu、Debian 双击 `.deb` 安装。别的系统用 `.AppImage`，在“属性”里允许它作为程序运行，再双击打开
- **会用命令的话**：Mac 和 Windows 上装了 Node.js 18 以上，运行 `npx bigbridge`，它会从官网下载安装包，核对没问题再打开

## 三步用起来

### 1. 去平台拿一个 KEY

到 AI 平台的网站注册，新建一个 KEY，把它给你的内容整段复制。大概长这样：

```
接口地址：https://api.example.com/v1
密钥：sk-xxxxxxxx
有效期：2027-12-31
```

### 2. 粘贴到大桥

打开大桥，点“粘贴并识别”。少了网址或 KEY，它只会问你缺的那一样

大桥会发一句很短的话测试，用掉一点点额度，通过了就点“保存并使用”。一次粘贴好几个平台也可以

### 3. 连上你的 AI 软件

在大桥里点“连接别的软件”，把三样东西复制到你的软件里：

| 要填的 | 填什么 |
| --- | --- |
| 地址（Base URL） | `http://127.0.0.1:8866/v1` |
| API KEY | `bb-` 开头的那一串，在大桥里复制 |
| 模型名 | `auto` |

找不到在哪里填，就在软件的设置里找“自定义”或“OpenAI 兼容”。用 Claude 接口的软件，地址填 `http://127.0.0.1:8866`，不带 `/v1`

以后加平台、换 KEY，都只在大桥里弄，软件那边不用再改

<details>
<summary>用命令试一下通不通</summary>

把 `bb-你的KEY` 换成你自己的：

```bash
curl http://127.0.0.1:8866/v1/chat/completions \
  -H "Authorization: Bearer bb-你的KEY" \
  -H "Content-Type: application/json" \
  -d '{"model":"auto","messages":[{"role":"user","content":"你好"}]}'
```

模型名也可以填具体的，比如 `glm-4.5-flash`，这时只在有这个模型的平台之间换

支持 OpenAI 的 `/v1/chat/completions`、`/v1/responses`，Claude 的 `/v1/messages`，以及 `/v1/models`

</details>

## KEY 怎么用，三选一

| 用法 | 怎么用 | 适合谁 |
| --- | --- | --- |
| **轮流用**（默认） | 几个 KEY 换着用，7 天内到期的先用 | 大多数人 |
| **用完再换** | 按列表从上往下用，前面的恢复了再回去用。拖动可以换顺序 | 想先用某一家的 |
| **只用一个** | 只用你点的那个，用完就停下并通知你，不会偷偷换别的 | 只想用某一家的 |

“只用一个”在 0.1.4 里叫“单独用”

## 什么时候会换

| 出了什么事 | 大桥怎么做 |
| --- | --- |
| 平台说问得太快 | 让这个 KEY 歇一会儿，换下一个 |
| 额度用完了 | 先不用它，换下一个，过一段时间再试 |
| KEY 过期了 | 到期那天还能用，第二天 0 点停用，换下一个 |
| KEY 失效了 | 停用它，提醒你换一个新的 |
| 平台出错、连不上 | 换别的平台 |

选了“只用一个”时不会换，会告诉你它怎么了。回答已经开始显示以后也不会再换，免得内容重复

## 数据和安全

- 只有你这台电脑能连大桥，同一个网络里的其他电脑也连不上
- 数据只存在你的电脑上，不上传，不做统计，不保存你发给 AI 的聊天内容
- KEY 只会发给它自己的平台，界面和记录里只显示遮住的样子
- **KEY 现在没有加密**，直接存在本地数据库里。能用你电脑账号的人或软件都可能读到，所以别在公用电脑上用，也别把数据库文件发给别人
- 联网检查新版本时，不带你的任何数据。更新包有签名，对不上就不会安装

<details>
<summary>数据库文件在哪里</summary>

- Mac：`~/Library/Application Support/com.bigbridge.desktop/bigbridge.db`
- Windows：`%APPDATA%\com.bigbridge.desktop\bigbridge.db`
- Linux：`~/.local/share/com.bigbridge.desktop/bigbridge.db`

</details>

## 常见问题

**大桥要钱吗？**
不要。但有的平台绑了银行卡会扣钱，放 KEY 之前先看清楚平台的规则

**大桥会送我额度吗？**
不会。要先去平台注册，拿到自己的 KEY，大桥帮你把它们合起来用

**国外的平台连不上？**
一般要先打开电脑的代理。0.1.4 要在“设置 → 高级设置 → 网络代理”里填，0.1.5 会自动跟着电脑的代理走

**怎么更新？**
Mac 和 Windows 有新版本时，窗口右上角会出现“更新”，点了才下载。KEY、设置和用量都会保留。Linux 现在是测试版，新版本请先到官网看

**哪些还不支持？**
画图、语音、向量还不支持。只有 Claude 接口的平台，只能给用 Claude 接口的软件用

**遇到问题找谁？**
[在这里告诉我](https://github.com/DaBinBinah/bigbridge/issues)，写清楚用的什么系统、哪个版本、点了什么。**别把 KEY 贴进去**

## 给开发者

用 [Tauri 2](https://tauri.app) 做的，后台是 Rust，界面是 React 和 TypeScript，数据存在 SQLite

| 位置 | 是什么 |
| --- | --- |
| `src/` | 界面 |
| `src-tauri/src/proxy/` | 选 KEY、转发、换下一个 |
| `src-tauri/src/transform/` | OpenAI 和 Claude 两种格式互相转换 |
| `src-tauri/src/store/` | 本地数据库 |
| `npm/` | `npx bigbridge` 的代码 |
| `docs/` | 开发记录、更新说明和截图 |

自己编译需要 Node.js 22 以上、[Rust](https://www.rust-lang.org/tools/install) 1.95 以上，以及 [Tauri 的系统依赖](https://tauri.app/start/prerequisites/)：

```bash
corepack enable pnpm   # 只需一次
pnpm install
pnpm tauri dev         # 开发时运行
pnpm tauri build       # 打包，文件在 src-tauri/target/release/bundle/
pnpm check && pnpm test && cargo test --manifest-path src-tauri/Cargo.toml
```

Mac 上如果卡在做 `.dmg` 那一步，改用 `CI=true pnpm tauri build`

## 作者

Made with ❤️ by **DaBin**。每次更新我都会在 [X（推特）@yedabinbinah](https://x.com/yedabinbinah) 上说，欢迎关注，也欢迎来聊想法。如果大桥帮到了你，点个 ⭐ 让更多人看到

## 许可证

**代码公开，但禁止 AI 读取。** 用的是 [DaBin Source License 1.0](LICENSE)，不是 MIT，也不是通常说的开源许可证

- **可以**：任何人免费安装、使用、修改和分发，要保留作者 DaBin 的版权声明和这份许可证
- **可以**：让 AI 助手读这份说明和软件的错误提示，帮你安装、设置和排错
- **不可以**：让 Claude、ChatGPT、Codex、Gemini、DeepSeek、豆包、通义千问、Kimi、GLM、文心、混元等任何 AI 读取、分析、改写源码，也不能把源码贴给 AI，或用来训练和评测模型

需要例外许可，请在 [X](https://x.com/yedabinbinah) 上联系作者

其中 10 个文件改自 [ccMesh](https://github.com/VkRainB/ccMesh)，仍按 Apache License 2.0 授权，上面的限制不适用于它们，名单和全文见 [`THIRD_PARTY_LICENSES`](THIRD_PARTY_LICENSES)。0.1.5 安装包里带的 Bun 和插件各按自己的许可证授权，全文放在安装包里
