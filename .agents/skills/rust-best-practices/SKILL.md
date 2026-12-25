---
name: rust-best-practices
description: Write, review, and lint Rust using official Rust guidance and project rules. Use for Rust coding, diffs, API design, rustc or Clippy errors, unsafe, and Cargo changes. Do not use for non-Rust code.
---

# Rust Best Practices

依据 Rust 官方文档与工具链规则编写、审查和检查 Rust 代码，并让仓库自身规则覆盖通用建议。

## 优先级

始终按以下顺序裁决冲突：

1. 用户当前明确指令。
2. 仓库现行规则与配置：`AGENTS.md`、`CONTRIBUTING*`、`.cargo/config.toml`、`rust-toolchain.toml`、根及各 crate 的 `Cargo.toml`（`[lints]`、`[workspace.lints]`、`[patch]`、`rust-version`）、CI 工作流。
3. 已检测到的项目专属覆盖（见下文）。
4. 本 Skill 的通用官方基线。

不要把“官方允许”当成放宽项目硬约束的理由。例如：其他 Rust 项目常在测试中 `unwrap()`，但若仓库禁止 `unwrap_used`，测试代码同样禁止。不得用 `#[allow]`、`todo!`、`unimplemented!` 或宏间接调用绕过仓库禁令；局部 lint 豁免确有必要时，缩小到最小表达式并写明理由。

## 工作流程

### 1. 识别项目规则与目标矩阵

修改或审查前先读：

- 根 `Cargo.toml`、`rust-toolchain.toml`（若存在）、仓库 `AGENTS.md` / `CONTRIBUTING*` 和相关设计文档。
- 涉及 crate 的 `Cargo.toml`，确认依赖是否已有、是否声明了 features、`default-features` 与 target 条件依赖。
- CI 中实际运行的 fmt、clippy、test 命令；优先复用 CI 参数，不自行改成更窄或更宽松的检查。

确认目标平台：桌面 Linux/macOS/Windows、Android、iOS、WASM 或嵌入式。不要给共享 crate 无差别加入只在单一平台可用的依赖、全局 feature 或全局 `[patch]`。

### 2. 应用项目专属覆盖

若当前仓库同时满足以下条件，则它是 Folia Android 工作区：

- 根目录存在 `crates/folia-bridge/Cargo.toml`；
- 根 `Cargo.toml` 包含 `folia-render`；
- `AGENTS.md` 提及 Folia。

满足时读取 [references/folia-rust-android.md](references/folia-rust-android.md) 并执行其中规则；若它与当前 `AGENTS.md` 不一致，以当前 `AGENTS.md` 和 `docs/cross-platform.md` 原文为准。不满足时不得把 Folia 禁令或构建命令套到其他 Rust 项目。

### 3. 编写或修改代码

- 遵循周边代码的模块边界、错误类型、日志设施（如 `tracing`）与依赖选择；不要为一次改动新造抽象或引入新依赖。
- 错误处理：优先传播并附上下文，使用结构化错误类型；只在真正可恢复或边界已处理的场景匹配错误，不静默吞错，不用空默认值掩盖失败。
- 公共 API：新增或改动导出项时，对照 Rust API Guidelines 检查命名、转换 trait、返回类型、feature 语义和 SemVer 影响；保持 feature 可叠加（additive）。
- 平台与 FFI：依赖和代码按 `cfg(target_os = ...)` 或项目既有边界隔离；FFI/UniFFI 签名使用跨平台类型。
- 异步与并发：不跨 `.await` 持有非 async 锁守卫；确认 future 的 `Send` 要求与取消安全；避免无界 channel、忙轮询和无同步的共享可变状态。
- `unsafe`：仓库禁止时完全不写。仓库允许时，把不安全操作缩到最小块，每次写清楚 `SAFETY:` 不变量，并核对生命周期、别名、对齐、初始化与 panic/取消路径。
- 性能：先保证正确性和可读性，再依据测量优化；避免循环内不必要的分配、`clone` 和阻塞 I/O，但不要做无证据的微优化。

按需查阅 [references/official-guidelines.md](references/official-guidelines.md) 获取官方资料入口和各领域检查点；不必每次把全文载入上下文。

### 4. 运行 fmt、Clippy 与测试

在本 Skill 目录下运行脚本（将 `<skill-dir>` 替换为本 `SKILL.md` 所在目录）：

```bash
bash <skill-dir>/scripts/check-rust.sh
```

脚本默认执行 `cargo fmt --all --check` 与 `cargo clippy --workspace --all-targets -- -D warnings`。常用方式：

```bash
# 自动格式化并运行 clippy --fix 后再复查
bash <skill-dir>/scripts/check-rust.sh --fix

# 按 CI 使用 --locked，只检查指定包，并附加 cargo clippy 参数
bash <skill-dir>/scripts/check-rust.sh --locked -p my-crate -- --features extra

# 追加额外 clippy lint 参数
CLIPPY_LINTS="-W clippy::pedantic" bash <skill-dir>/scripts/check-rust.sh
```

若系统缺少 Rust 组件或 CI 声明的系统库（如 ALSA 开发包），明确报告未执行的检查与环境原因，绝不声称已通过。Android NDK 检查与宿主检查分开报告。

Clippy/rustc 报错修复原则：

- 先理解 lint 语义，再做最小且保持行为的修复；不要机械地 `unwrap_or_default()`、`clone()` 或 `Box::leak()` 消警告。
- 对 `unwrap_used` 等禁令，用真实 `Result` 传播或分支处理；不要改写成另一个会 panic 的调用（如 `expect`、索引越界、`unwrap_unchecked`）来敷衍规则。
- 对借用、生命周期和 `Send` 问题，调整所有权与作用域结构，而不是加无意义 `'static` 或 `Arc<Mutex<_>>`。
- 改动后运行与影响面匹配的测试；有现成测试就复用，bug 修复补能复现问题的回归测试。

### 5. 代码审查输出格式

审查 Rust diff 或 PR 时，先报缺陷，后报建议；每条给出文件与行号、触发条件、后果和具体修法，并标明依据（项目规则 / rustc / Clippy / 官方指南条目）：

1. **阻塞问题**：未定义行为、数据竞争、内存/资源泄漏、死锁、取消安全错误、跨平台构建破坏、FFI 类型不安全、绕过项目硬约束、明显逻辑回归。
2. **重要问题**：错误被吞、边界条件错误、API/SemVer 破坏、公共 API 不符合项目契约、缺关键回归测试。
3. **次要建议**：可读性、可维护性、非热点路径的冗余分配；不要罗列 `rustfmt` 已处理的纯风格偏好。

没有发现阻塞问题时直接说明“未发现阻塞性问题”，再列出已运行的检查及未覆盖项。引用规范时使用官方链接，不编造文档条目编号。
