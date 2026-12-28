# Nimbus

[![CI](https://github.com/Jixoid/Nimbus/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Jixoid/Nimbus/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Jixoid/Nimbus)](https://github.com/Jixoid/Nimbus/releases/latest)
[![License](https://img.shields.io/github/license/Jixoid/Nimbus)](LICENSE)
![Rust](https://img.shields.io/badge/rust-stable-orange?logo=rust)

A Rust UI framework and 2D engine for desktop (Linux, Windows), Android and browsers. It combines a declarative markup language (**QDL**), a 2D renderer on Vulkan 1.1+ or WebGPU, dynamic Material 3 / Monet theming, and spring animations.

Other languages: [Türkçe](README.tr.md)

---

## Features

- **2D Renderer:** Vulkan 1.1+ backend, and WebGPU in browsers, with HiDPI scaling, font atlas text rendering, and pipeline caching. Enables optional `external_memory` support for embedding images from another GPU device (such as a game engine).
- **Declarative UI (QDL):** Lightweight markup language for layouts, styles, and callbacks, alongside a Rust builder API.
- **Dynamic Theming:** Material 3 / Monet tonal palettes with light and dark modes.
- **Input & Animations:** Spring and easing animations, touch scrolling with stretch overscroll, drag & drop, full keyboard navigation and shortcuts, and stylus/pen support (hover, pressure, palm rejection, Android handwriting/scribble).
- **Mobile-Ready:** Safe-area and edge-to-edge layout handling for system bars, cutouts, and on-screen keyboards, plus touch text selection handles and the native Android text action panel.

---

## Installation

Nimbus is not on crates.io. It uses a fork of winit, and Cargo does not take a `[patch]` from a dependency, so your own `Cargo.toml` needs both:

```toml
[dependencies]
nimbus = { git = "https://github.com/Jixoid/Nimbus" }

[patch.crates-io]
winit = { git = "https://github.com/Jixoid/winit", branch = "nimbus-csd" }
```

| Feature | Default | |
| --- | --- | --- |
| `log` | on | Log messages |
| `gamepad` | off | Moving through the user interface with a gamepad, on Linux (needs `libudev`) and Windows |
| `accessibility` | off | Telling screen readers about the user interface, on Linux and Windows |
| `i18n` | off | Texts in the language of the user, from Fluent files |
| `external_memory` | off | Showing images of another Vulkan or D3D12 device |

With a gamepad, the D-pad and the left stick move the focus, or change the focused widget where it has a use for that arrow. A activates, B goes back, LB and RB go to the previous and next widget, and the right stick scrolls.

With `accessibility`, a button that only has an icon is called what its tooltip says, or what `accessible_name` in QDL or `UiTree::set_accessible_name` gives it. Android is missing: AccessKit only works with `GameActivity` there. In a text field, only the whole text is told, and not where the caret is.

Characters that a font does not have come from the fonts of the system on Linux, Windows and Android. In a browser, `FontManager::add_fallback` takes a font for them. Text always goes from left to right, so Arabic and Hebrew are not written correctly yet.

When the GPU is reset or taken away, the windows of a desktop or Android application go on with a new device. An application with textures or pipelines of its own makes them again in `Application::set_on_device_restored`.

The markup language is described in [docs/qdl.md](docs/qdl.md), translations in [docs/i18n.md](docs/i18n.md), and notifications, media, location and other services in [docs/platform_services.md](docs/platform_services.md).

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

Web demo (requires the `wasm32-unknown-unknown` target of Rust and `wasm-bindgen-cli`; the script tells the version):

```bash
./examples/demo_web/build_web.sh --serve
```

It is the same `demo` as on desktops, and any other application is built for browsers in the same way. The first window fills the canvas with the id `nimbus`, or the whole page if there is none.

What is different in a browser:

- It needs WebGPU, which pages only get from `localhost` or over HTTPS.
- Dialogs only work with their `_async` functions, as a page cannot wait. A saved file is a download, and folders cannot be picked.
- There are no threads and no files: use `nimbus::platform::run_later` for timers, `nimbus::core::Instant` instead of the one of `std`, and `PickedFile::read` and `write`.
- Input methods, dead keys, the on-screen keyboard of phones and files dropped on the page do not work yet.
- F5, F11, F12 and the shortcuts for reloading and the developer tools stay with the browser.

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

### Web

![The same demo in a browser, drawn with WebGPU](/images/test_on_web.png)
*The same demo in a browser, drawn with WebGPU*

---

## License

This project is licensed under the Mozilla Public License Version 2.0 (MPL-2.0).

Copyright (c) 2025-2026 Kadir Aydın.

---

## QAOS

Built with ❤️ by the open-source community.
