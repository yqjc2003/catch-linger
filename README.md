# CatchLinger · 拾藏

**English** | [简体中文](README.zh-CN.md)

CatchLinger is a local-first desktop app for collecting, reading, and annotating links and notes. Built with Rust and Tauri, it uses the operating system's WebView; it does not bundle Chrome or require an online account or hosted backend. Collections are stored locally in SQLite.

## Features

- Save article links, video links, repositories, and handwritten Markdown notes. The client extracts readable articles, public repository README files, or available video descriptions; links can also be saved when extraction fails.
- Read saved Markdown and locally archived images offline. Customize the reader's font, size, text color, and background; reading positions are remembered. Audio and video are not archived.
- Organize items with existing tags, favorites, and archives; combine tag filters and search titles, tags, and article text. Select text or code in the reader to add annotations, then review them by article in Notes.
- Optionally configure an OpenAI-compatible AI service to generate summaries, select up to three existing tags, and improve Markdown formatting when possible. Content can still be saved without AI.
- Optionally enable a local MCP service so agents, the included Skill, and the browser extension can submit URLs to the desktop app.

Images have size and count limits, and sites requiring login or JavaScript rendering may not be fully readable. The configured AI service receives the extracted content used for analysis when enabled. See the [desktop notes](docs/desktop.md) for details and limitations.

## Getting started

On Windows, install Node.js, pnpm, Rust, Microsoft C++ Build Tools with the Windows SDK, and WebView2 Runtime. Then run:

```sh
pnpm install
pnpm desktop:dev
```

Use **Settings → AI settings** to configure an API URL, key, and model if desired. Use **+** to add a link or write a note. The desktop application must be running for local MCP capture.

```sh
pnpm build                 # Build the desktop executable without an installer
pnpm desktop:build         # Build a Windows NSIS installer
pnpm lint
pnpm typecheck
pnpm test
cargo test --locked --manifest-path src-tauri/Cargo.toml
```

The Windows installer is written to `src-tauri/target/release/bundle/nsis/`. Building it may download the NSIS packaging tools. The installer uses the system WebView2 Runtime and may need network access to install it if missing.

## Local MCP, Skill, and browser extension

Enable **Settings → MCP 设置** in the client. The service is off by default, listens only on `127.0.0.1:46917`, and stops with the app. Once enabled, the setting is restored on subsequent launches. Local programs can access the service without a token.

Connect an MCP client using Streamable HTTP at `http://127.0.0.1:46917/mcp`. The service exposes `catchlinger_save`, `catchlinger_search`, and `catchlinger_list_tags`. Saving an existing URL does not overwrite the existing item.

For stdio clients, copy the generated `mcpServers` configuration from **Settings → MCP 设置**. The client starts `cl-mcp.exe` on demand; it accesses the local database directly and does not require the desktop app or HTTP service to be running. Copy the configuration again after updating the app.

The [catch-and-linger Skill](skills/catch-and-linger/SKILL.md) sends URLs to the running client. On Windows, install it for the current user with `pnpm skill:install`. The [browser extension](extension/) also uses local MCP; load it as an unpacked extension.

## Data and limitations

The SQLite database and archived images live in the application's local data directory; AI and MCP secrets are stored in its `.env.local`. Reading positions use local WebView storage. For development or isolated testing, `CATCHLINGER_DATA_DIR` can select a different absolute data directory; this does not migrate existing data.

On Windows, the default data directory is `%LOCALAPPDATA%\catchlinger`. On first launch the app copies the database and secrets from the former `tech.sxyicheng.catchlinger` directory without overwriting existing files. The old directory is retained and continues to hold existing reading positions. Quit the previous version before upgrading.

Backup restoration, WebDAV synchronization, and Microsoft account synchronization are not yet implemented. Data from the former hosted service is not automatically migrated. See [desktop documentation](docs/desktop.md) for capture, privacy, and storage details.

## Project structure

`src/` contains the desktop HTML, CSS, and JavaScript. `src-tauri/` is the Rust and Tauri project: `src/main.rs` starts and assembles the desktop application. `extension/` contains the browser extension, `skills/` the local capture skill, and `tests/` and `docs/` contain tests and documentation.

## License

[Apache License 2.0](LICENSE)
