<p align="left">
  <img src="assets/app-icon/hanacreate-1024.png" alt="HanaCreate 应用图标" width="256">
</p>

# HanaCreate

[English](README.md) | [ภาษาไทย](README.th.md) | [简体中文](README.zh-CN.md)

HanaCreate 是一款面向 Android 平板、Windows 和 Linux 的免费开源数字绘画应用，以 Android 平板为主要目标。当前应用运行衍生自 ProCraft 的 Rust 绘图引擎和 GPU 渲染器，Android 端使用 Kotlin 与 Jetpack Compose 界面，桌面端使用 egui 界面。新的 HanaCreate 自有文档、编辑、存储和渲染 crate 正在逐步替代旧引擎，并保留原有的绘画工作流。

本仓库保留了 ProCraft 的提交历史以记录来源。HanaCreate 作为独立产品开发，不会定期合并上游分支。有价值的上游改动会以单个提交或 pull request 引用的方式获取并审查，然后有选择地移植或重写。继承自上游的 crate 名称、Android 命名空间、二进制文件名和构建属性仍在迁移中。

## 项目状态

项目处于积极开发阶段。Android 应用已具备可用的绘画和编辑工具，但绘图和保存作品仍通过衍生自 ProCraft 的旧引擎完成。

新的 HanaCreate crate 已通过当前主机端测试。在 Android 端，原生 Standard Paint 会话与旧画布并行运行，接收已完成的笔划，并在应用切到后台或关闭作品时写入 `native.session.sqlite` 修订记录。在桌面端，应用已能通过桥接层保存和重新打开 `.hanacreate` 文件。分块 GPU 渲染器内核尚未连接到应用画布。跨平台验证和独立发布流程仍在推进中。

## 链接与发布说明

以下链接指向代码仓库、许可证文件和发布包。

- 源代码仓库：[xdecember/HanaCreate](https://github.com/xdecember/HanaCreate)
- 上游项目 ProCraft：[bearcraft-studios/procraft](https://github.com/bearcraft-studios/procraft)
- 开源许可证：[MIT](LICENSE-MIT) 或 [Apache-2.0](LICENSE-APACHE)，可任选其一
- 发布包下载：[HanaCreate Releases 页面](https://github.com/xdecember/HanaCreate/releases)

推送 `v*` Git 标签会触发 `.github/workflows/release.yml` 发布工作流。工作流需要 Android 发布签名密钥，构建各平台安装包，并在 GitHub 上创建附带 `SHA256SUMS.txt` 的草稿发布。维护者必须补充发布说明并公开该草稿，下载文件才会成为正式发布。单独运行工作流或创建本地标签不代表已发布版本。

在命名清理完成之前，发布文件名仍使用继承的 `procraft-` 前缀。

- Android 平板使用 `procraft-<version>-android-arm64.apk`。较旧的 32 位 ARM 平板使用 `procraft-<version>-android-legacy-armeabi-v7a.apk`。
- Windows x64 电脑使用 `.msi` 安装包或便携版 `.zip`。`windows-arm64` 包仅适用于 Snapdragon 笔记本等 ARM 电脑。
- Linux 提供面向 `x86_64` 和 `aarch64` 的 `.AppImage`、`.deb` 和 `.tar.gz`。Linux 上的视频与 PDF 处理依赖系统安装的 `ffmpeg` 和 `poppler-utils`。
- macOS 通用 `.dmg`、iPadOS 未签名 `.ipa`、Windows ARM 和 Linux ARM 构建任务取决于公开仓库设置、密钥以及 `RELEASE_MAC` 和 `RELEASE_IPAD` 变量。

## 当前可用功能

以下绘画、编辑和文件工作流目前由衍生自 ProCraft 的旧引擎提供。

- 支持压感的画笔笔划，以及画笔大小和不透明度控制。
- 画笔库、画笔组和 **Brush Studio**，支持防抖、流畅度、笔锋收尖、倾斜和动态参数。
- 图层、图层组、不透明度、可见性、Alpha 锁定、剪贴蒙版和图层蒙版。
- 绘图引擎和 GPU 渲染器中的混合模式。
- 取色器、调色板、颜色历史和吸管工具。
- 选区、变换、裁剪和绘图辅助线。
- 调整与滤镜，包括曲线、色彩平衡、模糊、锐化、泛光、噪点、液化和克隆。
- 文本、形状、渐变和参考图。
- 撤销与重做、图库叠放、作品导入和图像导出。
- PNG 与 JPEG 的导入导出、PSD 导入，以及 PDF、TIFF、GIF 和 MP4 导出。
- 可选的 `.procraft-plugin` 插件，可在 **Actions** 下的 **Plugins** 中导入。WGSL 滤镜显示在 **Adjustments** 中，沙盒 WebAssembly 模块用于扩展应用行为。所有插件默认关闭，需要手动开启。内置插件位于 `plugins/`，包括 `krita-brushes` 和 `vector-layers`。

## 演示

以下图片和视频来自上游 ProCraft（`docs/images/`），用于在 HanaCreate 迁移到自有引擎和品牌标识期间展示继承的界面。

<p align="center">
  <img src="docs/images/demo.webp" alt="来自 ProCraft 的绘画演示，展示选笔、取色、图层、形状和泛光效果" width="100%">
  <br>
  <sub><b>Dusk</b>，绘制于上游 ProCraft。完整视频位于 <a href="docs/images/demo.mp4">docs/images/demo.mp4</a>。</sub>
</p>

<p align="center">
  <img src="docs/images/canvas.jpg" alt="画布上的完成作品，顶部为工具栏，侧边为大小和不透明度滑块" width="100%">
  <br>
  <sub>画布界面将工具放在顶部栏，大小、不透明度、撤销和重做控件放在侧边栏。</sub>
</p>

<table>
<tr>
<td width="50%"><img src="docs/images/brushes.jpg" alt="画笔库面板，显示画笔组和笔划预览"><br><sub>画笔库，包含画笔组和笔划预览。</sub></td>
<td width="50%"><img src="docs/images/studio.jpg" alt="Brush Studio 面板，显示形状设置和试画板"><br><sub>Brush Studio，用于编辑笔划路径、防抖、收尖、形状、颗粒、渲染、湿混和颜色动态。</sub></td>
</tr>
<tr>
<td width="50%"><img src="docs/images/layers.jpg" alt="图层面板，显示七个图层的缩略图、混合模式和可见性开关"><br><sub>图层面板，包含缩略图、混合模式、可见性开关和背景色。</sub></td>
<td width="50%"><img src="docs/images/colour.jpg" alt="颜色面板，显示色相环、饱和度与明度圆盘以及调色板标签页"><br><sub>颜色面板，包含 Disc、Classic、Harmony、Value 和 Palettes 标签页。</sub></td>
</tr>
<tr>
<td width="50%"><img src="docs/images/adjust.jpg" alt="对天空图层实时应用色相、饱和度、明度调整"><br><sub>实时调整工具与独立参数滑块。</sub></td>
<td width="50%"><img src="docs/images/transform.jpg" alt="Warp 模式下的变换工具，在太阳图层上显示网格"><br><sub>变换模式包括 freeform、uniform、distort 和 warp。</sub></td>
</tr>
</table>

<p align="center">
  <img src="docs/images/actions.jpg" alt="Actions 面板的 Canvas 标签页，显示裁剪、辅助线、动画辅助、页面辅助和参考图开关" width="100%">
  <br>
  <sub>Actions 面板用于添加文件和文本、配置画布辅助线与辅助工具、导出作品、延时视频和应用偏好设置。</sub>
</p>

## 支持的画笔文件

你可以从文件管理器打开画笔文件，或在画笔库中点击 **+** 后选择 **Add from File** 导入。

| 文件类型 | HanaCreate 的读取方式 | 插件引擎支持 |
|---|---|---|
| `.brush`、`.brushset`、`.brushlibrary` | 直接读取文件，保留所有设置，并可在 **Brush Studio** 中编辑。 | 不需要。 |
| `.abr`（Photoshop） | 将笔尖、纹理和动态参数转换为 HanaCreate 画笔模型。 | 暂无。 |
| `.gbr`、`.gih`、`.vbr`（GIMP） | 将笔尖、管道图像和参数生成画笔转换为 HanaCreate 画笔模型。 | 暂无。 |
| `.kpp`、`.bundle`（Krita） | 将预设和画笔包转换为 HanaCreate 画笔模型。 | 内置 `krita-brushes` 插件可按 Krita 风格绘制像素、混色涂抹和 MyPaint 预设。 |
| `.sut`、`.sutg`（Clip Studio Paint） | 读取 SQLite 子工具并将设置转换为 HanaCreate 画笔模型。无法直接读取的加密素材容器会回退为预览图。 | 暂无。 |

转换后的画笔会在旧引擎能力范围内尽量保持原有观感。如需使用插件引擎渲染，请在 **Actions** 下的 **Plugins** 中启用对应插件。

## 仓库中的平台

| 平台 | 当前状态 |
|---|---|
| Android 平板 | 主要目标。应用 ID 为 `com.hanacreate`，最低支持 Android 8.0（API 26），`targetSdk` 为 36。 |
| Windows | `desktop/` 和 `packaging/windows/` 中提供桌面应用和打包脚本。 |
| Linux | `desktop/` 和 `packaging/linux/` 中提供桌面应用和打包脚本。 |
| iPad | `ios/` 中提供 SwiftUI 工程和未签名 IPA 构建脚本。分发和真机验证仍然有限。 |
| macOS 桌面 | 提供打包脚本和可选发布任务，但尚未作为经过验证的公开目标。 |
| 手机 | 本仓库不包含独立的手机应用或 Pocket 界面。 |

## Clip Studio Paint `.clip` 兼容性

`.clip` 导入器可读取文档元数据、图层结构、栅格内容、矢量源记录以及受支持的 V2 延时摄影快照。当前测试仅覆盖两份样本文件，因此结果只说明这两份样本的表现，不代表兼容所有 `.clip` 文件。

| 模块 | 当前行为 | 后续工作 |
|---|---|---|
| 栅格图层 | 读取图层层级、栅格源数据和预览图。 | 验证更多文档变体和边界情况。 |
| 矢量图层 | 保留原始矢量记录，并生成栅格投影用于显示和继续绘画。 | 实现可编辑矢量路径和原生笔刷样式回放。 |
| 画笔样式 | `clipfile-rs` 依赖已暴露 BrushStyle 和 effector graph 数据。 | 将源记录映射到 HanaCreate 画笔模型，并与 Clip Studio Paint 对比验证。 |
| 笔划动态 | 旧引擎支持压感、速度、倾斜、平滑和防抖。 | 映射并验证 `.clip` 输入源标志与导入的画笔动态。 |
| V2 延时摄影 | 将测试样本中的 12 张 PNG 快照作为 JPEG 帧导入延时摄影存储。 | 保留原始录制时序和帧编码。 |
| V1 延时摄影 | 保留原始归档。所测记录在 11 个压缩数据块中包含序列值 15,869。 | 解码序列化的 `Offscreen` 数据并重建 `GMIK` 与 `GMID` 帧。 |
| 混合模式 | 引擎和渲染器已实现多种混合模式。 | 测试非 Normal 模式。两份样本的所有图层都只使用了 Normal。 |
| 蒙版与动画 | 应用内已有蒙版和动画功能。 | 使用包含蒙版和动画轨道的 `.clip` 文件进行验证。 |

测试中的 V1 归档大小为 473,780,469 字节。导入器已流式读取并校验全部 11 个压缩数据块，解码后共 565,314,008 字节。解码流以 `20CE` 标记开头，包含带有序列化 `Offscreen` 载荷和内嵌 JPEG 签名的 `GMIK` 与 `GMID` 记录。该格式与现有 V2 帧索引器处理的 WebP 布局不同，因此 HanaCreate 暂时无法重建或播放 V1 帧。

当 `.clip` 文件未超过 512 MiB 保留上限时，导入器会保留原始归档供后续开发使用。保留归档并不意味着 HanaCreate 已能编辑或回放尚未支持的数据。

## 进行中的工作

以下领域仍在持续开发中。

- 原生 `.hanacreate` 包格式（`HNCREAT1`）。桌面端已可保存和重新打开，Android 端已可导出，同时旧引擎仍负责绘图与作品保存。存储写入器每次流式写入一个对象，SQLite 附属文件保存编辑日志和恢复报告。Android 大画布验证仍待完成。
- HanaCreate 自有文档、编辑和渲染策略 crate。替代旧绘图路径仍需等待原生渲染器和 UI 适配器通过迁移门槛。
- OBJ 和 USDZ 模型的 3D 绘画流程与验证。
- 无损矢量编辑以及栅格和矢量混合图层。
- Clip Studio Paint 的 BrushStyle、effector graph、压感、速度和防抖整合。
- `.clip` V1 延时摄影帧重建，以及覆盖混合模式、蒙版和动画的更多 `.clip` 样本测试。
- 跨设备性能与内存验证。
- 清理继承自 ProCraft 的 crate 名称、二进制名称和包元数据。

## 仓库暂未提供的内容

本仓库目前不提供以下内容。

- 官方应用商店上架或分发渠道。
- HanaCreate 官方 Discord 服务器、邀请链接或社区支持渠道。
- 已公布的发布计划或支持承诺。
- 完整的 Clip Studio Paint 文档、画笔或延时摄影兼容性。
- 可编辑的导入 `.clip` 矢量路径或 `.clip` V1 延时摄影回放。
- 经过验证的 `.clip` 蒙版、动画轨道和非 Normal 混合模式导入。
- 独立的手机应用。

## 在 iPad 上安装

如果你持有未签名的 `procraft-<version>-ipados-unsigned.ipa`，可以使用侧载工具通过自己的 Apple ID 签名并安装。

- **AltStore**（Windows 或 macOS）。在电脑上安装 AltServer，再在 iPad 上安装 AltStore。打开 AltStore 的 **My Apps**，点击 **+** 并选择 `.ipa` 文件。
- **SideStore**（完成初始设置后无需电脑）。按 SideStore 指南完成配置后，打开 **My Apps**，点击 **+** 并选择 `.ipa` 文件。
- **Sideloadly**（Windows 或 macOS）。连接 iPad，将 `.ipa` 拖入 Sideloadly，输入 Apple ID 并点击 **Start**。

首次启动时，iPadOS 会要求你在 **Settings**、**General** 和 **VPN & Device Management** 中信任你的 Apple ID。在 iPadOS 16 及更新版本中，还需在 **Settings** 和 **Privacy & Security** 中开启 **Developer Mode**。使用免费 Apple ID 签名的应用每 7 天需要续签一次，单台设备同时最多安装 3 个此类应用。

## 从源代码构建

### Android

Gradle 会使用 `cargo-ndk` 编译 Rust 引擎，生成 Kotlin 绑定并打包 Android 应用。

构建所需工具与 `android/app/build.gradle.kts` 保持一致。

- `rustup`，并安装 `aarch64-linux-android` 与 `x86_64-linux-android` target。
- `cargo-ndk`（通过 `cargo install cargo-ndk --version "^4" --locked` 安装）。
- 包含 `compileSdk` 37 和 NDK `30.0.16248370` 的 Android SDK。
- JDK 17 或更新版本。

为默认 ABI（`arm64-v8a` 和 `x86_64`）构建 debug APK。

```sh
cd android
./gradlew assembleDebug
```

为 64 位 ARM 平板构建 release APK。

```sh
cd android
./gradlew assembleRelease -Pprocraft.abis=arm64-v8a
```

如果你配置了发布签名密钥，Gradle 会使用该密钥为 release APK 签名。未配置时，Gradle 会回退为 debug 签名，除非你显式要求构建未签名包。

### 桌面端

在仓库根目录运行桌面应用。

```sh
cargo run --release -p procraft-desktop
```

Windows 安装包通过 `packaging/windows/package.ps1` 构建（需要 WiX）。Linux 安装包和 AppImage 通过 `packaging/linux/package.sh` 构建（需要 `nfpm` 和 `appimagetool`）。

### iPad

iPad 应用在共享 Rust core 之上使用 SwiftUI。在装有 Xcode 和 XcodeGen 的 Mac 上运行以下脚本可生成未签名 `.ipa`。

```sh
ios/build-ipa.sh
```

### 测试

在仓库根目录运行 Rust workspace 测试。

```sh
cargo test --workspace
```

部分 GPU 测试需要兼容的图形设备。Android 和 iPad 的具体行为仍需在真机上测试。

## 仓库结构

| 路径 | 内容 |
|---|---|
| `crates/hanacreate-document` | HanaCreate 自有文档图、画布范围、图层内容和混合模式 ID。 |
| `crates/hanacreate-engine` | HanaCreate 自有编辑事务以及撤销与重做状态。 |
| `crates/hanacreate-renderer` | CPU 参考光栅化器、GPU stamp 与 composite 内核、独立 tile 预算、已解码 tile 缓存集成以及受管 `wgpu` 缓冲区分配。 |
| `crates/hanacreate-storage` | `HNCREAT1` 包保存与打开、原子发布、历史裁剪以及 SQLite 修订存储。 |
| `crates/hanacreate-session` | 组合文档引擎、渲染器和存储的无头原生会话。 |
| `crates/hanacreate-bridge` | 旧平面图层栈与原生文档 tile 树之间的适配器。 |
| `crates/engine` | 衍生自 ProCraft 的旧文档、画笔、笔划、导入导出和几何代码。 |
| `crates/gpu` | 衍生自 ProCraft 的旧 `wgpu` 渲染器、合成与 3D 场景支持。 |
| `crates/core` | 旧共享应用逻辑、图库、工具、导出、插件、UniFFI 绑定和延时摄影存储。 |
| `android` | Android 应用及 Gradle 构建配置。 |
| `desktop` | Windows 和 Linux 桌面应用（`procraft-desktop`）。 |
| `ios` | iPad SwiftUI 应用及构建脚本。 |
| `packaging` | Windows、Linux 和 macOS 打包脚本。 |
| `plugins` | 可选插件实现，包括 `krita-brushes` 和 `vector-layers`。 |
| `tools` | 辅助脚本，包括图标生成工具（`tools/icons/draw_icons.py` 和 `tools/app-icon/`）。 |
| `docs` | 架构说明、上游审查记录、验证证据和使用指南。 |

## 文档

- [架构与实现状态](docs/HANACREATE_ARCHITECTURE.md)
- [原生引擎重写计划](docs/HANACREATE_ENGINE_REWRITE_PLAN.md)
- [原生 `.hanacreate` 包格式](docs/HANACREATE_FORMAT.md)
- [兼容性测试样本库](docs/COMPATIBILITY_CORPUS.md)
- [Procreate 5.4.8 证据记录](docs/PROCREATE_548_EVIDENCE.md)
- [插件开发指南](docs/plugins.md)
- [内置画笔](docs/stock-brushes.md)
- [启动资源准备](docs/STARTUP_RESOURCE_ADMISSION_AND_PRELOAD.md)
- [上游审查记录（2026-12-22）](docs/UPSTREAM_REVIEW_2026-12-22.md)
- [应用图标资源](assets/app-icon/README.md)
- [图标风格指南](docs/icons/STYLE_GUIDE.md)
- [第三方声明](NOTICE)
- [资源署名](ATTRIBUTION.md)

## 许可证

HanaCreate 采用 [MIT 许可证](LICENSE-MIT) 或 [Apache License 2.0](LICENSE-APACHE)，可任选其一。第三方库、字体、图标和素材详情请参阅 [NOTICE](NOTICE) 和 [ATTRIBUTION.md](ATTRIBUTION.md)。
