# Folia-rust-android

**把墙上的歌词，装进口袋。**

Folia-rust-android 是 Folia 的手机原生实现：页面按竖屏与单手操作重新设计，业务与渲染核心在 `crates/` 中独立维护，由 Kotlin / Jetpack Compose 与原生渲染接入。

[![License: AGPL-3.0](https://img.shields.io/badge/license-AGPL--3.0-c2410c)](LICENSE)
[![Rust 1.100.1](https://img.shields.io/badge/rust-1.100.1-b7410e?logo=rust)](rust-toolchain.toml)
[![Android 8.0+](https://img.shields.io/badge/Android-8.0%2B-3ddc84?logo=android)](app/build.gradle.kts)

## 功能

- 本地音乐扫描、资料库、播放队列与均衡器 / 音效
- 后台播放、通知栏与 Media3 媒体会话
- 3D 封面墙首页（歌单 / 电台 / 探索 / 专辑 / 本地 / 搜索）
- 莫奈歌词页：wgpu 海报、封面与频谱，原生逐字歌词与弹簧滚动
- 在线平台：网易云、酷狗、QQ 音乐、波点
- 应用内签名远程更新（Ed25519 + SHA-256，更新源可配置）
- 多语言：简体中文、繁體中文、English
- 其余歌词样式的安卓页面入口（开发中）

## 技术栈

| 层 | 选型 |
|---|---|
| 页面 | Kotlin 2.5 + Jetpack Compose |
| 桥接 | UniFFI 0.33.0（业务与歌词数据）、JNI（上下文、Surface、逐帧渲染、输入和动画内核） |
| 歌词渲染 | TextureView + wgpu 27 / iced 子 crate / WGSL，原生 Canvas / Skia 文字 |
| 核心 | Rust 1.100.1 |
| 构建 | Gradle 9.9.3 + AGP 9.5.3，JDK 25，cargo-ndk 4.1.2，NDK 30.0.16248370 |
| 系统版本 | minSdk 26（Android 8.0）/ targetSdk 37 / compileSdk 37.2，仅支持 64 位 `arm64-v8a` / `x86_64` |

## 文档

- [跨平台开发硬性规定](docs/cross-platform.md)

## 构建

准备 JDK 25、Rust 1.100.1（含目标 Android 架构 stdlib）、cargo-ndk 4.1.2，以及 Android SDK 37.2、build-tools 37.0.0、NDK 30.0.16248370。

参考[配置模板](local.properties.example)填写 `local.properties` 中的 SDK 路径和签名信息；Android Studio 的 Gradle JDK 选择 25。

### ABI 选择

仅支持 64 位 ABI：`arm64-v8a`（真机，默认）和 `x86_64`（Waydroid / x86_64 模拟器）。支持以下优先级指定（从高到低）：

1. 命令行：`-Pfolia.abi=arm64-v8a` 或 `-Pfolia.abi=x86_64`
2. `local.properties` 中的 `folia.abi=...`（适合在 x86_64 电脑上固定写 `x86_64`，打真机包时用 `-Pfolia.abi=arm64-v8a` 覆盖）
3. 都未指定时默认 `arm64-v8a`

`rust-toolchain.toml` 已声明这两个 Android target，rustup 会自动补齐对应的 std。

### Release 签名（不回退 debug 签名）

`assembleRelease` 必须配置完整签名，缺失时会在 Rust 编译前直接报错，避免混入 debug 签名导致覆盖安装失败、Android Keystore 数据丢失或应用内更新签名校验失败。可本地生成一个长期保存的测试/发布 keystore：

```bash
mkdir -p key
keytool -genkeypair -v -keystore key/folia-rust.jks -alias folia-rust -keyalg RSA -keysize 4096 -validity 10000
```

然后在 `local.properties` 填入 `RELEASE_STORE_FILE=key/folia-rust.jks`、`RELEASE_STORE_PASSWORD`、`RELEASE_KEY_ALIAS`、`RELEASE_KEY_PASSWORD`。CI 发布通过 Secrets（`ANDROID_KEYSTORE_BASE64` 及三个密码变量）注入，缺失时构建直接失败。

### 发布与更新通道

参照 [Folia 桌面版](https://github.com/chthollyphile/folia) 的发布方式，版本单一来源于根目录 `folia-release`（单行 `A.B.C`），由 `.github/workflows/build.yml` 分阶段校验、构建、发布：

| 通道 | 面向对象 | 触发方式 | Release 形态 |
| --- | --- | --- | --- |
| Realeco | 正式版 | `main` 上提交信息为 `release: vA.B.C` 且同时修改 `folia-release` 为 `A.B.C` | 草稿 Release，维护者在 GitHub 手动公开 |
| Limo | Nightly 预发布 | 每日定时或手动运行 Build（channel 选 `prerelease`） | 滚动 `limo` 预发布，包含两个 ABI 的 APK |

- 自动正式版触发时，`folia-release` 必须是纯 `A.B.C`，并与完整提交信息 `release: vA.B.C` 严格一致；工作流会校验版本高于已公开的正式版，构建两个 ABI 后创建草稿 Release。
- 手动运行 Build 可指定 `version` 与 `channel`：正式版仍执行版本校验并创建草稿；预发布按 `A.B.C-beta.N` 或 `A.B.C-rc.N` 生成 `v<版本>` 并直接发布预发布，或用于从任意分支构建验证包。
- 发布说明由 `.github/release-draft-template.md` / `.github/release-candidate-template.md` 生成；APK 文件名形如 `folia-<版本>-android-arm64.apk` 与 `folia-<版本>-android-x86_64.apk`。
- 发布构建仍要求配置签名 Secrets（`ANDROID_KEYSTORE_BASE64`、`RELEASE_STORE_PASSWORD`、`RELEASE_KEY_ALIAS`、`RELEASE_KEY_PASSWORD`），缺配置直接失败。

### 应用内更新与签名清单

应用内「检查更新」默认从本项目 GitHub Releases 读取签名清单：

| 频道 | 默认清单地址 | 说明 |
| --- | --- | --- |
| 正式版（Stable） | `https://github.com/qlzhj03/Folia-rust-android/releases/latest/download/latest.json` | 指向最新已公开的正式 Release；草稿需手动公开后才会被 `latest` 命中 |
| 内测版（Beta） | `https://github.com/qlzhj03/Folia-rust-android/releases/download/limo/latest.json` | 指向滚动更新的 `limo` 预发布 |

更新源 `OFFICIAL` 与 `GITHUB` 默认都使用上表地址。需要自建更新源时，可设置环境变量覆盖（运行时优先，其次编译期；仅接受 HTTPS）：

```bash
# 构建时注入自定义清单地址（Gradle 调用 cargo 时会继承环境变量）
FOLIA_UPDATE_URL=https://updates.example.com/latest.json ./gradlew assembleRelease -Pfolia.abi=arm64-v8a
# 只覆盖 OFFICIAL 更新源
FOLIA_OFFICIAL_UPDATE_URL=https://updates.example.com/official/latest.json ./gradlew assembleRelease -Pfolia.abi=arm64-v8a
```

自定义服务需同时提供清单 `latest.json` 与签名 `latest.json.sig`：签名是对**清单原始字节**的标准 Base64 Ed25519 签名（64 字节），由 `crates/folia-bridge/src/updater.rs` 中的 `PUBLIC_KEY` 校验。清单格式如下，两个 ABI 的 APK URL、SHA-256、大小及 `version` / `published_at` / `notes` 均包含在签名保护范围内：

```json
{
  "version": "0.1.3",
  "published_at": "2026-01-01T00:00:00Z",
  "notes": { "zh-CN": "更新说明", "en": "Release notes" },
  "targets": {
    "android-arm64": {
      "url": "https://github.com/qlzhj03/Folia-rust-android/releases/download/v0.1.3/folia-0.1.3-android-arm64.apk",
      "sha256": "<64 位小写十六进制>",
      "size": 12345678
    },
    "android-x86_64": {
      "url": "https://github.com/qlzhj03/Folia-rust-android/releases/download/v0.1.3/folia-0.1.3-android-x86_64.apk",
      "sha256": "<64 位小写十六进制>",
      "size": 12345678
    }
  }
}
```

发布工作流会在 `publish` 阶段生成 `latest.json` 并用仓库 Secret `FOLIA_UPDATE_SIGNING_KEY` 签名产出 `latest.json.sig`，与 APK 一并上传到 Release。该 Secret 必须与 `updater.rs` 的 `PUBLIC_KEY` 配对，缺失或与公钥不匹配时工作流会直接失败并给出明确错误，不会上传未签名清单或跳过验签。私钥只保存在 GitHub Secrets 中，不要提交进仓库。

如需轮换更新签名密钥，可用 Node 生成新的 Ed25519 密钥对，把私钥（PKCS#8 DER 的 Base64）设为 `FOLIA_UPDATE_SIGNING_KEY`，并把公钥原始 32 字节写入 `updater.rs` 的 `PUBLIC_KEY`（同时更新 `tools/shared/signUpdateManifest.cjs` 中的期望公钥）：

```bash
node -e '
const c = require("crypto");
const { publicKey, privateKey } = c.generateKeyPairSync("ed25519");
console.log("FOLIA_UPDATE_SIGNING_KEY=" + privateKey.export({ format: "der", type: "pkcs8" }).toString("base64"));
const spki = publicKey.export({ format: "der", type: "spki" });
console.log("PUBLIC_KEY=" + spki.subarray(-32).toString("hex"));
'
```

### 日常开发：Waydroid x86_64 debug（Arch Linux）

推荐日常开发在 Waydroid 中跑原生 `x86_64` debug 包（不要让 Waydroid 通过转译跑 arm64 包），发布前再用 arm64 release 包上真机验收：

```bash
# 1. 宿主机快速预检（纯 Rust 逻辑改动优先跑这个）
cargo test -p folia-bridge
cargo clippy --workspace --all-targets -- -D warnings

# 2. 自动连接 Waydroid、编译 x86_64 debug 并只安装到 Waydroid（不影响已连接的真机）
./tools/dev-waydroid.sh

# 安装后启动应用，或同时跟随 logcat
./tools/dev-waydroid.sh --launch
./tools/dev-waydroid.sh --launch --logcat
```

脚本优先使用 Waydroid 1.6+ 自带的 `waydroid adb connect`，失败时回退扫描 `waydroid0` 桥接网段并 `adb connect <ip>:5555`，再通过 `adb -s <serial> install -r` 精准安装。

若 `waydroid status` 长期显示 `IP address: UNKNOWN` 或容器内能发 DHCP 却拿不到地址，先检查宿主机防火墙：若启用了 **UFW**，其默认 `INPUT`/`FORWARD` DROP 会拦截 `waydroid0` 的 DHCP（67 端口）与转发上网流量（`waydroid-net` 的 nftables accept 无法覆盖 UFW 链）。执行以下持久化放行规则即可：

```bash
sudo ufw allow in on waydroid0
sudo ufw route allow from 192.168.240.0/24
sudo ufw route allow to 192.168.240.0/24
```

若 `adb connect` 提示未授权（`unauthorized`）且容器内未弹出授权框，可将宿主机 `~/.android/adbkey.pub` 追加到容器 `/data/misc/adb/adb_keys`（权限 `0660`、属主 `1000:2000`）。

### 真机 Release 验收

真机验收应使用与发布一致的 `arm64-v8a` release 包（含 LTO、R8、资源压缩与 `panic = "abort"`），重点验证 Waydroid 无法覆盖的部分：

- 音频 HAL、后台播放与 Doze 限制、音频焦点、蓝牙延迟与 MediaSession 锁屏控制
- 真机 GPU 驱动渲染（wgpu / Vulkan / GLES）、高刷屏帧率、刘海屏 insets 与软键盘
- 与发布版一致的签名覆盖安装及应用内更新

```bash
./gradlew assembleRelease -Pfolia.abi=arm64-v8a
```

Windows 使用 `.\gradlew.bat assembleRelease`；普通调试构建将任务改为 `assembleDebug`。

## 致谢

- **[Folia](https://github.com/chthollyphile/folia-major)**，作者 chthollyphile。参考项目，界面与交互灵感来源。
- 各平台协议的参考实现：[NeteaseCloudMusicApi Enhanced](https://github.com/qlzhj03/api-enhanced)、[KuGouMusicApi](https://github.com/MakcRe/KuGouMusicApi)、[qq-music-api](https://github.com/yakult-green-tea/qq-music-api)、[bodian-music-api](https://github.com/Mintcolour/bodian-music-api)。
