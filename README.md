# Folia-rust-android

> Rust 核心库 + Android 壳应用，把 Folia 的歌词与音乐体验带到 Android。

## 徽章

[![License](https://img.shields.io/badge/license-AGPL--3.0-c2410c)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-1.100.1-b7410e?logo=rust)](rust-toolchain.toml)
[![Android](https://img.shields.io/badge/Android-8.0%2B-3ddc84?logo=android)](gradle/libs.versions.toml)
[![CI](https://github.com/qlzhj03/Folia-rust-android/actions/workflows/ci.yml/badge.svg)](https://github.com/qlzhj03/Folia-rust-android/actions/workflows/ci.yml)
[![Build](https://github.com/qlzhj03/Folia-rust-android/actions/workflows/build.yml/badge.svg)](https://github.com/qlzhj03/Folia-rust-android/actions/workflows/build.yml)
[![Release](https://img.shields.io/github/v/release/qlzhj03/Folia-rust-android)](https://github.com/qlzhj03/Folia-rust-android/releases)

## 项目简介

Folia-rust-android 是 [Folia](https://github.com/chthollyphile/folia) 的 Android 原生移植，采用 **Rust 核心 + UniFFI/JNI 桥接 + Kotlin/Compose 外壳**。

- **Rust 核心**：本地扫描与 SQLite 资料库、歌词解析、播放与音频输出、在线平台、设置存储、i18n、wgpu 渲染与空间墙、更新校验与诊断。
- **Android 壳**：Jetpack Compose 页面、Media3 媒体会话与通知栏、后台播放、权限、应用内安装更新、Android GLSL 渲染接入。
- **核心特性**：本地/在线播放（网易云、酷狗、QQ 音乐、波点）、3D 封面墙、莫奈歌词页、逐字歌词、多语言、签名更新。

## 架构概览

```mermaid
flowchart LR
    App["Android 壳（app/）"] --> Bridge["桥接层（folia-bridge：UniFFI + JNI）"]
    Bridge --> Core["Rust 核心（crates/）"]
    Core --> App
```

**架构约定（硬性约束）**：

- 业务逻辑只写在 `crates/`；Kotlin 只负责 UI、Compose 状态与 Android 系统交互。
- UniFFI 接口不得出现 Android 类型（`Context`、`Surface`、`Bitmap` 等），路径以字符串传入。
- `jni` / `ndk` / `ndk-context` 依赖及代码必须用 `target_os = "android"` 条件隔离；共享 crate 至少可面向桌面 Linux 构建。
- 共享渲染只依赖 wgpu 与窗口句柄，不引用 Android 控件或 Skia `Canvas`。
- 音频输出按 target 分流（Android 用 AAudio，桌面用 `cpal`），播放状态机平台无关。
- 新增依赖需检查跨平台性；除现有 `keyring`、`cryoglyph` 本地补丁外，不新增单平台全局 `[patch]`。
- 后台播放与系统集成由原生壳通过 UniFFI 方法与回调调用核心。

**调用流程**：启动时调用 `FoliaBridge.initialize(files_dir, cache_dir)` → UI 通过 UniFFI 发起扫描/搜索/播放/更新并读取 `*Snapshot` → 渲染页通过 JNI 传入 Surface、尺寸与输入事件，由 Rust 执行 wgpu 渲染。

## 目录结构

| 目录 | 职责 |
|---|---|
| `app/` | Android 壳：Kotlin/Compose 页面、Media3、音频、资源与 Java 辅助代码 |
| `crates/folia-bridge/` | UniFFI 导出层与 Android JNI 层 |
| `crates/folia-bindgen/` | 宿主机 Kotlin 绑定生成器 |
| `crates/folia-core/`、`folia-store/`、`folia-i18n/` | 公共类型、设置持久化、多语言文案 |
| `crates/folia-library/`、`folia-lyrics/` | 本地资料库、歌词解析与排版 |
| `crates/folia-omni/` | 在线平台门面与 provider |
| `crates/folia-player/` | 解码、重采样、分析、音频输出（cpal / AAudio） |
| `crates/folia-render/`、`folia-spatial/`、`folia-visualizer/` | wgpu 渲染、空间墙与歌词动画样式 |
| `crates/cryoglyph/`、`keyring/`、`salam-lyricchain/` | 本地 patch 与原生歌词动画内核 |
| `tools/` | Waydroid 调试脚本、宿主机运动回归、发布清单工具 |
| `.github/workflows/` | CI 与发布工作流 |

## 环境要求

| 项 | 要求 |
|---|---|
| Rust | 1.100.1，含 `aarch64-linux-android` / `x86_64-linux-android` target |
| Android SDK / NDK | Platform 37.2、Build-Tools 37.0.0、NDK 30.0.16248370 |
| JDK / Gradle | JDK 25、Gradle 9.9.3、AGP 9.5.3、Kotlin 2.5.0 |
| cargo-ndk | 4.1.2 |
| 其他 | 宿主机需 `pkg-config`、`libasound2-dev`；可选 `sccache` |
| 系统范围 | minSdk 26（Android 8.0），targetSdk 37 / compileSdk 37.2 |
| 支持 ABI | 仅 64 位：`arm64-v8a`（默认）、`x86_64` |

## 快速开始

```bash
# 1. 克隆并建分支
git clone https://github.com/qlzhj03/Folia-rust-android.git && cd Folia-rust-android
git checkout -b feat/my-change

# 2. 初始化依赖：安装工具链，复制模板并填写 sdk.dir（及 release 签名）
cp local.properties.example local.properties
sudo apt-get install -y pkg-config libasound2-dev   # 仅宿主机 clippy/测试需要

# 3. 宿主机检查 Rust 核心
cargo clippy --workspace --all-targets -- -D warnings

# 4. 构建 Android 壳（Gradle 自动编译 Rust 并生成绑定）
./gradlew assembleDebug
./gradlew assembleRelease -Pfolia.abi=arm64-v8a     # 真机 release，需完整签名
./gradlew assembleDebug -Pfolia.abi=x86_64         # Waydroid / x86_64 模拟器

# 5. 安装运行
adb install -r app/build/outputs/apk/debug/app-debug.apk
./tools/dev-waydroid.sh --launch                    # 仅安装到 Waydroid
```

```kotlin
// 6. 最小示例：启动时初始化一次，生成的绑定勿手改
val bridge = FoliaBridge.initialize(filesDir.absolutePath, cacheDir.absolutePath)
val version = bridge.version()
val title = bridge.text("zh-CN", "app.name")
bridge.startScan()
val scan = bridge.scanSnapshot()
```

## 构建说明

```bash
# Rust 交叉编译（Gradle 自动执行；release 加 --release）
cargo ndk -t arm64-v8a --platform 26 build --locked -p folia-bridge --lib

# 产物：target/<target>/<profile>/libfolia_bridge.so（未 strip，供 UniFFI 读元数据）
# Gradle 复制并 strip 到 app/build/rustJni/<variant>/<abi>/，再生成 Kotlin 绑定并打包

# ABI 优先级：-Pfolia.abi > local.properties 的 folia.abi > 默认 arm64-v8a
./gradlew assembleRelease -Pfolia.abi=arm64-v8a

# Release 必须配置完整签名，缺失直接失败，不回退 debug 签名
# RELEASE_STORE_FILE / RELEASE_STORE_PASSWORD / RELEASE_KEY_ALIAS / RELEASE_KEY_PASSWORD

# 一键调试脚本（x86_64 Linux + Waydroid）
./tools/dev-waydroid.sh [--launch] [--logcat]
```

## JNI / FFI 接口说明

```kotlin
// UniFFI：业务与状态（包名 com.qlzhj03.folia.bridge），异步接口用 begin_* + *Snapshot 轮询
val bridge = FoliaBridge.initialize(filesDir, cacheDir)
bridge.startScanWith(scanAll = true, minDurationSecs = 0, magicScan = false)
val snapshot = bridge.scanSnapshot()                  // 扫描进度
val status = bridge.status()                          // 播放状态
bridge.beginUpdateCheck(UpdateSource.Official, UpdateChannel.Stable, "0.1.5", "arm64-v8a", "zh-CN")
```

```rust
// JNI：仅 Android 专属层（#[cfg(target_os = "android")]），处理 Context / Surface / 输入
// AndroidContext_nativeInit、MonetView_attach / drawFrame / detach / pointer
// 跨 FFI 参数按值复制；FoliaBridge 可跨线程共享；attach / detach 必须成对调用
// 错误统一走 BridgeError（InvalidDirectory / Library / Playback / Online 等），由 UniFFI 映射
```

## 配置项

| 名称 | 位置 | 说明 / 默认值 |
|---|---|---|
| `sdk.dir` | `local.properties` | Android SDK 路径；回退 `ANDROID_HOME` / `ANDROID_SDK_ROOT` |
| `folia.abi` | Gradle 属性 / `local.properties` | `arm64-v8a`（默认）或 `x86_64` |
| `folia.versionName` / `folia.versionCode` | `-P` 属性 | 覆盖版本；默认取 `folia-release` 并推导 |
| `rust.cargo` / `rust.path` / `rust.libclang` / `rust.sccache` | `local.properties` | Cargo、PATH、libclang、sccache 覆盖；自动探测 |
| `RELEASE_*` 四项 | 属性 / 环境变量 / `local.properties` | Release 签名；缺失时 release 构建失败 |
| `FOLIA_LOG` | 环境变量 | Rust 日志过滤规则 |
| `FOLIA_UPDATE_URL` / `FOLIA_OFFICIAL_UPDATE_URL` | 环境变量 | 覆盖更新清单地址（仅 HTTPS） |

依赖与 SDK/NDK 版本集中在 `gradle/libs.versions.toml`。更新源默认正式版 `releases/latest/download/latest.json`、内测版 `releases/download/limo/latest.json`，附 `.sig` 做 Ed25519 验签并校验 APK SHA-256 与大小。

## 功能说明

- 本地多目录扫描、SQLite 资料库、标签/封面/歌词读取与重命名；队列、循环、音量、低频增强与低功耗音频。
- 在线平台（网易云、酷狗、QQ 音乐、波点）登录、搜索、首页、歌单/专辑、每日推荐与电台。
- LRC/TTML/VTT 解析、逐字歌词、莫奈歌词页、3D 封面墙、多语言与深色主题。
- Media3 通知栏/锁屏控制、后台播放、应用内签名更新、诊断日志与崩溃记录。

权限：`INTERNET`、`ACCESS_NETWORK_STATE`、`MODIFY_AUDIO_SETTINGS`、`FOREGROUND_SERVICE`、`FOREGROUND_SERVICE_MEDIA_PLAYBACK`、`POST_NOTIFICATIONS`、`MANAGE_EXTERNAL_STORAGE`（≤ API 29 用 `READ_EXTERNAL_STORAGE`）、`WAKE_LOCK`、`REQUEST_INSTALL_PACKAGES`。

## 开发与调试

```bash
# Rust 日志：FOLIA_LOG=debug；日志写入诊断目录并可在应用内导出
FOLIA_LOG=debug ./gradlew assembleDebug

# Logcat / Waydroid
adb logcat --pid=$(adb shell pidof -s com.qlzhj03.folia)
./tools/dev-waydroid.sh --launch --logcat

# 检查 JNI 符号与 APK 内 .so
nm -D target/aarch64-linux-android/debug/libfolia_bridge.so | grep Java_
unzip -l app/build/outputs/apk/debug/app-debug.apk | grep libfolia_bridge
```

常见问题：SDK 路径缺失配置 `sdk.dir` / `ANDROID_HOME`；宿主机缺 ALSA 安装 `libasound2-dev`；找不到 NDK/libclang 检查 NDK 版本或设置 `LIBCLANG_PATH`；Waydroid 必须用 `x86_64` 原生包，无 IP 检查 UFW 是否放行 `waydroid0`。

## 测试

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
python3 tools/check-collection-motion.py   # 其余 check-*.py 同理，需 Gradle 缓存
```

Android 桥接 clippy 同 CI（需 NDK 与 `LIBCLANG_PATH`）：`cargo ndk -t arm64-v8a --platform 26 clippy -p folia-bridge -- -D warnings`。暂无 Android 仪器测试。

## 打包与发布

```bash
./gradlew assembleRelease -Pfolia.abi=arm64-v8a  # app/build/outputs/apk/release/app-release.apk
```

版本来自根目录 `folia-release`（单行 `A.B.C`）。`release: vA.B.C` 提交到 `main` 且同步修改 `folia-release` 时触发 Realeco 正式版草稿 Release；每日定时或手动触发 Limo 预发布。发布需配置签名与 `FOLIA_UPDATE_SIGNING_KEY` Secrets，并上传 `latest.json` / `latest.json.sig`。

## CI/CD

- `ci.yml`：push `main`/`test-*` 与 PR 运行 `cargo fmt --check`、宿主机 clippy 与 arm64 桥接 clippy。
- `build.yml`：push `main`、每日定时与手动触发，阶段为 `validate-release` → `build`（`arm64-v8a` / `x86_64` 矩阵）→ `publish`。
- 产物以 Actions Artifact 归档并记录大小/SHA-256，Publish 阶段上传 GitHub Release。

## 常见问题 FAQ

- **Release 签名缺失？** 必须配置完整四项签名，禁止回退 debug 签名。
- **ABI 报错？** 仅支持 `arm64-v8a` / `x86_64`，真机用前者，Waydroid 用后者。
- **JNI 找不到符号？** 检查 ABI、`.so` 是否打入 APK，以及 `Java_*` 符号是否存在。
- **更新验签失败？** 确认 HTTPS、`.sig` 存在且签名私钥与内置公钥配对。

## 贡献指南

开分支提 PR，不直接推 `main`。Rust 禁止 `unwrap` / `expect` / `panic` / `dbg!` / `println!` / `eprintln!` 与 `unsafe`；业务逻辑放 `crates/`，不手改生成的 UniFFI 绑定。详见 [AGENTS.md](AGENTS.md)。

## 路线图

- **已完成**：核心播放/资料库/歌词/在线平台、UniFFI/JNI 桥接、Compose 页面与后台播放、3D 封面墙与莫奈歌词页、多语言、签名更新与诊断日志。
- **计划中**：无间隙播放、均衡器/音效接线、多源歌词与校正、本地歌单/收藏 UI、更多可视化与场景、在线写操作、自动化测试。

## License

AGPL-3.0-only，详见 [LICENSE](LICENSE)。

## 致谢 / 联系方式

- 参考项目：[Folia](https://github.com/chthollyphile/folia)（chthollyphile）。
- 协议参考：[NeteaseCloudMusicApi Enhanced](https://github.com/qlzhj03/api-enhanced)、[KuGouMusicApi](https://github.com/MakcRe/KuGouMusicApi)、[qq-music-api](https://github.com/yakult-green-tea/qq-music-api)、[bodian-music-api](https://github.com/Mintcolour/bodian-music-api)。
- 仓库与反馈：[qlzhj03/Folia-rust-android](https://github.com/qlzhj03/Folia-rust-android) / [Issues](https://github.com/qlzhj03/Folia-rust-android/issues)。
