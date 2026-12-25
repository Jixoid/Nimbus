# Nimbus

[![CI](https://github.com/Jixoid/Nimbus/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Jixoid/Nimbus/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Jixoid/Nimbus)](https://github.com/Jixoid/Nimbus/releases/latest)
[![License](https://img.shields.io/github/license/Jixoid/Nimbus)](LICENSE)
![Rust](https://img.shields.io/badge/rust-stable-orange?logo=rust)

A Rust UI framework and 2D engine for desktop (Linux, Windows) and Android. It combines a declarative markup language (**QDL**), a Vulkan 1.1+ 2D renderer, dynamic Material 3 / Monet theming, and spring animations.

Other languages: [Türkçe](README.tr.md)

---

## Features

- **Vulkan 2D Renderer:** Vulkan 1.1+ backend with HiDPI scaling, font atlas text rendering, and pipeline caching. Enables optional `external_memory` support for embedding images from another GPU device (such as a game engine).
- **Declarative UI (QDL):** Lightweight markup language for layouts, styles, and callbacks, alongside a Rust builder API.
- **Dynamic Theming:** Material 3 / Monet tonal palettes with light and dark modes.
- **Input & Animations:** Spring and easing animations, touch scrolling with stretch overscroll, drag & drop, full keyboard navigation and shortcuts, and stylus/pen support (hover, pressure, palm rejection, Android handwriting/scribble).
- **Mobile-Ready:** Safe-area and edge-to-edge layout handling for system bars, cutouts, and on-screen keyboards, plus touch text selection handles and the native Android text action panel.

---

## Extensions

| Crate | Description |
| --- | --- |
| `nimbus_ui_dock` | Docking panels and split layouts |
| `nimbus_ui_inspector` | Property inspector widgets (color, file, vector, search picker, page list, prompt, image view) |
| `nimbus_ui_code` | Code editor with mark spans and completions |
| `nimbus_ui_timeline` | Keyframe timeline and curve editor with multi-selection |
| `nimbus_ui_gizmo` | 3D transform and orientation gizmos |
| `nimbus_ui_purple_print` | Visual node graph editor |

---

## Examples & Development

Desktop demos:

```bash
cargo run --example demo
cargo run --example notes
```

Android demo (requires Android SDK/NDK and `cargo-ndk`):

```bash
cd examples/demo_android && ./build_apk.sh
```

Workspace check (runs Clippy and tests across the workspace):

```bash
cargo self-test
```

---

## Screenshots

| | |
| :---: | :---: |
| ![General UI demo](/images/test.png)<br>*General UI demo* | ![PurplePrint node graph](/images/test_pp.png)<br>*PurplePrint node graph* |
| ![Docking panels](/images/test_dock.png)<br>*Docking panels* | ![Timeline and curves](/images/test_timeline.png)<br>*Timeline and curves* |
| ![Property inspector](/images/test_inspector.png)<br>*Property inspector* | ![3D gizmo](/images/test_gizmo.png)<br>*3D gizmo* |

### Android

![Handwriting with a pen: the width of the line follows the pressure](/images/test_on_android.png)
*Handwriting with a pen: the width of the line follows the pressure*

---

## License

This project is licensed under the Mozilla Public License Version 2.0 (MPL-2.0).

Copyright (c) 2025-2026 Kadir Aydın.

---

## QAOS

Built with ❤️ by the open-source community.
