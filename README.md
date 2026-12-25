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
| 系统版本 | minSdk 26（Android 8.0）/ targetSdk 37 / compileSdk 37.2，支持 `arm64-v8a` / `armeabi-v7a` / `x86_64` / `x86` |

## 文档

- [跨平台开发硬性规定](docs/cross-platform.md)

## 构建

准备 JDK 25、Rust 1.100.1（含目标 Android 架构 stdlib）、cargo-ndk 4.1.2，以及 Android SDK 37.2、build-tools 37.0.0、NDK 30.0.16248370。

参考[配置模板](local.properties.example)填写 `local.properties` 中的 SDK 路径和签名信息；Android Studio 的 Gradle JDK 选择 25。

在仓库根目录编译 release APK（默认 `arm64-v8a`，可用 `-Pfolia.abi=<abi>` 指定其他架构）：

```bash
./gradlew assembleRelease
```

Windows 使用 `.\gradlew.bat assembleRelease`；调试构建将任务改为 `assembleDebug`。

## 致谢

- **[Folia](https://github.com/chthollyphile/folia-major)**，作者 chthollyphile。参考项目，界面与交互灵感来源。
- 各平台协议的参考实现：[NeteaseCloudMusicApi Enhanced](https://github.com/qlzhj03/api-enhanced)、[KuGouMusicApi](https://github.com/MakcRe/KuGouMusicApi)、[qq-music-api](https://github.com/yakult-green-tea/qq-music-api)、[bodian-music-api](https://github.com/Mintcolour/bodian-music-api)。
