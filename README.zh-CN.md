# PageHub

All You Need Is Calm.

[English](README.md) | **简体中文**

PageHub 是本地优先的桌面收藏与阅读应用，用于收录链接、阅读文章和整理笔记。客户端基于 Rust 和 Tauri，使用操作系统自带的 WebView，不内嵌 Chrome，也不依赖在线账号或托管后端。收藏保存在本机 SQLite 中。

## 主要功能

- 收录文章链接、视频链接、代码库及手写 Markdown 笔记。客户端提取网页正文、公开代码库 README 或可读取的视频介绍；无法提取时仍可保存链接并手工补充信息。
- 离线阅读已保存的 Markdown 正文和本地图片，调整字体、字号、文字颜色和背景，并自动记录阅读位置。音频和视频不会保存到本地。
- 使用已有标签、喜欢和归档整理内容；支持标签组合筛选，以及按标题、标签和正文搜索。在阅读器中选择文字或代码可添加批注，并在「笔记」中按文章查看。
- 可选配置 OpenAI 兼容的 AI 服务，生成摘要、从已有标签中选择最多三个标签，并在条件允许时优化 Markdown 排版；不配置 AI 也可以保存内容。
- 支持 Agent 通过本地 MCP 和 Skill 收录网址；浏览器扩展通过本机程序收录当前页面。

图片保存有数量和大小限制；需要登录或依赖 JavaScript 渲染的网站可能无法完整读取。启用 AI 后，参与分析的网页内容会发送给所配置的服务。

## 开始使用

Windows 环境需要 Node.js、pnpm、Rust、Microsoft C++ Build Tools（含 Windows SDK）和 WebView2 Runtime。安装后在项目根目录运行：

```sh
pnpm install
pnpm desktop:dev
```

如需 AI 功能，可在「设置 → AI 设置」中配置兼容服务的 API 地址、密钥和模型。点击「＋」收录网址或手写文章。通过 HTTP MCP 收录时需要保持桌面客户端运行；stdio MCP 可独立运行。

```sh
pnpm build                 # 构建桌面程序，不生成安装包
pnpm desktop:build         # 生成 Windows NSIS 安装程序
pnpm lint
pnpm typecheck
pnpm test
cargo test --locked --manifest-path src-tauri/Cargo.toml
```

Windows 安装程序生成在 `src-tauri/target/release/bundle/nsis/`。首次构建可能下载 NSIS 打包工具。安装程序使用系统 WebView2 Runtime；如果电脑尚未安装，可能需要联网安装该运行时。

## 本地 MCP、Skill 与浏览器扩展

在客户端「设置 → MCP 设置」启用服务。服务默认关闭，仅监听 `127.0.0.1:46917`，随客户端退出而停止；开启后下次启动客户端会自动恢复。本机程序无需密钥即可访问服务。

MCP 客户端使用 Streamable HTTP 连接 `http://127.0.0.1:46917/mcp`。服务提供 `pagehub_save`、`pagehub_search` 和 `pagehub_list_tags`；重复收录已有网址不会覆盖原收藏。

也可以使用 stdio 接入：打开「设置 → MCP 设置」，复制其中生成的 `mcpServers` 配置，客户端会按需启动 `pagehub-mcp.exe`。它直接访问本地数据，不需要运行 PageHub 或启用 HTTP 服务；更新应用后请重新复制配置。

[PageHub Skill](skills/pagehub/SKILL.md) 可将网址交给正在运行的客户端。Windows 下执行 `pnpm skill:install` 可为当前用户安装 Skill。[浏览器扩展](extension/)通过 Native Messaging 按需启动本机收录程序，无需运行客户端或启用 MCP。安装 Windows 安装包后，以未打包扩展方式加载；安装程序会为当前用户注册 Chrome 和 Edge 的本机程序。插件使用当前浏览器页面的内容，消息上限为 32 MiB。

## 数据与限制

SQLite 数据库和归档图片位于应用的本地数据目录，AI 密钥保存在该目录的 `.env.local`；阅读位置保存在本地 WebView 存储中。开发或隔离测试可使用环境变量 `PAGEHUB_DATA_DIR` 指定其他绝对路径，此操作不会迁移已有数据。

Windows 资料库位于 `%LOCALAPPDATA%\tech.sxyicheng.pagehub\library`，数据库名为 `pagehub.sqlite3`。升级前退出旧客户端和 MCP 进程。首次打开时会复制旧版资料库、离线图片、备份和服务设置；安装程序会迁移已有的 WebView2 阅读记录。升级后请重新复制 stdio 配置，并重新加载新版浏览器扩展。

WebDAV 使用 `app/pagehub/pagehub.db`，百度网盘使用 `/apps/PageHub/pagehub.db` 和 `pagehub.sync.json`。首次同步会检查可访问的旧备份，按同步方向和更新时间处理；新快照写入 PageHub 目录。百度开放平台应用需要有 `/apps/PageHub` 的写权限。如果新授权无法读取旧目录，请先将旧目录里的数据库、同步记录和 assets 移入新授权目录，保留文件名。

Microsoft 账号同步尚未实现；旧托管服务的数据不会自动迁移。

## 收录与阅读

新增链接时，应用先解析 HTML，必要时使用后台内嵌浏览器；遇到持续的登录或验证要求时会显示窗口供用户处理。该浏览器使用数据目录下的独立会话，不读取 Edge 登录状态。网页仍可能无法提取；可以只保存链接并手工补充信息。重复收录不会覆盖已有收藏。

文章图片支持 PNG、JPEG、GIF、WebP，每篇最多 24 张、每张不超过 2 MiB、合计不超过 8 MiB；无法保存的图片会提示。音频和视频不会离线保存。图片下载只连接经过校验的公网地址；本机 DNS 返回虚拟地址时，应用可能通过 Google 公共 DNS 的 HTTPS 接口查询图片域名。

阅读器支持修改 Markdown 正文、添加文字、代码和图片批注、查看按文章分组的笔记，以及导出 Markdown 或 PDF。导出时可选择保存位置；Markdown 包含保存的图片，Windows PDF 由 WebView2 生成。阅读位置保存在本机 WebView 存储中，清除该存储会丢失阅读位置。

## AI、隐私与备份

AI 设置支持 OpenAI 兼容的 API 地址、模型、密钥及自定义系统提示词；本机 Ollama 可不填写密钥。未配置或请求失败时仍可保存本地提取的内容。分析时会根据模型上下文预算发送网页标题、文章的 H1/H2 标题、开头正文片段及所有已有标签，移除正文中的图片、链接等资源地址；完整正文和图片仍保存在本地。Ollama 优先使用已加载模型的实际上下文长度，无法确定时采用保守默认值。程序会为输出保留空间，使用保守估算并在上下文超限时缩小内容重试；若全部标签和系统提示词无法放入上下文，会提示用户调整设置，不会静默丢弃标签。本地模型耗尽思考额度而未返回结果时会尝试关闭思考后重试。

AI 诊断弹窗默认关闭，可在「AI 设置」中勾选启用；提示词与模型响应详情只保留在当前会话中，关闭诊断时清除。脱敏诊断日志继续保存在本机，不包含提示词、响应正文或 API Key。

云同步实际上传或还原前，应用会更新本地恢复文件 `backups/pagehub-cloud-sync-latest.sqlite3`。这份备份包含 AI 和 MCP 配置及密钥；手动导出备份默认不包含 Agent 配置，可按需勾选。stdio MCP 日志位于数据目录的 `logs/pagehub-mcp.log`，记录的 URL 省略查询参数和片段，但仍可能包含路径。

升级后首次打开资料库时，应用会把旧库中的图片写入数据目录下的 `assets/<哈希前两位>/<SHA-256>`，校验后压实 SQLite。百度网盘和 WebDAV 各自只补传缺少的图片，再发布正文和图片索引。新设备先恢复文章，图片滚动到可见区域时下载并缓存，离线时可阅读正文和已缓存图片。使用同一云端资料库的设备都需要升级。

本地同步恢复文件依赖同目录树下的资源库或对应云盘。跨设备、离线归档请使用「导出备份」，导出的单个文件包含每张图片的一份副本。旧版完整备份仍可还原。为保留历史快照引用的图片，删除文章只删除引用，已保存的资源文件继续保留。

## 项目结构

`src/` 存放桌面应用的 HTML、CSS 和 JavaScript；`src-tauri/` 是 Rust 和 Tauri 工程，其中 `src/main.rs` 是桌面启动入口。`extension/` 是浏览器扩展，`skills/` 是本地收录技能，`tests/` 存放测试，`website/` 是产品落地页。

## 许可

[Apache License 2.0](LICENSE)
