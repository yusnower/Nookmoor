# 发布指南

发布工作流为 `.github/workflows/release.yml`，沿用安全扫描、固定 SHA 的 Actions 与最小权限。

## 手动试包（ad-hoc 签名，不发布）

在 GitHub 仓库进入 **Actions → Release builds → Run workflow**，分支选择 `main` 后运行。也可以执行：

```sh
gh workflow run release.yml --ref main
```

该运行会先执行安全扫描，然后在 Apple 芯片（ARM64）macOS 上构建、校验 ad-hoc 签名的 `.dmg`，并作为本次 Actions 的附件 `installer-macOS-arm64` 上传。手动运行不会读取 Apple Secrets，也不会创建或更新 GitHub Release。

## 正式发版（版本标签）

1. 确认 `nsh.json` 中的 `version` 与 `build` 已递增，并已通过常规 CI。
2. 创建并推送版本标签（本指南不自动创建标签）：

```sh
TAG=v0.1.0              # 预发布版示例：TAG=v0.1.0-beta.1
git tag "$TAG"
git push origin "$TAG"
```

标签必须是非删除的 `vX.Y.Z` 或 `vX.Y.Z-预发布` 格式。推送后工作流会：

1. 运行安全扫描（Gitleaks 必须通过，OSV / Semgrep / zizmor 为建议项）。
2. 构建 Apple 芯片（ARM64）应用与 DMG，使用 `HZ49BJQD92` 团队的 **Developer ID Application** 证书启用 Hardened Runtime 签名应用、`nookmoor-mcp` 辅助程序和 DMG。
3. 校验应用、辅助程序与 DMG 的签名、团队与 `arm64` 架构，提交 Apple 公证并等待 `Accepted`，随后 `stapler` 贴票并验证，最后执行 Gatekeeper 检查。
4. 仅当上述步骤全部成功后，才创建/更新 GitHub Release 并发布 DMG。已有公开 Release 不会被覆盖；已有草稿只有在附件与本次已验证产物逐字节一致时才会继续发布，否则明确失败并提示人工处理。

版本说明可放在 `docs/releases/<tag>.md`；没有该文件时 Release 自动生成说明。

## macOS 签名凭据

签名主体为 `Developer ID Application: Chengdu Yudouzi Network Technology Co., Ltd (HZ49BJQD92)`。如果本机钥匙串已有该团队的 **Developer ID Application** 证书及对应私钥，可直接复用并重新导出带密码的 `.p12`，无需新建证书。可在钥匙串访问中选中该证书与私钥导出，再执行 `base64 -i nookmoor-developer-id.p12 | pbcopy` 复制内容。

在 GitHub 仓库 **Settings → Secrets and variables → Actions → Repository secrets** 添加以下四项（名称须完全一致）：

| Secret | 内容 |
| --- | --- |
| `APPLE_CERTIFICATE` | 含 Developer ID Application 证书与私钥的 `.p12` 文件的 Base64 内容。 |
| `APPLE_CERTIFICATE_PASSWORD` | 导出 `.p12` 时设置的密码。 |
| `APPLE_ID` | 有权代表团队提交公证的 Apple 账号邮箱。 |
| `APPLE_PASSWORD` | 该 Apple 账号生成的 **App 专用密码**（需 Apple 账号已开启双重认证），不是 Apple ID 登录密码。生成入口：<https://account.apple.com> → 登录与安全 → App 专用密码。 |

工作流仅在正式标签发布路径中读取这四项 Secrets；手动试包不读取 Apple 凭据。缺少任一凭据时会明确失败并阻止发布，不会降级为 ad-hoc 或未公证构建。

安全提醒：

- 不要把 `.p12`、Base64、密码或 App 专用密码提交到仓库、Issue、PR、日志，或粘贴给机器人/第三方。
- 不要把 Apple Secrets 配成仓库变量（Variables），只放在 Actions Secrets。
- `.nsh/`、`target/`、`.tools/`、导出的证书与私钥不得提交。

## 本机签名打包

`./scripts/bundle-macos.sh` 默认使用 ad-hoc 签名。若钥匙串已有 Developer ID Application 身份，可复用本机证书直接产出已签名 DMG：

```sh
MACOS_SIGNING_IDENTITY="Developer ID Application: Chengdu Yudouzi Network Technology Co., Ltd (HZ49BJQD92)" \
  ./scripts/bundle-macos.sh
```

再提供 `APPLE_ID` 与 `APPLE_PASSWORD` 即可自动提交公证、贴票并验证；`MACOS_REQUIRE_NOTARIZATION=1` 强制要求公证。输出位于 `.nsh/out/`：

- `Nookmoor.app`
- `Nookmoor_<version>_aarch64.dmg`（`MACOS_ARCH=arm64` 时；默认使用当前机器架构）

## 产物与限制

- 当前 macOS 发布产物仅提供 Apple Silicon（ARM64）DMG；不提供 Intel 或通用二进制版本。
- 应用内含独立的 `nookmoor-mcp` 辅助程序，与主程序使用同一 Developer ID Application 身份签名。
- 其他平台打包在 macOS 版本验收后扩展。
