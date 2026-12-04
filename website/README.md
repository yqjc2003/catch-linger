# CatchLinger 产品介绍页

这是独立的纯静态网站。将仓库导入 Vercel 时，把 Root Directory 设置为 `website`，Framework Preset 选择 Other，无需构建命令，输出目录留空即可。也可以将此目录直接部署为静态网站。

下载按钮指向 GitHub 的 `desktop-latest` Release。推送到 `main` 后，Windows 发布工作流会构建 NSIS 安装程序，并更新该 Release 中的 `CatchLinger-Windows-Setup.exe`。首次工作流成功前，下载页面尚不存在。需要在 GitHub 仓库设置中允许 Actions 对仓库内容写入，并确保没有阻止更新该标签的规则。
