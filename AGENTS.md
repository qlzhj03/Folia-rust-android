# AGENTS.md

Folia 的 Android 移植：Kotlin/Compose 界面 + Android Media3 外壳，业务逻辑与渲染核心在 Rust `crates/` 中。改动架构前先读 `docs/cross-platform.md`，其中的规定是硬性约束。

## 硬性约束

- **Rust 中禁止 `unwrap`/`expect`/`panic`/`dbg!`/`println!`/`eprintln!` 和 `unsafe`。** 工作区 lint 已拒绝这些用法（见 `Cargo.toml`），CI 会对所有 target 以 `-D warnings` 运行 clippy。请使用真正的错误处理。
- 业务逻辑放在 `crates/`，不要写进 Kotlin。`crates/folia-bridge` 中的 UniFFI 接口绝不能暴露 Android 类型（`Context`、`Surface`、`Bitmap` 等）；路径以字符串形式传入。
- JNI/NDK 依赖和代码必须用 `target_os = "android"` 条件隔离（见 `docs/cross-platform.md`）。共享 crate 至少要能面向桌面 Linux 构建。
- `crates/keyring` 和 `crates/cryoglyph` 是本地 `[patch.crates-io]` 替换（分别用于 Android 密钥库支持和字形渲染补丁）。不要删除它们，也不要新增其他单平台全局 patch。
- `crates/folia-i18n`：`zh-TW` 在构建时由 `locales/zh-CN.toml` 自动生成；只编辑 `locales/en.toml` 和 `locales/zh-CN.toml`。

## 构建与 CI 命令

- 宿主机 lint/检查（与 CI 一致）：
  ```bash
  cargo fmt --all --check
  cargo clippy --workspace --all-targets -- -D warnings
  ```
  在 Debian/Ubuntu 上需先安装 `pkg-config libasound2-dev`。
- ABI 仅支持 64 位 `arm64-v8a` 和 `x86_64`（不支持 `armeabi-v7a` / `x86`）。优先级：`-Pfolia.abi=...` > `local.properties` 的 `folia.abi` > 默认 `arm64-v8a`。
- Android release APK：`./gradlew assembleRelease`（打真机包可显式加 `-Pfolia.abi=arm64-v8a`）。需要 JDK 25、Rust 1.100.1（含 Android stdlib）、cargo-ndk 4.1.2、NDK 30.0.16248370、SDK 37.2，以及在 `local.properties` 中配置 `sdk.dir` 或设置 `ANDROID_HOME`。
- Waydroid 日常调试（x86_64 Linux）：运行 `./tools/dev-waydroid.sh`（自动连接 adb、编译 x86_64 debug 并仅安装到 Waydroid；`--launch` 启动、`--logcat` 跟日志）。容器无 IP 时提示重启 Waydroid 会话，不要改用 arm64 包走转译。
- Gradle 构建会自动执行：
  1. 运行 `cargo ndk -t <abi> --platform 26 build --locked -p folia-bridge --lib`（release/debug 与构建类型对应），
  2. 将 `libfolia_bridge.so` 复制并 strip 后放入 APK（Cargo 输出保持未 strip，供 UniFFI 读取元数据），
  3. 运行 `cargo run --locked -p folia-bindgen -- generate ...`，生成包名为 `com.qlzhj03.folia.bridge` 的 Kotlin 绑定。
  不要手改生成的绑定。构建使用 `--locked`；如需更新依赖请有意更新 `Cargo.lock`。
- Release 签名从 Gradle 属性、环境变量或 `local.properties` 读取 `RELEASE_STORE_FILE`、`RELEASE_STORE_PASSWORD`、`RELEASE_KEY_ALIAS`、`RELEASE_KEY_PASSWORD`（兼容小写 `storeFile` 等）；**禁止回退 debug 签名**，缺配置时 `verifyReleaseSigning` 会在 Rust release 编译前报错。CI `build.yml` 要求 `ANDROID_KEYSTORE_BASE64` 和签名密码 Secrets 齐全。版本覆盖：`-Pfolia.versionName=... -Pfolia.versionCode=...`。
- 如果所选 NDK 未自带 libclang，需要设置 `LIBCLANG_PATH` 或 `rust.libclang`。
- Android bridge clippy（CI 命令，在仓库根目录运行）：
  ```bash
  cargo ndk -t arm64-v8a --platform 26 clippy -p folia-bridge -- -D warnings
  ```

## 发布与 Git 规范

发布流程参照上游 Folia 的通道模式，实现见 `.github/workflows/build.yml`、`.github/release-draft-template.md`、`.github/release-candidate-template.md` 和 `tools/shared/foliaReleaseMetadata.cjs`：

- 版本单一来源：根目录 `folia-release` 单行为 `A.B.C`；`app/build.gradle.kts` 直接读取它推导默认 `versionName` 与 `versionCode`，不要在多处硬编码版本。
- **正式版提交规范（硬性）**：在 `main` 上发布正式版时，提交信息必须**完整且严格**为 `release: vA.B.C`，并在同一提交中把 `folia-release` 改为 `A.B.C`。`build.yml` 会校验两者一致且版本高于已公开正式版；通过后构建两个 ABI 并创建草稿 Release，由维护者在 GitHub 手动公开。不要用其他提交信息修改 `folia-release`，也不要用普通发布提交代替此约定。
- 预发布（Limo）：每日定时或手动运行 Build（`channel=prerelease`，`version` 形如 `A.B.C-beta.N`），更新滚动预发布 Release；不需要发版提交，也无需预先手动打 tag（工作流建 Release 时会创建对应 tag）。
- 产物命名：`folia-android-<架构>-<版本号>.apk`（架构为 `arm64` 或 `x86_64`）。修改命名或版本推导规则时，需同步更新发布模板、README 与 `tools/shared/foliaReleaseMetadata.cjs`。

## 仓库结构与注意事项

- `crates/`：工作区成员为 `crates/*`，edition 2024，工具链锁定 1.100.1（`rustfmt.toml` 最大行宽 120）。
  - `folia-bridge`：UniFFI 导出层与 Android JNI 层（`src/android.rs`、`src/monet.rs`）；`folia-bindgen` 是 Gradle 调用的、仅在宿主机运行的 UniFFI 生成器。
- `app/src/main/java/com/lab/hv` 和 `com/lab/xui` 是随应用一起编译的 SalamPlayer Java 辅助代码（歌词/文字/贝塞尔相关）；保持与 Kotlin 源码兼容。
- 着色器：`crates/folia-render/shaders/**/*.wgsl` 在 Rust 编译期通过 `include_str!` 内嵌进 `crates/folia-render`；`app/src/main/assets/shaders/*` 是 Kotlin 渲染器单独加载的 Android GLSL。修改前确认改的是哪条管线。
- `crates/folia-player` 含原生 C++（`native/`）和 `UPSTREAM.md`；Android 输出在 `android_output.rs`，桌面端使用 `cpal`。
- `tools/` 下的宿主机回归脚本会用**Gradle 缓存中的 Kotlin 编译器 jar** 编译纯 Kotlin 运动测试，并通过 `tools/motion_native.py` 用 `rustc` 构建一个小的 `folia-spatial` cdylib，因此需在 Gradle 缓存生成后从仓库根目录运行：`python3 tools/check-collection-motion.py`（还有 `check-corner-motion.py`、`check-cover-mipmaps.py`、`check-music-bar-motion.py`）。这些脚本需要 PATH 或 `JAVA_HOME` 中有 Java，且不依赖 Android 运行时。
