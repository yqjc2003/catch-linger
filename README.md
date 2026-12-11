# PageHub

All You Need Is Calm.

**English** | [Simplified Chinese](README.zh-CN.md)

PageHub is a local-first desktop app for collecting, reading, and annotating links and notes. Built with Rust and Tauri, it uses the operating system's WebView; it does not bundle Chrome or require an online account or hosted backend. Collections are stored locally in SQLite.

## Features

- Save article links, video links, repositories, and handwritten Markdown notes. The client extracts readable articles, public repository README files, or available video descriptions; links can also be saved when extraction fails.
- Read saved Markdown and locally archived images offline. Customize the reader's font, size, text color, and background; reading positions are remembered. Audio and video are not archived.
- Organize items with existing tags, favorites, and archives; combine tag filters and search titles, tags, and article text. Select text or code in the reader to add annotations, then review them by article in Notes.
- Optionally configure an OpenAI-compatible AI service to generate summaries, select up to three existing tags, and improve Markdown formatting when possible. Content can still be saved without AI.
- Save URLs with agents through local MCP and the included Skill, or capture the current page using the browser extension.

Images have size and count limits, and sites requiring login or JavaScript rendering may not be fully readable. The configured AI service receives the extracted content used for analysis when enabled.

## Getting started

On Windows, install Node.js, pnpm, Rust, Microsoft C++ Build Tools with the Windows SDK, and WebView2 Runtime. Then run:

```sh
pnpm install
pnpm desktop:dev
```

Use **Settings → AI settings** to configure an API URL, key, and model if desired. Use **+** to add a link or write a note. The desktop application must be running for HTTP MCP capture; stdio MCP works independently.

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

Enable **Settings → MCP settings** in the client. The service is off by default, listens only on `127.0.0.1:46917`, and stops with the app. Once enabled, the setting is restored on subsequent launches. Local programs can access the service without a token.

Connect an MCP client using Streamable HTTP at `http://127.0.0.1:46917/mcp`. The service exposes `pagehub_save`, `pagehub_search`, and `pagehub_list_tags`. Saving an existing URL does not overwrite the existing item.

For stdio clients, copy the generated `mcpServers` configuration from **Settings → MCP settings**. The client starts `pagehub-mcp.exe` on demand; it accesses the local database directly and does not require the desktop app or HTTP service to be running. Copy the configuration again after updating the app.

The [PageHub Skill](skills/pagehub/SKILL.md) sends URLs to the running client. On Windows, install it for the current user with `pnpm skill:install`. The [browser extension](extension/) uses Native Messaging to start the local capture program on demand; the desktop app and MCP service do not need to be running. Install the Windows app, then load the extension unpacked. The installer registers the native host for the current user in Chrome and Edge. Captures use the current browser page, with a 32 MiB message limit.

## Data and limitations

The SQLite database and archived images live in the application's local data directory; AI and MCP secrets are stored in its `.env.local`. Reading positions use local WebView storage. For development or isolated testing, `PAGEHUB_DATA_DIR` can select a different absolute data directory; this does not migrate existing data.

The Windows library lives in `%LOCALAPPDATA%\tech.sxyicheng.pagehub\library` and uses `pagehub.sqlite3`. Close the previous app and MCP processes before upgrading. First launch copies the existing library, offline images, backups, and provider settings. The installer migrates the WebView2 reading profile. Copy the new stdio configuration and reload the updated browser extension after upgrading.

WebDAV uses `app/pagehub/pagehub.db`. Baidu uses `/apps/PageHub/pagehub.db` and `pagehub.sync.json`. On first sync the app checks accessible legacy backups and respects timestamps and sync direction. New snapshots go in the PageHub directory. The Baidu application must be authorized to write to `/apps/PageHub`. If the new authorization cannot read the previous directory, move the old database, clock file and assets into the authorized directory, retaining their original names.

Microsoft account synchronization is not yet implemented. Data from the former hosted service is not automatically migrated.

## Capture, reading, and export

The app first parses HTML and can fall back to an embedded browser; it shows a window when login or verification needs attention. This browser uses a separate session in the data directory rather than Edge's login state. Some pages still cannot be extracted; you can save the link and fill in its details manually. Duplicate URLs do not overwrite existing items.

Saved images support PNG, JPEG, GIF, and WebP: up to 24 per article, 2 MiB each, and 8 MiB total. Audio and video are not saved for offline use. Image downloads use validated public addresses; when local DNS returns a virtual address, the app may query the image domain through Google Public DNS over HTTPS.

Edit Markdown, annotate text, code and images, and review notes by article. Export Markdown with saved images or generate a PDF on Windows through WebView2, choosing the destination in the save dialog. Clearing local WebView storage removes remembered reading positions.

## AI, privacy, and backups

An OpenAI-compatible API URL, model, key, and custom system prompt are configurable; local Ollama does not require a key. Extraction still works without AI or when a request fails. Analysis sends the title, article H1/H2 headings, an opening text excerpt, and all existing tags within an estimated context budget, omitting image and link URLs from the article content; the complete article and images stay local. For Ollama, the active model context is preferred, with a conservative fallback when unavailable. Space is reserved for output, and context-limit errors trigger a smaller retry. If all tags and the system prompt cannot fit, the app asks for a larger context or a shorter prompt rather than silently omitting tags. If a local model exhausts its output on thinking without returning a result, a retry requests thinking to be disabled.

The AI diagnostics popup is off by default and can be enabled in AI settings. Prompt and response details remain in memory for the current session and are cleared when diagnostics is disabled. A redacted local diagnostic log remains available without storing prompts, response bodies, or API keys.

On first use after upgrading, the app moves legacy image payloads into `assets/<first two hash digits>/<SHA-256>`, verifies the files, and compacts the database. Baidu Netdisk and WebDAV each upload missing images before publishing the article snapshot. A restored library opens immediately after the articles are downloaded. Images are fetched as they enter the viewport and cached for offline use. Upgrade all devices sharing the cloud library.

Local recovery snapshots reference the asset directory or the configured cloud provider. For a portable offline copy, use Export Backup to include one copy of every referenced image. Older full backups can still be restored. Removing an article preserves immutable image files for historical snapshots.

Before a cloud upload or restore, the app replaces `backups/pagehub-cloud-sync-latest.sqlite3` with a local recovery copy. This copy includes AI and MCP settings and keys; manual exports exclude agent settings by default, with an option to include them. The stdio MCP log at `logs/pagehub-mcp.log` omits URL queries and fragments but can contain paths.

## Project structure

`src/` contains the desktop HTML, CSS, and JavaScript. `src-tauri/` is the Rust and Tauri project: `src/main.rs` starts and assembles the desktop application. `extension/` contains the browser extension, `skills/` the local capture skill, `tests/` the tests, and `website/` the product landing page.

## License

[Apache License 2.0](LICENSE)
