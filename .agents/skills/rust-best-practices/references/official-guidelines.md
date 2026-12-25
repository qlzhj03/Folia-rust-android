# Rust 官方最佳实践参考索引

仅在需要对应主题时阅读。仓库规则与 CI 配置优先于这里的通用建议。

## 官方权威来源

| 主题 | 官方来源 | 适用场景 |
| --- | --- | --- |
| 语言与核心语义 | [The Rust Book](https://doc.rust-lang.org/book/) | 所有权、借用、生命周期、Trait、错误处理、并发、闭包 |
| 公共 API 设计 | [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/) | 命名、类型转换、泛型、Trait、future/serde、可预测性、灵活性 |
| 代码格式 | [Rust Style Guide](https://doc.rust-lang.org/style-guide/) | 排版约定；优先交给 `rustfmt` 执行 |
| Lint 规则 | [Clippy 文档与 lint 索引](https://rust-lang.github.io/rust-clippy/) | correctness、suspicious、style、complexity、perf、pedantic、restriction |
| 构建与依赖 | [The Cargo Book](https://doc.rust-lang.org/cargo/) | manifest、features、resolver、profiles、build scripts、发布与 SemVer |
| 标准库 API | [std 文档](https://doc.rust-lang.org/std/) | 标准库类型、方法契约、稳定性与平台差异 |
| unsafe 与底层不变量 | [The Rustonomicon](https://doc.rust-lang.org/nomicon/) | 仅用于仓库允许 `unsafe` 的场景：别名、生命周期、Drop、FFI |
| 编译器诊断 | [rustc 错误码索引](https://doc.rust-lang.org/error_codes/error-index.html) | 解释 rustc 错误码及推荐修复方向 |
| 版本与兼容性 | [SemVer 兼容性指南](https://doc.rust-lang.org/cargo/reference/semver.html) | 依赖升级、公开 API 破坏性判断、feature 与依赖版本选择 |

补充：以上均为 Rust 官方文档或官方 lint 指南。本 Skill 是这些资料的执行流程化整理，并非 Rust Team 发布的官方软件包。

## API Guidelines 高频检查点

- **命名**：遵循 Rust 命名惯例与惯用词（`new`/`default`/`with_*`、`as_*` 零成本借用转换、`to_*` 产生新值、`into_*` 消费 self）；类型/方法名避免无信息的前后缀重复。
- **转换与构造**：惯用 `From`/`Into`、`AsRef`/`AsMut`、`Deref`（仅智能指针语义，避免把 Deref 当继承）；提供 `new` 的同时考虑 `Default`；builder 只在参数多且有可选组合时使用。
- **集合与迭代**：只读遍历优先 `&[T]`、`&str` 或迭代器而非强迫调用方分配 `Vec`/`String`；容器集合提供 `iter`/`iter_mut` 并保持 `IntoIterator` 语义一致。
- **类型可见性**：公开函数签名不能泄露私有类型（`private_interfaces`）；`#[non_exhaustive]` 会影响下游匹配，按是否计划扩展变体使用。
- **可预测性**：`HashMap`/`HashSet` 等有随机顺序的类型不要承诺顺序；浮点 `Eq`/`Ord` 与 NaN 语义遵循标准 trait 约定。
- **可互操作**：优先实现标准 trait（`Debug` 几乎总是需要；`Display` 与错误场景匹配；`Clone`/`Copy` 语义合理；`Send`/`Sync` 由字段自然决定）；错误类型实现 `std::error::Error` + `Display` 或项目采用的等价方案。
- **错误与 panic 边界**：库代码区分可恢复错误（`Result`）与程序不变量破坏；是否允许 panic 由项目规则决定，遵守项目禁令。

## Cargo、features 与 SemVer

- **依赖最小化**：使用工作区已有依赖前先查 `[workspace.dependencies]`；不要为一个简单函数引入大型 crate。库 crate 评估 `default-features = false` 以减小默认依赖树。
- **feature 可叠加**：Cargo feature 不应互斥（避免 `foo` 与 `bar` 同时启用导致编译失败）；启用 feature 只增加能力，不改变已有功能语义。
- **依赖位置正确**：仅测试使用的库放 `[dev-dependencies]`；仅特定 OS/架构使用的放 `[target.'cfg(...)'.dependencies]`，代码同步加 `#[cfg(...)]`。区分 `build-dependencies` 与普通依赖。
- **SemVer 与公开依赖**：公开 API 签名中暴露第三方类型会形成版本耦合；升级该依赖可能是破坏性变更。
- **锁定与可重复构建**：CI 或仓库脚本带 `--locked` 时保持使用；只有用户要求或确实需要变更依赖时才更新 `Cargo.lock`，并在交付说明中提及。
- **workspace lints**：遵循 crate 的 `[lints] workspace = true` 继承；不要为消警告删除继承或修改 workspace lint 级别。

## Clippy 与 rustc 诊断处理

- **先分类再动手**：区分 correctness（最高优先）、suspicious、perf、style/complexity 与 pedantic/restriction。项目 `-D warnings` 下所有触发的 warn lint 都必须处理。
- **常见机械修复陷阱**：
  - `needless_borrow` / `redundant_clone`：确认生命周期与后续使用后再删引用或 clone。
  - `too_many_arguments`：优先使用现有上下文/配置结构体；不为消 lint 新建语义含糊的元组。
  - `type_complexity`：有意义的类型别名比 `#[allow]` 更好。
  - `must_use_candidate` / `missing_errors_doc`（pedantic）：确认是否符合 crate 既有文档和契约风格，不盲目全 crate 开 pedantic 造成无关大改。
  - 错误分支改写：不要为了把 `match` 改成一行组合子而丢失错误上下文或改变提前返回行为。
- **错误类型与上下文**：项目已用 `thiserror` 则扩展对应错误枚举和 `#[from]`/`#[source]`；已用 `anyhow` 的应用边界用 `.context(...)`。不给纯库 crate 强加 `anyhow`，也不给简单二进制强加复杂错误枚举。
- **lint 豁免**：优先 `#[expect(lint_name, reason = "...")]`（工具链支持且触发稳定时）或精确到项/表达式的 `#[allow(lint_name)]` 并附原因；绝不 crate 级允许 correctness 或项目明确禁止的 lint。若项目显式 `deny` 某 lint，即使局部 `allow` 在编译器层面能覆盖 `deny`，也视为违反项目规则，不得使用。

## `unsafe`（仅限项目允许时）

- 项目配置 `unsafe_code = "forbid"` 或 AGENTS 禁止时，本节不适用——直接拒绝引入 `unsafe`。
- 每次 `unsafe` 块紧邻 `// SAFETY: ...`，写明：指针非空且对齐、内存已初始化、借用不冲突、生命周期覆盖、编码或整数转换等前置条件由谁保证。
- 封装成安全 API 时把不变量收敛到内部；公开 `unsafe fn` 必须有 `# Safety` 文档段落。
- FFI 边界检查空指针、长度、整数截断（`usize`/`i32` 转换）、C 字符串 NUL 终止与编码、回调线程；`extern "C"` 函数不允许 panic unwind 到 C 侧（避免 panic 或用 `catch_unwind`）。
- Miri（若环境支持）与针对性测试可辅助发现问题，但普通测试通过不能证明无 UB。

## 并发与异步

- `std::sync::MutexGuard`、parking_lot guard 默认不要跨 `.await`；先缩小同步块得到拥有的值再 await（除非项目明确使用支持跨 await 的异步锁且确认语义）。
- 审查取消安全：`.select!`、超时、任务 abort 发生时，已取出的队列元素、半写状态、已推进游标是否丢失。
- 阻塞 CPU/IO 不直接跑在异步 executor worker 上；按项目运行时选择阻塞任务机制（如 Tokio 的 `spawn_blocking`）。
- 锁顺序固定，避免持锁调用外部回调导致重入死锁；channel 优先有界或提供背压。
- 不假设 `Send`/`Sync`：跨线程传递类型编译器报错时，检查是否把 `Rc`、非线程安全句柄或线程局部对象带进了跨线程任务。

## 验证命令选择

通用起点（若与项目 CI 不一致，以 CI 为准）：

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

小改动可先用 `cargo check -p <crate>` 快速迭代，但交付前仍需完成项目要求的 clippy 与测试。跨平台项目必须验证改动涉及的目标平台；只在 Linux 上编译通过不等于 Android/iOS/WASM 没问题。
