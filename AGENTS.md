# Windows 安装包

修改桌面应用后，在结束任务前打包 Windows NSIS 安装程序。优先运行 `pnpm desktop:build`。如果本机已安装项目依赖且 Corepack 无法启动 pnpm，在 PowerShell 中运行 `& node_modules/.bin/tauri.cmd build --bundles nsis`。

确认 `src-tauri/target/release/bundle/nsis/` 下的安装程序由本次构建生成，并在回复中提供文件路径。构建失败时说明失败原因。
