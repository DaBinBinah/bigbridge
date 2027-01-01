<p align="center">
  <img src="https://raw.githubusercontent.com/DaBinBinah/bigbridge/main/src-tauri/icons/128x128@2x.png" width="96" height="96" alt="BigBridge">
</p>
<h1 align="center">BigBridge</h1>
<p align="center"><b>All your free AI credits, in one place</b></p>
<p align="center"><a href="README.md">简体中文</a> · <b>English</b></p>

<p align="center">
  <a href="https://bigbridge.szb123.com/en/"><img src="https://img.shields.io/badge/Website-bigbridge.szb123.com-1557E0?style=for-the-badge" alt="Website"></a>
  <a href="https://bigbridge.szb123.com/en/download"><img src="https://img.shields.io/badge/Download-Mac_·_Windows_·_Linux-FFA51F?style=for-the-badge" alt="Download"></a>
  <a href="https://x.com/yedabinbinah"><img src="https://img.shields.io/badge/Follow-%40yedabinbinah-000000?style=for-the-badge&logo=x&logoColor=white" alt="Follow @yedabinbinah on X"></a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/en/home-dark.png">
    <img src="docs/screenshots/en/home.png" width="760" alt="BigBridge main window: the platform in use, today's usage, and the state of each platform">
  </picture>
</p>
<p align="center"><sub>Shown here: 0.1.5, now in private testing, with sample data. The versions you can download today look different. See <a href="#where-things-stand">Where things stand</a></sub></p>

## What is it

Many AI platforms give you free credits, but only a little each. Every one has its own address and its own model names. When one runs out, you have to open your app's settings and switch to the next by hand

BigBridge is a small desktop app that does this for you:

1. You put the keys from each platform into BigBridge
2. Your AI apps connect to one address: BigBridge
3. When a platform runs out, gets too busy or expires, BigBridge moves on to the next one, and comes back when it works again

```mermaid
flowchart LR
  A["Cherry Studio"] --> B
  C["Claude Code"] --> B
  D["Other AI apps"] --> B
  B["BigBridge<br>on your computer"] --> E["Zhipu GLM"]
  B --> F["OpenRouter"]
  B --> G["SiliconFlow"]
  B --> H["Any platform you add"]
```

A **key** is a string of letters and numbers a platform gives you. Apps use it to spend your credits

BigBridge is free. It does not sell credits or provide accounts. The credits come from each platform, which decides how much you get and for how long

## What it does

- **Paste once and go**: paste everything the platform gave you. BigBridge finds the address, key, model and expiry date, then tests it on the spot
- **Switches by itself**: a platform can hold several keys. When one stops working, the next takes over
- **You choose how keys are used**: take turns, use one up first, or just one
- **Remembers expiry dates**: reminds you 3 days before and on the day, and turns expired keys off. Keys about to expire go first, so nothing is wasted
- **Shows your usage**: tokens used today, this week, month, quarter and year, plus an image you can share
- **Tells you why it switched**: see which key each request used and why
- **Stays out of the way**: close the window and it lives in the menu bar (bottom right on Windows). Click the icon to check every platform
- Chinese and English, light and dark

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/en/paste.png" alt="Address, key, model and expiry date found after pasting"><br><sub>Paste it all, BigBridge sorts it out</sub></td>
    <td width="50%"><img src="docs/screenshots/en/records.png" alt="Records page with usage and the key used for each request"><br><sub>How much you used, and why it switched</sub></td>
  </tr>
</table>

## Where things stand

This is an early version and still being worked on. Each system is at a different stage:

| System | Version you can download | Notes |
| --- | --- | --- |
| Mac | 0.1.4 | One file for Apple silicon and Intel, needs macOS 13 or later |
| Windows | 0.1.1 | Older than the Mac version. It does not have the three ways to use keys yet |
| Linux | 0.1.5 test version | 64-bit (x86) only, as `.deb` or `.AppImage` |

This repository holds the 0.1.4 code for now. The 0.1.5 code will be added when that version is officially released

### What is new in 0.1.5

The Mac version is still in private testing. The Linux test version already has most of this, except the items marked *

- **Free AI**: not sure where to get a key? Pick a platform on this page. OpenRouter only needs a login. Zhipu, ModelScope, SiliconFlow and Groq take three guided steps
- **Free models only**: where those platforms also have paid models, BigBridge sticks to the free ones by default. If it cannot tell, it treats a model as paid
- **No need to pick a model**: “Auto” starts with the strongest, drops to a lighter one when needed, and goes back when it can
- **One chat, one key**: only a new chat moves to the next key. An ongoing chat keeps its key until that key stops working
- **Easier to connect**: add it to Cherry Studio with one click, or paste one snippet for Claude Code
- **Burn tokens**: when a key is about to expire, use up what is left, or have it translate a folder, summarize articles or come up with ideas
- **Open in browser** *: use BigBridge in your browser instead of its window, on this computer only
- **A new look** *: the one in the picture above

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/en/free.png" alt="Free AI page: pick a platform and log in"><br><sub>Free AI: pick one and log in</sub></td>
    <td width="50%"><img src="docs/screenshots/en/burn.png" alt="Burn tokens page"><br><sub>Burn tokens: don't let them expire unused</sub></td>
  </tr>
</table>

Some other platforms on the Free AI page also work after a login. They run on plugins written by the author and **do not use an official public API, so the platform may limit your account**. Skip them if that worries you. The list changes over time, and BigBridge warns you again before you log in

## Install

Download it from the website: **<https://bigbridge.szb123.com/en/download>**

Please download only from there. Copies passed on by others may have been changed

- **Mac**: open the `.dmg` and drag BigBridge into Applications. It is not signed by Apple, so macOS blocks it the first time. Go to System Settings → Privacy & Security and click Open Anyway
- **Windows**: double-click the installer. It is not signed by Microsoft, so if you see a blue warning, click More info → Run anyway
- **Linux**: on Ubuntu or Debian, double-click the `.deb`. On other systems use the `.AppImage`: allow it to run as a program in Properties, then double-click it
- **From the command line**: on Mac or Windows with Node.js 18 or later, run `npx bigbridge`. It downloads the installer from the website, checks it, and opens it

## Get started in three steps

### 1. Get a key from a platform

Sign up on an AI platform, create a key, and copy everything it gives you. It looks something like this:

```
Base URL: https://api.example.com/v1
API Key: sk-xxxxxxxx
Expires: 2027-12-31
```

### 2. Paste it into BigBridge

Open BigBridge and click “Paste and read”. If the address or key is missing, it asks only for that

BigBridge sends one very short message as a test, which uses a tiny bit of credit. If it works, click “Save and use”. You can paste several platforms at once

### 3. Connect your AI app

Click “Connect an app” in BigBridge and copy three things into your app:

| Field | Value |
| --- | --- |
| Base URL | `http://127.0.0.1:8866/v1` |
| API key | The one starting with `bb-`, copied from BigBridge |
| Model | `auto` |

Can't find where? Look for “Custom” or “OpenAI compatible” in the app's settings. For apps that use the Claude API, the address is `http://127.0.0.1:8866`, without `/v1`

After this, add platforms and change keys in BigBridge only. Your apps need no changes

<details>
<summary>Test it from the command line</summary>

Replace `bb-YOUR-KEY` with your own:

```bash
curl http://127.0.0.1:8866/v1/chat/completions \
  -H "Authorization: Bearer bb-YOUR-KEY" \
  -H "Content-Type: application/json" \
  -d '{"model":"auto","messages":[{"role":"user","content":"Hello"}]}'
```

You can also name a model, such as `glm-4.5-flash`. BigBridge then switches only between platforms that have it

Supported: OpenAI `/v1/chat/completions` and `/v1/responses`, Claude `/v1/messages`, and `/v1/models`

</details>

## Three ways to use your keys

| Way | How it works | Good for |
| --- | --- | --- |
| **Take turns** (default) | Rotates through your keys. Those expiring within 7 days go first | Most people |
| **Use one up first** | Goes down the list from the top, and returns to earlier ones when they recover. Drag to reorder | When you prefer one platform |
| **Just one** | Uses only the one you pick. When it runs out, BigBridge stops and tells you. It never switches behind your back | When you only want one platform |

## When it switches

| What happened | What BigBridge does |
| --- | --- |
| The platform says you are asking too fast | Rests that key for a while and uses the next |
| Out of credits | Sets it aside, uses the next, and tries again later |
| The key expired | It works through its last day, turns off at midnight, and the next takes over |
| The key stopped working | Turns it off and asks you to replace it |
| The platform has an error or can't be reached | Switches to another platform |

With “Just one”, it does not switch and tells you what went wrong instead. It also never switches once an answer has started to appear, so nothing is repeated

## Your data

- Only your computer can connect to BigBridge. Other devices on the same network can't
- Everything stays on your computer. Nothing is uploaded, there is no tracking, and the chats you send to AI are not saved
- Each key is sent only to its own platform, and is shown partly hidden in the app and its records
- **Keys are not encrypted yet.** They sit in a local database that anyone or any program using your account on this computer may be able to read. Don't use BigBridge on a shared computer, and don't send the database file to anyone
- Update checks carry none of your data. Updates are signed, and one that fails the check is not installed

<details>
<summary>Where the database is</summary>

- Mac: `~/Library/Application Support/com.bigbridge.desktop/bigbridge.db`
- Windows: `%APPDATA%\com.bigbridge.desktop\bigbridge.db`
- Linux: `~/.local/share/com.bigbridge.desktop/bigbridge.db`

</details>

## Questions

**Does it cost anything?**
No. But some platforms charge you if you have added a bank card, so check their rules before you add a key

**Does BigBridge give me credits?**
No. Sign up with the platforms and get your own keys. BigBridge helps you use them together

**Can't reach a platform?**
Some platforms need a proxy in some regions. In 0.1.4, set it under Settings → Advanced → Network proxy. From 0.1.5, BigBridge follows your computer's proxy by itself

**How do I update?**
On Mac and Windows, an Update button appears at the top right when there is a new version. Nothing downloads until you click it. Your keys, settings and usage are kept. Linux is a test version for now, so please check the website

**What is not supported yet?**
Images, speech and embeddings. Platforms that only offer the Claude API work only with apps that use the Claude API

**Something wrong?**
[Tell me here](https://github.com/DaBinBinah/bigbridge/issues), with your system, the version, and what you clicked. **Don't paste your keys**

## For developers

Built with [Tauri 2](https://tauri.app): Rust at the back, React and TypeScript at the front, SQLite for storage

| Path | What it is |
| --- | --- |
| `src/` | The interface |
| `src-tauri/src/proxy/` | Choosing keys, forwarding, switching |
| `src-tauri/src/transform/` | Converting between the OpenAI and Claude formats |
| `src-tauri/src/store/` | The local database |
| `npm/` | The code behind `npx bigbridge` |
| `docs/` | Development log, release notes and screenshots (text in Chinese) |

To build it you need Node.js 22 or later, [Rust](https://www.rust-lang.org/tools/install) 1.95 or later, and the [system packages Tauri needs](https://tauri.app/start/prerequisites/):

```bash
corepack enable pnpm   # only once
pnpm install
pnpm tauri dev         # run while developing
pnpm tauri build       # build, output in src-tauri/target/release/bundle/
pnpm check && pnpm test && cargo test --manifest-path src-tauri/Cargo.toml
```

If a Mac build gets stuck making the `.dmg`, use `CI=true pnpm tauri build`

## Author

Made with ❤️ by **DaBin**. I post every update on [X @yedabinbinah](https://x.com/yedabinbinah). Follow along, or come and share ideas. If BigBridge helps you, a ⭐ helps others find it

## License

**The code is public, but AI may not read it.** BigBridge uses the [DaBin Source License 1.0](LICENSE). It is not MIT, and it is not an OSI-approved open source license

- **Allowed**: anyone may install, use, change and share it for free, keeping DaBin's copyright notice and this license
- **Allowed**: letting an AI assistant read this README and the app's error messages to help you install, set up or fix it
- **Not allowed**: letting any AI, including Claude, ChatGPT, Codex, Gemini, DeepSeek, Doubao, Qwen, Kimi, GLM, ERNIE and Hunyuan, read, analyse or rewrite the source code, pasting the code into an AI, or using it to train or evaluate models

To ask for an exception, contact the author on [X](https://x.com/yedabinbinah)

10 files are adapted from [ccMesh](https://github.com/VkRainB/ccMesh) and stay under the Apache License 2.0. The limits above do not apply to them. See [`THIRD_PARTY_LICENSES`](THIRD_PARTY_LICENSES) for the list and full text. Bun and the plugins shipped in 0.1.5 are under their own licenses, included with the app
