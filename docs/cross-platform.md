# 跨平台开发硬性规定

当前技术栈固定为：**Rust 核心 + UniFFI 0.33 桥接 + Android Jetpack Compose / wgpu**。为保证后续可扩展桌面端与 iOS，开发时必须遵守以下规定：

1. **业务逻辑只进 `crates/`**
   协议、解析、队列、歌词处理、数据库、设置存储一律写在 Rust crate 中。Kotlin 只写 UI、Compose 状态与 Android 系统交互，不在 Kotlin 里沉淀业务规则。

2. **UniFFI 接口禁止出现 Android 类型**
   导出函数、record、enum、回调参数与返回值只能是平台无关类型（基础类型、`String`、字节、record/enum/object）。不得暴露 `Context`、`Surface`、`Bitmap` 等 Android 类；目录路径用字符串由原生层传入。

3. **JNI / NDK 只放在 Android 专属层**
   `jni`、`ndk`、`ndk-context` 依赖只声明在 `[target.'cfg(target_os = "android")'.dependencies]` 下；代码只放在 `#[cfg(target_os = "android")]` 模块内（如 `folia-bridge` 的 `android.rs`、JNI 渲染入口）。

4. **共享渲染只依赖 wgpu 与句柄，不依赖 Android 控件**
   共享渲染模块不得引用 `TextureView` / `View` / Skia `Canvas`。渲染入口接收窗口句柄/Surface 或原始尺寸与输入事件；文字排版与绘制优先走 Rust 内 `wgpu` 管线，新增效果不要绑定到 Android 原生 `Canvas` 文字。

5. **音频输出按 target 分流，状态机平台无关**
   播放、解码、重采样、队列逻辑放在平台无关模块；设备输出通过现有 `output` 分流（Android 用 `android_output.rs`，非 Android 用 `cpal`）。音频焦点、蓝牙、耳机事件、后台保活通过桥接接口由原生层通知核心。

6. **新增 crate 或第三方依赖时检查跨平台性**
   写入共享 crate 的依赖必须支持桌面（至少 Linux）目标；仅限 Android 的原生库必须加 target 条件编译；除现有 `keyring` 兼容壳外，不再新增仅在单一平台可用的全局 `[patch]` 覆盖。

7. **后台播放与系统集成通过桥接回调同步**
   媒体会话（Android Media3 / 未来桌面媒体键 / iOS NowPlaying）、锁屏控制、更新安装、通知与权限请求全部留在原生壳，通过 UniFFI 方法与回调调用核心。
