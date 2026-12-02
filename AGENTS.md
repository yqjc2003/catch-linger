# Windows 安装包

修改桌面应用后，在结束任务前打包 Windows NSIS 安装程序。优先运行 `pnpm desktop:build`。如果本机已安装项目依赖且 Corepack 无法启动 pnpm，在 PowerShell 中运行 `& node_modules/.bin/tauri.cmd build --bundles nsis`。

确认 `src-tauri/target/release/bundle/nsis/` 下的安装程序由本次构建生成，并在回复中提供文件路径。构建失败时说明失败原因。

# Git 提交信息

生成或编写 Git 提交信息时，遵循 Conventional Commits 格式：`<type>(<scope>): <description>`。scope 可省略；破坏性变更在 type 或 scope 后添加 `!`，或在正文中使用 `BREAKING CHANGE:` 说明。type 使用 `feat`、`fix`、`docs`、`style`、`refactor`、`perf`、`test`、`build`、`ci`、`chore` 或 `revert`，按实际变更选择。首行使用简洁、具体的描述，冒号后保留一个空格，不以句号结尾。需要补充背景或影响时，首行后空一行再写正文。
