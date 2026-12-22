<p align="left">
  <img src="assets/app-icon/hanacreate-1024.png" alt="HanaCreate app icon" width="256">
</p>

# HanaCreate

[English](README.md) | [ภาษาไทย](README.th.md) | [简体中文](README.zh-CN.md)

HanaCreate is a free, open-source digital painting app for Android tablets, Windows, and Linux. Android tablets are the primary target. The app currently runs a ProCraft-derived Rust drawing engine and GPU renderer under a Kotlin and Jetpack Compose interface on Android, and an egui interface on desktop. New HanaCreate-owned document, editing, storage, and renderer crates are replacing that legacy engine while keeping the drawing workflow.

HanaCreate keeps its ProCraft commit history for provenance. It is developed as a separate product and does not merge upstream branches routinely. Useful upstream changes are fetched as individual commits or pull request references, reviewed, and ported or reimplemented selectively. Inherited crate names, Android namespaces, binary names, and build properties remain in migration.

## Project status

The app is in active development. The Android app has working painting and editing tools, but it still draws and saves artwork through the legacy ProCraft-derived engine.

The new HanaCreate crates pass their current host tests. On Android, a native Standard Paint session runs beside the legacy canvas. Completed pen strokes flow into it, and it writes a `native.session.sqlite` revision when the artwork moves to the background or closes. On desktop, the app saves and reopens `.hanacreate` files through the bridge. The tiled GPU renderer kernels are not yet attached to an app canvas. Cross-platform qualification and standalone release infrastructure are still in progress.

## Links and release availability

These links point to source repositories, license files, and release packages.

- Source code is hosted at [xdecember/HanaCreate](https://github.com/xdecember/HanaCreate).
- Upstream ProCraft is hosted at [bearcraft-studios/procraft](https://github.com/bearcraft-studios/procraft).
- Licensing is [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
- Release downloads are published on the [HanaCreate releases page](https://github.com/xdecember/HanaCreate/releases).

Pushing a `v*` Git tag starts the release workflow in `.github/workflows/release.yml`. It requires Android release-signing secrets, builds platform packages, and opens a draft GitHub Release with `SHA256SUMS.txt`. A maintainer must add release notes and publish the draft before the files become a public release. A workflow run or local tag does not publish a release.

Release filenames still use the inherited `procraft-` prefix until naming cleanup finishes:

- Android tablets use `procraft-<version>-android-arm64.apk`. Older 32-bit ARM tablets use `procraft-<version>-android-legacy-armeabi-v7a.apk`.
- Windows x64 computers use the `.msi` installer or portable `.zip`. The `windows-arm64` packages only run on ARM PCs such as Snapdragon laptops.
- Linux provides `.AppImage`, `.deb`, and `.tar.gz` archives for `x86_64` and `aarch64`. Video and PDF handling on Linux depend on system `ffmpeg` and `poppler-utils` packages.
- macOS universal `.dmg`, iPadOS unsigned `.ipa`, Windows ARM, and Linux ARM jobs depend on public repository settings, secrets, and the `RELEASE_MAC` and `RELEASE_IPAD` variables.

## What works

The legacy ProCraft-derived engine provides these painting, editing, and file workflows today.

- Pressure-sensitive brush strokes with size and opacity controls.
- Brush library, brush sets, and Brush Studio with stabilization, streamline, taper, tilt, and dynamics.
- Layers, groups, opacity, visibility, alpha lock, clipping masks, and layer masks.
- Blend modes in the drawing engine and GPU renderer.
- Color pickers, palettes, color history, and eyedropper.
- Selection, transform, crop, and drawing guides.
- Adjustments and filters including curves, color balance, blur, sharpen, bloom, noise, liquify, and clone.
- Text, shapes, gradients, and reference images.
- Undo and redo, gallery stacks, artwork import, and image export.
- Image import and export for PNG and JPEG, PSD import, and export for PDF, TIFF, GIF, and MP4.
- Optional `.procraft-plugin` extensions imported under **Actions** and then **Plugins**. WGSL filters appear under **Adjustments**, and sandboxed WebAssembly modules extend app behavior. Every plugin stays off until you turn it on. Bundled plugins live in `plugins/`, including `krita-brushes` and `vector-layers`.

## Demo

The images and video below come from upstream ProCraft (`docs/images/`). They show the inherited interface while HanaCreate migrates to its own engine and identity.

<p align="center">
  <img src="docs/images/demo.webp" alt="ProCraft-derived painting demonstration showing brush selection, color picking, layers, shapes, and bloom" width="100%">
  <br>
  <sub><b>Dusk</b>, painted in upstream ProCraft. The full clip is available at <a href="docs/images/demo.mp4">docs/images/demo.mp4</a>.</sub>
</p>

<p align="center">
  <img src="docs/images/canvas.jpg" alt="Finished painting on the canvas with top tool bar and side sliders for size and opacity" width="100%">
  <br>
  <sub>The canvas layout places tools along the top bar and size, opacity, undo, and redo controls in the side bar.</sub>
</p>

<table>
<tr>
<td width="50%"><img src="docs/images/brushes.jpg" alt="Brush library panel displaying brush sets and stroke previews"><br><sub>Brush library with brush sets and stroke previews.</sub></td>
<td width="50%"><img src="docs/images/studio.jpg" alt="Brush Studio panel displaying shape settings and drawing pad"><br><sub>Brush Studio for editing stroke path, stabilization, taper, shape, grain, rendering, wet mix, and color dynamics.</sub></td>
</tr>
<tr>
<td width="50%"><img src="docs/images/layers.jpg" alt="Layers panel showing seven layers with thumbnails, blend modes, and visibility toggles"><br><sub>Layers panel with thumbnails, blend modes, visibility toggles, and background color.</sub></td>
<td width="50%"><img src="docs/images/colour.jpg" alt="Colors panel displaying the hue ring, saturation and brightness disc, and palette tabs"><br><sub>Colors panel with Disc, Classic, Harmony, Value, and Palettes tabs.</sub></td>
</tr>
<tr>
<td width="50%"><img src="docs/images/adjust.jpg" alt="Hue, Saturation, Brightness adjustment applied live to the sky layer"><br><sub>Live adjustments with per-tool sliders.</sub></td>
<td width="50%"><img src="docs/images/transform.jpg" alt="Transform tool in Warp mode showing a mesh grid over the sun layer"><br><sub>Transform modes: freeform, uniform, distort, and warp.</sub></td>
</tr>
</table>

<p align="center">
  <img src="docs/images/actions.jpg" alt="Actions panel on the Canvas tab showing crop, guides, animation assist, page assist, and reference switches" width="100%">
  <br>
  <sub>Actions panel for adding files and text, configuring canvas guides and assists, exporting artwork, time-lapse video, and preferences.</sub>
</p>

## Brush files

You can import brush files from a file manager or inside the brush library by selecting **+** and then **Add from File**.

| File type | How HanaCreate reads it | Plugin engine support |
|---|---|---|
| `.brush`, `.brushset`, `.brushlibrary` | Reads files directly, keeps every setting, and opens them in **Brush Studio**. | Not needed. |
| `.abr` (Photoshop) | Converts tips, textures, and dynamics into the HanaCreate brush model. | Not available. |
| `.gbr`, `.gih`, `.vbr` (GIMP) | Converts brush tips, pipe images, and generated brushes into the HanaCreate brush model. | Not available. |
| `.kpp`, `.bundle` (Krita) | Converts presets and bundles into the HanaCreate brush model. | The bundled `krita-brushes` plugin draws pixel, color smudge, and MyPaint presets with Krita-style behavior. |
| `.sut`, `.sutg` (Clip Studio Paint) | Reads SQLite sub tools and converts settings into the HanaCreate brush model. Unreadable material containers fall back to their preview images. | Not available. |

Converted brushes keep their look as closely as the legacy engine allows. Turn on bundled plugins in **Actions** and then **Plugins** when you want plugin engine rendering.

## Platforms in the repository

| Platform | Current status |
|---|---|
| Android tablets | Primary target. Application ID is `com.hanacreate`. Minimum supported version is Android 8.0 (API 26). Target SDK is 36. |
| Windows | Desktop app and packaging scripts exist in `desktop/` and `packaging/windows/`. |
| Linux | Desktop app and packaging scripts exist in `desktop/` and `packaging/linux/`. |
| iPad | SwiftUI project and unsigned IPA script exist in `ios/`. Distribution and device validation remain limited. |
| macOS desktop | Packaging scripts and an optional release job exist. It is not a validated public target. |
| Phones | No separate phone app or Pocket interface exists in this repository. |

## Clip Studio Paint `.clip` compatibility

The `.clip` importer reads document metadata, layer structure, raster content, vector source records, and supported V2 time-lapse snapshots. Testing currently covers two sample documents, so results describe only those samples and do not prove compatibility with every `.clip` file.

| Area | Current behavior | Remaining work |
|---|---|---|
| Raster layers | Reads layer hierarchy, raster sources, and previews. | Validate more document variants and edge cases. |
| Vector layers | Keeps original vector records and a raster projection for display and painting. | Implement editable vector paths and native brush-style replay. |
| Brush styles | The `clipfile-rs` dependency exposes BrushStyle and effector-graph data. | Connect source records to the HanaCreate brush model and verify against Clip Studio Paint. |
| Stroke dynamics | The legacy engine supports pressure, velocity, tilt, smoothing, and stabilization. | Map and verify `.clip` input-source flags and imported brush dynamics. |
| V2 time-lapse | Imports the tested sample's 12 PNG snapshots into time-lapse storage as JPEG frames. | Retain original recording timing and frame encoding. |
| V1 time-lapse | Keeps the source archive. One tested record holds sequence value 15,869 across 11 compressed blobs. | Decode serialized `Offscreen` payloads and reconstruct `GMIK` and `GMID` frames. |
| Blend modes | The engine and renderer implement blend modes. | Test non-Normal modes. Both sample documents use Normal on every layer. |
| Masks and animation | The app has mask and animation tools. | Test `.clip` files that contain masks and animation tracks. |

The tested V1 archive is 473,780,469 bytes. The importer streamed and validated its 11 compressed blobs, which decode to 565,314,008 bytes. The decoded stream starts with a `20CE` marker and holds `GMIK` and `GMID` records with serialized `Offscreen` payloads and embedded JPEG signatures. That layout is not the WebP format used by the V2 frame indexer, so HanaCreate cannot reconstruct or play V1 frames yet.

When a `.clip` file is within the 512 MiB retention limit, the importer preserves the original archive for later work. Keeping the archive does not make unsupported data editable or playable.

## Work in progress

These areas remain under active development.

- Native `.hanacreate` package format (`HNCREAT1`). Desktop saves and reopens it, and Android exports it while the legacy engine still owns drawing and saving. The storage writer streams one object at a time, and the SQLite sidecar keeps an edit journal with recovery reports. Large-canvas qualification on Android remains open.
- HanaCreate-owned document, editing, and renderer-policy crates. Replacement of the legacy drawing path waits on native renderer and UI adapter gates.
- 3D painting workflows and validation for OBJ and USDZ models.
- Lossless vector editing and hybrid raster and vector layers.
- Clip Studio Paint BrushStyle, effector-graph, pressure, velocity, and stabilization integration.
- V1 `.clip` time-lapse frame reconstruction and broader `.clip` sample testing for blend modes, masks, and animation.
- Cross-device performance and memory qualification.
- Product identity cleanup across inherited ProCraft crate names, binary names, and package metadata.

## Not available yet

The repository does not provide these items yet.

- Official app-store listings or distribution.
- An official HanaCreate Discord server, invite link, or community support channel.
- A published release schedule or support guarantee.
- Complete Clip Studio Paint document, brush, or time-lapse compatibility.
- Editable imported `.clip` vector paths or V1 `.clip` time-lapse playback.
- Verified import of `.clip` masks, animation tracks, and non-Normal blend modes.
- A separate phone app.

## Install on an iPad

If you have an unsigned `procraft-<version>-ipados-unsigned.ipa` file, install it with a sideloading tool that signs it using your own Apple ID.

- **AltStore** (Windows or macOS). Install AltServer on your computer and AltStore on the iPad. Open **My Apps** in AltStore, tap **+**, and select the `.ipa` file.
- **SideStore** (no computer after setup). Set up SideStore with its guide, open **My Apps**, tap **+**, and select the `.ipa` file.
- **Sideloadly** (Windows or macOS). Connect the iPad, drag the `.ipa` file into Sideloadly, enter your Apple ID, and select **Start**.

On first launch, iPadOS requires you to trust your Apple ID in **Settings**, **General**, and **VPN & Device Management**. On iPadOS 16 or newer, turn on **Developer Mode** in **Settings**, and **Privacy & Security**. Apps signed with a free Apple ID run for 7 days before they need a refresh, and a device can hold up to 3 sideloaded apps at once.

## Build from source

### Android

Gradle compiles the Rust engine with `cargo-ndk`, generates Kotlin bindings, and packages the Android app.

Required tools match `android/app/build.gradle.kts`:

- `rustup` with the `aarch64-linux-android` and `x86_64-linux-android` targets.
- `cargo-ndk` (installed with `cargo install cargo-ndk --version "^4" --locked`).
- Android SDK with `compileSdk` 37 and NDK `30.0.16248370`.
- JDK 17 or newer.

Build a debug APK for the default ABIs (`arm64-v8a` and `x86_64`):

```sh
cd android
./gradlew assembleDebug
```

Build a release APK for 64-bit ARM tablets:

```sh
cd android
./gradlew assembleRelease -Pprocraft.abis=arm64-v8a
```

When you supply release signing keys, Gradle signs the release APK with them. Without release keys, Gradle falls back to the debug signing key unless you request an unsigned build.

### Desktop

Run the desktop app from the repository root:

```sh
cargo run --release -p procraft-desktop
```

Package Windows installers with `packaging/windows/package.ps1` (requires WiX). Package Linux installers and AppImages with `packaging/linux/package.sh` (requires `nfpm` and `appimagetool`).

### iPad

The iPad app uses SwiftUI over the shared Rust core. Build an unsigned `.ipa` on a Mac with Xcode and XcodeGen:

```sh
ios/build-ipa.sh
```

### Tests

Run the Rust workspace tests from the repository root:

```sh
cargo test --workspace
```

Some GPU tests require a compatible graphics device. Android and iPad behavior still requires testing on physical devices.

## Repository layout

| Path | Contents |
|---|---|
| `crates/hanacreate-document` | HanaCreate-owned document graph, canvas extents, layer content, and blend-mode IDs. |
| `crates/hanacreate-engine` | HanaCreate-owned editing transactions and undo and redo state. |
| `crates/hanacreate-renderer` | CPU reference rasterizer, GPU stamp and composite kernels, independent tile budgets, decoded-tile cache integration, and managed `wgpu` buffer allocations. |
| `crates/hanacreate-storage` | `HNCREAT1` package save and open, atomic publication, history pruning, and the SQLite revision store. |
| `crates/hanacreate-session` | Headless native session composing document engine, renderer, and storage. |
| `crates/hanacreate-bridge` | Adapter between the legacy flat layer stack and the native document tile tree. |
| `crates/engine` | Legacy ProCraft-derived document, brush, stroke, import and export, and geometry code. |
| `crates/gpu` | Legacy ProCraft-derived `wgpu` renderer, compositing, and 3D scene support. |
| `crates/core` | Legacy shared app behavior, gallery, tools, exports, plugins, UniFFI bindings, and time-lapse storage. |
| `android` | Android application and Gradle build. |
| `desktop` | Windows and Linux desktop application (`procraft-desktop`). |
| `ios` | iPad SwiftUI application and build scripts. |
| `packaging` | Windows, Linux, and macOS packaging scripts. |
| `plugins` | Optional plugin implementations, including `krita-brushes` and `vector-layers`. |
| `tools` | Helper scripts, including icon generation (`tools/icons/draw_icons.py` and `tools/app-icon/`). |
| `docs` | Architecture notes, upstream review records, evidence logs, and guides. |

## Documentation

- [Architecture and implementation status](docs/HANACREATE_ARCHITECTURE.md)
- [Native engine rewrite plan](docs/HANACREATE_ENGINE_REWRITE_PLAN.md)
- [Native `.hanacreate` package format](docs/HANACREATE_FORMAT.md)
- [Compatibility corpus](docs/COMPATIBILITY_CORPUS.md)
- [Procreate 5.4.8 evidence](docs/PROCREATE_548_EVIDENCE.md)
- [Plugin development](docs/plugins.md)
- [Stock brushes](docs/stock-brushes.md)
- [Startup resource preparation](docs/STARTUP_RESOURCE_ADMISSION_AND_PRELOAD.md)
- [Upstream review (2026-12-22)](docs/UPSTREAM_REVIEW_2026-12-22.md)
- [App icon assets](assets/app-icon/README.md)
- [Icon style guide](docs/icons/STYLE_GUIDE.md)
- [Third-party notices](NOTICE)
- [Asset attribution](ATTRIBUTION.md)

## License

HanaCreate is licensed under the [MIT License](LICENSE-MIT) or the [Apache License 2.0](LICENSE-APACHE), at your option. See [NOTICE](NOTICE) and [ATTRIBUTION.md](ATTRIBUTION.md) for third-party libraries, fonts, icons, and assets.
