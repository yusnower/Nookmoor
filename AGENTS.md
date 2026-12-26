# Nookmoor Native Shell 开发约定

本仓库是纯 Rust + Native Shell 应用。完整架构与验收契约见 `docs/ARCHITECTURE.md`，视觉和动效契约见 `DESIGN.md`。

- NSH 使用项目内 `./scripts/nsh.sh`，版本固定 v0.11.0；Rust 使用 1.100.1。不要混用不同版本的 `nsh-*` crate，不要无故 `cargo update`。
- 组件主体只执行一次；动态值必须放在 Signal、Memo 或闭包绑定中。需要变化的内容使用 `when`、`dynamic`、`each` 或 `list`，不要把一次性 `.child(...)` 当响应式区域。路由、tab 和弹层宿主的 `dynamic` 只订阅对应状态；页面构建期读取 `AppData` 要用 `untracked` 隔离，数据绑定在页面内部自行响应，避免保存操作重置整个页面。
- 查 `.nsh/types`、已解析 crate 源码或 NSH v0.11.0 文档后再使用 API。不要从 React、GPUI 或其他框架猜方法名。
- `crates/core` 不依赖 UI。共享状态写操作集中在 store；功能代码不得直接做 ACP/存储 IO。Core 异步任务通过 `AppStore::spawn_root` 挂到应用根 owner，不能依附输入框或弹窗生命周期；页面内部状态回调需检查 owner 是否仍存活。
- 先在 `src/ui` 建立语义组件，再组合页面。颜色只走主题 token；图标使用统一 SVG；长集合使用虚拟化列表；弹层使用语义组件。
- 测试使用临时 `NOOKMOOR_DATA_DIR`、合成项目与 ACP fixture，禁止自动读写真实 BOT 数据、个人项目或已登录 Agent。
- 新交互必须覆盖键盘、焦点、IME、禁用、加载、错误和取消路径；新增页面同步更新 `DESIGN.md` 的 motion inventory。
- 修改后运行 `cargo fmt --all -- --check`、`cargo clippy --locked --workspace --all-targets -- -D warnings`、`cargo test --locked --workspace`、`./scripts/nsh.sh check`、`./scripts/nsh.sh build` 和 `./scripts/nsh.sh test`。
- `.nsh/`、`target/`、`.tools/`、截图、应用数据、签名材料与凭据不得提交。
- 并行开发按 feature 目录划分所有权。`src/lib.rs`、`src/shell.rs`、`src/state`、`src/ui`、根 manifest 和共享测试由主集成方统一修改；功能代理只修改各自 feature 目录，不覆盖他人工作。
- 完整验收前不得覆盖 `code/bot`。覆盖阶段必须保留可恢复路径，并复跑完整验证。
