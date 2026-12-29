# 大桥 BigBridge

**免费 AI 额度，一座桥全接上。**

> 🚧 开发中（0.1.0 雏形）。能用，但还没有正式发布，数据格式以后可能会变。

很多 AI 平台都送免费额度，但每个平台地址不同、模型名不同、额度还会用完。
大桥在你的电脑上开一个本地地址，把这些平台和 Key 都接在后面。别的软件只填这一个地址，哪把 Key 限流了、用完了，大桥自动换下一把。

![主界面](docs/screenshots/light.png)

## 能做什么

- 一个平台可以放多把 Key，限流、额度用完、失效都分开记。
- 模型名填 `auto`，换平台时自动用那个平台的默认模型。
- 两种用法：**轮着用**（几把一起分担），**用完再换**（先用最上面的）。
- 能看到每次请求用了哪把 Key，为什么换。
- 支持 OpenAI 的 `/v1/chat/completions`、`/v1/responses`，Claude 的 `/v1/messages`，以及 `/v1/models`。

内置：智谱 GLM、硅基流动、魔搭 ModelScope、OpenRouter、Groq、Google Gemini、Cerebras、NVIDIA、Mistral，也可以自己加。

## 安装

还没有公开的下载，目前需要自己打包（见下面“自己编译”）。打包好以后：

- **Mac**：打开 `.dmg`，把 BigBridge 拖进“应用程序”。没有苹果签名，发给别的电脑时，第一次打开会被拦住，要到“系统设置 → 隐私与安全性”里点“仍要打开”。需要 macOS 13 或更新。
- **Windows、Linux**：代码按能用来写，但还没有在真机上试过。

## 放 Key

1. 打开大桥，点“添加平台”，选一个平台。
2. 去那个平台的官网申请 Key，粘贴进来，一行一把。
3. 点“获取列表”选一个默认模型，拿不到就直接手填模型名，再点“添加”。
4. 点开平台那一行，可以测试、改备注、关掉或更换某一把 Key。“测试”会真的发一句很短的话，会用掉一点点额度。

访问国外平台需要代理时，在“设置 → 出网代理”里填。

## 连别的软件

| 要填的 | 填什么 |
| --- | --- |
| 地址（Base URL） | `http://127.0.0.1:8866/v1`，主页点“复制地址” |
| API Key | 设置里的“本地访问 Key”，`bb-` 开头，点“复制” |
| 模型名 | `auto` |

用 Claude 接口的软件，地址填 `http://127.0.0.1:8866`（不带 `/v1`）。

先用一条命令试试，把 `bb-你的Key` 换成你的本地访问 Key：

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
| 平台没有这个模型 | 换平台，提醒你检查默认模型 |
| 平台出错、超时、连不上 | 换平台，这个平台连续出错就先休息 |
| 请求本身有问题 | 直接告诉你，不换 |

回答已经开始往外发，就不会再换，免得内容重复。中途断了会明确报错。

## 数据和安全

- 只监听本机 `127.0.0.1`，局域网里的其他电脑连不上。
- 数据只存在你的电脑上，不上传，没有统计。
- **Key 目前直接存在本地数据库里，没有加密。** Mac 和 Linux 上文件只有你自己的账号能读，但能登录你账号的人或软件都读得到。别把数据库文件发给别人。
  - Mac：`~/Library/Application Support/com.bigbridge.desktop/bigbridge.db`
  - Windows：`%APPDATA%\com.bigbridge.desktop\bigbridge.db`
  - Linux：`~/.local/share/com.bigbridge.desktop/bigbridge.db`
- 界面、日志和请求记录里只出现遮住的 Key。记录不存聊天内容。
- 本地访问 Key 只用来进大桥，不会发给任何平台。

## 已知的限制

- 选“Claude 格式”的自定义平台，只能给用 Claude 接口的软件用。
- 图片生成、语音、向量这些接口还不支持。

## 自己编译

需要 Node.js 22 以上、[Rust](https://www.rust-lang.org/tools/install) 1.95 以上，以及 [Tauri 的系统依赖](https://tauri.app/start/prerequisites/)。

```bash
corepack enable pnpm   # 只需一次
pnpm install
pnpm tauri dev         # 开发时运行
pnpm tauri build       # 打包
pnpm check && pnpm test && cargo test --manifest-path src-tauri/Cargo.toml
```

打包好的文件在 `src-tauri/target/release/bundle/`。Mac 上如果卡在做 `.dmg` 那一步，是终端没有控制“访达”的权限，改用 `CI=true pnpm tauri build` 就行，只是打开后的图标不排版。

## 作者

yedabin。用到的开源代码见 [`THIRD_PARTY_LICENSES`](THIRD_PARTY_LICENSES)。
