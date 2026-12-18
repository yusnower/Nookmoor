# 拉取请求

## 变更内容

<!-- 简要描述本次变更；如关联 Issue，可填写 Closes #123。 -->

## 变更原因

<!-- 说明要解决的问题或重构目的。 -->

## 变更类型

- [ ] 缺陷修复
- [ ] 新功能
- [ ] 重构
- [ ] 文档或工具
- [ ] 性能优化

## 测试

<!-- 描述验证方式。CI 运行版本一致性、pnpm typecheck、pnpm test、pnpm build 和 cargo test --locked --lib；真实 ACP 冒烟测试（real_*）默认忽略，不在 CI 中运行。 -->

- [ ] 新增或更新前端测试（`pnpm test`）
- [ ] 新增或更新 Rust 测试（在 `src-tauri/` 下运行 `cargo test --locked --lib`）
- [ ] 如改动 ACP 进程、权限、取消、并发或模型配置，已同步 `src/lib/mock/` 与 `src-tauri/src/acp.rs` 两侧行为
- [ ] 手动验证平台：<!-- macOS / Windows / Linux -->
- [ ] 界面变更附有截图

## 检查项

- [ ] 相关 README / AGENTS.md 文档已同步更新
- [ ] 新增依赖已说明原因
- [ ] 未提交凭据、API Key、Token、私人路径、项目数据或机器专属配置
- [ ] 未修改 ACP 权限流或路径校验而缺少对应测试 / 安全说明

## 审查备注

<!-- 需要审查者重点关注的内容，尤其是 ACP 权限、路径边界与凭证处理。 -->
