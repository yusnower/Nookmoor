# Nookmoor Native Shell

Nookmoor 的纯 Rust Native Shell 全量重构。界面使用 AppKit 和 NSH 原生组件，ACP、任务状态机、持久化与内置 MCP 位于独立的 `nookmoor-core`，不经过 WebView、React 或 QuickJS。

## 环境

- macOS 14+ 与 Xcode Command Line Tools
- Rust 1.100.1（由 `rust-toolchain.toml` 固定）
- NSH CLI 0.11.0（安装在项目 `.tools/`，不影响系统配置）

首次准备：

```sh
./scripts/bootstrap-nsh.sh
```

## 检查与测试

完整验证入口：

```sh
./scripts/verify.sh
# 同时执行 AppKit 输入、真实 ACP、原生窗口与截图测试
NOOKMOOR_VISUAL=1 ./scripts/verify.sh
```

也可以分步运行：

```sh
./scripts/nsh.sh check
./scripts/nsh.sh build
./scripts/nsh.sh test

cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
./scripts/mcp-smoke.sh
```

## 运行

```sh
./scripts/nsh.sh run --target macos
# 或直接启动自定义原生宿主
cargo run
```

AppKit 亮暗截图测试：

```sh
./scripts/nsh.sh test tests/App.visual.test.tsx --target macos --headless
```

构建并校验本地 macOS 应用与 DMG：

```sh
./scripts/bundle-macos.sh
```

默认生成 ad-hoc 签名的 `.nsh/out/Nookmoor.app` 和 `.nsh/out/Nookmoor_<版本>_aarch64.dmg`，其中包含独立的 `nookmoor-mcp` 辅助程序。

使用钥匙串中的 Developer ID Application 身份签名：

```sh
MACOS_SIGNING_IDENTITY="Developer ID Application: Chengdu Yudouzi Network Technology Co., Ltd (HZ49BJQD92)" \
  ./scripts/bundle-macos.sh
```

若同时提供 `APPLE_ID` 与 `APPLE_PASSWORD`（App 专用密码），脚本会在签名后提交 Apple 公证、贴票并执行 Gatekeeper 校验；`MACOS_REQUIRE_NOTARIZATION=1` 可强制要求公证，缺少凭据时直接失败。正式发布流程与仓库 Secrets 见 `docs/RELEASING.md`。

默认数据目录为 `~/Library/Application Support/dev.nookmoor.desktop`，与原 BOT 一致，覆盖后继续读取现有 Bots、任务、聊天和模型配置。开发测试应设置独立的 `NOOKMOOR_DATA_DIR`；自动化测试使用临时目录和合成 ACP fixture。

架构见 `docs/ARCHITECTURE.md`，视觉与动效约定见 `DESIGN.md`。
