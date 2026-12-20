# 发布指南

发布工作流为 `.github/workflows/release.yml`，沿用 CI 的安全扫描、固定 SHA 的 Actions 与最小权限。

## 手动试包（Mac 临时签名，不发布）

在 GitHub 仓库进入 **Actions → Release builds → Run workflow**，分支选择 `main` 后运行。也可以执行：

```sh
gh workflow run release.yml --ref main
```

该运行会先执行安全扫描，然后打包并作为本次 Actions 的附件上传：

- macOS（Apple 芯片 / ARM64）`.dmg`：**ad-hoc 临时签名**，用于试装验证，不读取 Apple 凭据。
- Windows x64：未签名的 NSIS 安装程序 `*-setup.exe`。
- Linux x64：`.AppImage` 与 `.deb`。

手动运行不会创建或更新 GitHub Release，也不会读取任何 Apple Secrets。普通分支 push、PR、无效标签和已删除标签都不会进入发布路径。

## 正式发版（版本标签）

1. 确认 `package.json`、`src-tauri/Cargo.toml`、`src-tauri/tauri.conf.json`、`src-tauri/Cargo.lock` 中的版本一致，并已通过常规 CI。
2. 创建并推送版本标签（本指南不自动创建标签）：

```sh
TAG=v0.0.1              # 预发布版示例：TAG=v0.0.1-beta.1
git tag "$TAG"
git push origin "$TAG"
```

标签必须是非删除的 `vX.Y.Z` 或 `vX.Y.Z-预发布` 格式。推送后工作流会：

1. 运行安全扫描（Gitleaks 必须通过，OSV / Semgrep / zizmor 为建议项）。
2. 构建三端安装包；macOS 使用 `HZ49BJQD92` 团队的 **Developer ID Application** 证书签名应用与 DMG。
3. 校验 app 与 DMG 的签名、团队与 `arm64` 架构，提交 Apple 公证并等待 `Accepted`，随后 `stapler` 贴票并验证，最后执行 Gatekeeper 检查。
4. 仅当上述步骤全部成功后，才把四个附件（DMG、NSIS exe、AppImage、deb）发布为 GitHub Release。`vX.Y.Z` 标为 latest，带预发布后缀的标为 Pre-release。

已有公开 Release 不会覆盖已有附件；重跑只补充缺失附件，并会验证其中已有的 macOS DMG 确为已签名、已公证的 ARM64 产物，否则直接失败。

已有草稿 Release 不会被删除，也不会改动其标题与说明（包括空草稿可直接发布）。草稿里若已有附件，只有能证明它们全部是本次四个已验证产物的子集、且逐件 SHA-256 与本次产物一致时，才会仅补传缺失附件；若混入其它旧附件或摘要不一致，工作流会安全失败并给出人工处理指引。正式发布前还会再次确认目标仍为草稿，且其中恰好只有本次四个已验证文件、逐件 SHA-256 一致，防止旧资产混入。

## 配置 macOS 发布 Secrets

签名主体与 RoamDir 相同：`Developer ID Application: Chengdu Yudouzi Network Technology Co., Ltd (HZ49BJQD92)`。如果本机钥匙串已有该团队的 **Developer ID Application** 证书及对应私钥，可直接复用并重新导出带密码的 `.p12`，无需新建证书。

在 GitHub 仓库 **Settings → Secrets and variables → Actions → Repository secrets**（[打开 Actions Secrets 设置页](https://github.com/yusnower/Nookmoor/settings/secrets/actions)）添加以下四项（名称须完全一致）：

| Secret | 内容 |
| --- | --- |
| `APPLE_CERTIFICATE` | 含 Developer ID Application 证书与私钥的 `.p12` 文件的 Base64 内容。可在 macOS 钥匙串访问中导出后执行 `base64 -i nookmoor-developer-id.p12 \| pbcopy` 复制。 |
| `APPLE_CERTIFICATE_PASSWORD` | 导出 `.p12` 时设置的密码。 |
| `APPLE_ID` | 有权代表团队提交公证的 Apple 账号邮箱。 |
| `APPLE_PASSWORD` | 该 Apple 账号生成的 **App 专用密码**（需 Apple 账号已开启双重认证），不是 Apple ID 登录密码。生成入口：<https://account.apple.com> → 登录与安全 → App 专用密码。 |

安全提醒：

- 不要把 `.p12`、Base64、密码或 App 专用密码提交到仓库、Issue、PR、日志，或粘贴给机器人/第三方。
- 不要把 Apple Secrets 配成仓库变量（Variables），只放在 Actions Secrets。
- 正式标签发布缺少任一凭据时会明确失败并阻止发布，不会降级为 ad-hoc 或未公证构建。
- 手动 `workflow_dispatch` 与 Windows/Linux 构建步骤不注入 Apple Secrets；只有正式标签路径的 macOS 签名/公证步骤会读取对应 Secrets。

## 产物与限制

- macOS 仅提供 Apple Silicon（ARM64）DMG；当前不提供 Intel 或通用二进制版本。
- Windows 安装包与 Linux 包未签名。
- 版本说明可放在 `docs/releases/<tag>.md`；没有该文件时 Release 自动生成说明。
- 发布后如校验发现已有公开 macOS 附件异常，工作流会失败并保留现有 Release，不会自动覆盖，需要人工检查处理。
