# Folia-rust-android 项目约束覆盖

仅在 SKILL.md 所述 Folia 标识匹配时加载。本文是快照；执行前重读仓库根 `AGENTS.md` 与 `docs/cross-platform.md`，原文更新时以原文为准。

## 1. Rust 代码硬禁令

工作区根 `Cargo.toml` 已配置：

```toml
[workspace.lints.rust]
unsafe_code = "forbid"

[workspace.lints.clippy]
unwrap_used = "deny"
expect_used = "deny"
panic = "deny"
dbg_macro = "deny"
print_stdout = "deny"
print_stderr = "deny"
```

执行要求：

- Rust 中禁止 `unwrap` / `expect` / `panic` / `dbg!` / `println!` / `eprintln!` 和 `unsafe`；也禁止 `todo!` / `unimplemented!` / `unreachable!` 等变相 panic 或未完成占位进入交付代码。
- **测试代码同样受限**（CI 对 `--all-targets` 跑 clippy）。测试里处理 `Result` 用 `?`（测试返回 `Result<(), Error>`）或显式断言分支，不用 `unwrap()`。
- 日志使用项目已有的 `tracing`，不用标准输出宏。
- 所有 Rust 错误通过 `Result` 和项目错误类型处理；不要用 `let _ = ...` 静默丢弃必须处理的错误。
- edition 2024，工具链锁定 Rust `1.100.1`（`rust-toolchain.toml` / CI），`rustfmt.toml` 最大行宽 120。使用稳定 1.100.1 可用特性，不引入需要更高版本或 nightly 的语法。

## 2. 架构与跨平台边界

- 业务逻辑只放 `crates/`（协议、解析、队列、歌词处理、数据库、设置存储）。Kotlin 只写 UI、Compose 状态与 Android 系统交互，不在 Kotlin 沉淀业务规则。
- `crates/folia-bridge` 的 UniFFI 导出接口（函数、record、enum、callback、object）绝不暴露 Android 类型（`Context`、`Surface`、`Bitmap` 等）；只用平台无关类型，路径以 `String` 传入。
- JNI/NDK 代码放在 `#[cfg(target_os = "android")]` 模块（如 `folia-bridge/src/android.rs`、`monet.rs`）；`jni`、`ndk`、`ndk-context` 依赖只声明在 `Cargo.toml` 的 `[target.'cfg(target_os = "android")'.dependencies]` 下。
- 共享 crate 至少必须能面向桌面 Linux 构建。给共享 crate 新增第三方依赖前检查其 Linux 可用性和系统库要求。
- 共享渲染只依赖 wgpu 与窗口句柄/原始输入，不引用 Android `TextureView` / `View` / Skia `Canvas`。
- 音频平台输出分流：Android 在 `folia-player` 的 `android_output.rs`，桌面使用 `cpal`；播放、解码、重采样、队列和状态机保持平台无关。媒体会话、锁屏、通知、权限、音频焦点、蓝牙耳机事件由原生壳经桥接同步。
- `crates/keyring` 与 `crates/cryoglyph` 是既有本地 `[patch.crates-io]` 替换：不得删除，也不得新增其他单平台全局 patch。
- `crates/folia-i18n`：只编辑 `locales/en.toml` 和 `locales/zh-CN.toml`；`zh-TW` 由构建时自动生成，绝不手改。

## 3. 生成代码、原生代码与着色器

- UniFFI Kotlin 绑定由 Gradle 通过 `cargo run --locked -p folia-bindgen -- generate ...` 生成，包名 `com.qlzhj03.folia.bridge`；**不要手改生成的绑定**。
- Gradle 构建会执行 `cargo ndk -t <abi> --platform 26 build --locked -p folia-bridge --lib`，并复制 strip 后的 `.so` 进 APK（Cargo 原始输出保留未 strip 供 UniFFI 读元数据，不要改 `strip = false` 配置）。Cargo 使用 `--locked`；只有有意更新依赖时才更新 `Cargo.lock`。
- `app/src/main/java/com/lab/hv` 与 `com/lab/xui` 是随应用编译的 SalamPlayer Java 辅助代码（歌词/文字/贝塞尔），改动保持与 Kotlin 调用兼容。
- 着色器有两条管线，修改前先确认目标：
  - `crates/folia-render/shaders/**/*.wgsl`：编译期由 Rust `include_str!` 内嵌进 wgpu/Rust 管线。
  - `app/src/main/assets/shaders/*`：Kotlin 渲染器单独加载的 Android GLSL。
- `crates/folia-player` 包含原生 C++（`native/`）与 `UPSTREAM.md`：改动 C++ 或相关上游同步逻辑前阅读 `UPSTREAM.md`，遵循其补丁记录约定。

## 4. 验证命令与适用条件

宿主机基础检查（在仓库根目录运行，与 CI 一致）：

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
```

注意：Debian/Ubuntu 需要系统包 `pkg-config` 和 `libasound2-dev`；若缺失导致 `alsa-sys` 等构建失败，如实报告系统依赖缺失，不要改成放宽 lint 或跳过工作区包来伪造通过。

改动 `folia-bridge`、UniFFI 导出或 Android JNI 代码时，追加 Android bridge clippy（需 Rust 1.100.1 Android std、cargo-ndk 4.1.2、NDK `30.0.16248370`、libclang 可用）：

```bash
cargo ndk -t arm64-v8a --platform 26 clippy -p folia-bridge -- -D warnings
```

若所选 NDK 未自带 libclang，需设置 `LIBCLANG_PATH` 或配置 `rust.libclang`。环境无 Android 工具链时只报告宿主检查结果，并明确 Android bridge 检查未运行。

需要验证 APK 集成（UniFFI 绑定生成、打包、JNI 链接）时运行（JDK 25、SDK `37.2`，`local.properties` 配 `sdk.dir` 或设置 `ANDROID_HOME`）：

```bash
./gradlew assembleRelease -Pfolia.abi=arm64-v8a  # 真机 release（arm64-v8a）
./gradlew assembleDebug -Pfolia.abi=x86_64      # Waydroid x86_64 debug（或 ./tools/dev-waydroid.sh 一键连接安装）
```

仅支持 `arm64-v8a` 与 `x86_64`。`assembleRelease` 必须配置完整 release 签名（`RELEASE_*`），缺配置时 `verifyReleaseSigning` 直接失败，绝不回退 debug 签名。版本覆盖参数：`-Pfolia.versionName=... -Pfolia.versionCode=...`。

改动 crate 局部逻辑时，补充运行对应测试，例如：

```bash
cargo test -p <crate-name>
```

### 宿主机纯 Kotlin / 运动回归脚本（非 Cargo）

这些脚本从 Gradle 缓存的 Kotlin 编译器 jar 编译纯 Kotlin 测试，并通过 `tools/motion_native.py` 用 `rustc` 构建小型 `folia-spatial` cdylib，不依赖 Android 运行时，但需要 Java（PATH 或 `JAVA_HOME`）以及已生成的 Gradle 缓存。在仓库根目录运行：

```bash
python3 tools/check-collection-motion.py
python3 tools/check-corner-motion.py
python3 tools/check-cover-mipmaps.py
python3 tools/check-music-bar-motion.py
```

只在与改动相关的脚本范围内运行；若缺少 Gradle 缓存或 Java，说明未运行的原因。

## 5. 本仓库 Review 特别检查清单

- diff 中是否出现 `.unwrap(`、`.expect(`、`panic!`、`unsafe`、`println!`、`eprintln!`、`dbg!`（含 `#[cfg(test)]` 代码），或用局部 `#[allow]` 绕过。
- 新依赖是否放错 `[dependencies]` 而未加 Android target 条件；是否引入桌面 Linux 无法编译的依赖；是否动了禁止的 `[patch.crates-io]` 或 `Cargo.lock` 与 `--locked` 约定。
- UniFFI 导出签名或生成绑定是否出现平台类型或手改痕迹；桥接路径是否用字符串传递。
- 是否误改 `zh-TW.toml`、误改 `app/src/main/assets/shaders` 却以为在改 Rust wgpu 管线（或反之）。
- 业务规则是否被写进 Kotlin/Compose 层，而不是 `crates/`。
