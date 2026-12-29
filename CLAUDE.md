@AGENTS.md

以下说明给作者本人（或已获作者书面许可的人）使用的 AI 助手看。

# 大桥 BigBridge 开发说明

- 一句话：免费 AI 额度，大桥全接上。一个本地地址，后面轮流使用多个平台的多把 Key。
- 定位：轻量、简单、打开就会用。加功能前先问：小白用得上吗，会不会变重。
- 需求看 `../bigbridge-start/PROMPT.md`，进度记在 `docs/开发记录.md`，界面以 `../bigbridge-start/design/` 为准。
- 回复和界面文案用简单中文；界面同时有英文。界面文字每段最后不加句号，中间的保留。
- 仓库公开在 GitHub（DaBinBinah/bigbridge）。推送、发布 npm、创建 Release、上传安装包，都要等用户明确要求。
- 不读取、不修改 `~/.claude`、`~/.codex` 等其他软件的文件。
- 完整 Key 不能出现在日志、错误信息、请求记录和界面里；本地访问 Key 不能发给平台。
- 测试只用本地假服务器，不用真实 Key。
- 数据库旧的升级步骤不改，新变化往后追加。
- 拿别人的代码：先看许可证，再记进 `THIRD_PARTY_LICENSES`，文件开头写一行来源说明。

代码位置：`src-tauri/src/store`（数据库）、`proxy`（选 Key、转发、换下一把）、`transform`（协议互转）、`commands.rs`（界面调用的入口）；`src/`（界面；`src/lib/parse.ts` 认粘贴内容，`expiry.ts` 算有效期）。

常用命令：`pnpm check`、`pnpm test`、`cargo test --manifest-path src-tauri/Cargo.toml`、`pnpm tauri dev`、`pnpm tauri build`。
