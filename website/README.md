# CatchLinger 产品介绍页

这是独立的纯静态网站。将仓库导入 Vercel 时，把 Root Directory 设置为 `website`，Framework Preset 选择 Other，无需构建命令，输出目录留空即可。也可以将此目录直接部署为静态网站。

下载按钮直接指向 GitHub `desktop-latest` Release 中的 Windows 安装程序。推送到 `main` 后，Windows 发布工作流会构建 NSIS 安装程序，并更新该 Release 中的 `CatchLinger-Windows-Setup.exe`。首次工作流成功前，安装程序下载链接尚不可用。需要在 GitHub 仓库设置中允许 Actions 对仓库内容写入，并确保没有阻止更新该标签的规则。

正式发布时，先在 `develop` 中更新 `src-tauri/tauri.conf.json`、`src-tauri/Cargo.toml` 和 `package.json` 的版本号，并更新 `Cargo.lock`；将更改合并到 `main`。然后在该提交上创建并推送与 Tauri 版本一致的标签，例如 `git tag v0.2.0` 和 `git push origin v0.2.0`。工作流会为该标签构建独立的 Windows 安装程序并创建 Release，保留历史版本；它不会覆盖已有的版本 Release。标签必须指向 `main` 上的提交，版本格式为 `v主版本.次版本.修订版本`。`desktop-latest` 仍由推送到 `main` 的构建更新。
