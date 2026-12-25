[![CI](https://github.com/Jixoid/Nimbus/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Jixoid/Nimbus/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Jixoid/Nimbus)](https://github.com/Jixoid/Nimbus/releases/latest)
[![License](https://img.shields.io/github/license/Jixoid/Nimbus)](LICENSE)
![Rust](https://img.shields.io/badge/rust-stable-orange?logo=rust)

A Rust UI framework and 2D engine. Nimbus brings together a declarative markup language (**QDL**), a Vulkan-based 2D renderer, dynamic Material 3 / Monet theming, and spring animations for desktop and Android.

Other languages: [tr](README.tr.md)

---

## Features

- **2D Renderer:** Vulkan 1.1+ rendering for desktop and Android, with HiDPI scaling and font atlas text rendering. Newer Vulkan features are used where a device has them, none is needed. Programs that show the images of another GPU device (a game engine) turn on the `external_memory` feature. `FontManager::load_from_bytes("name", bytes)` gives the `FontId` that every widget with text takes; labels too long for their place end with an ellipsis.
- **Declarative UI (QDL):** Simple markup for defining layouts, styles, and callbacks.
- **Dynamic Theming:** Material 3 / Monet tonal palettes with light and dark mode support.
- **Animations & Input:** Spring and easing animations, touch scrolling with stretch overscroll, drag & drop, and OS cursor support.
- **Text on Phones:** A finger that rests selects a word; handles move the ends of the selection and the caret, and Android shows its own panel with Cut, Copy, Paste and Select all. A pen writes into text fields where the system reads handwriting. A widget with its own text takes part through `Widget::text_selection`.
- **Keyboard & Text:** Selection, clipboard, undo, and word movement in every text and number field; Tab navigation; arrow keys in lists, tabs, and menus; Escape closes dialogs. The `shortcut` of a menu item works by itself, and an item chosen while a text field has the focus is offered to that field first, so an Edit menu needs only names and shortcuts; `UiTree::register_shortcut_str("Ctrl+K", |tree: &mut UiTree| ...)` adds others, and `register_shortcut_in` limits one to a part of the window.
- **Components (`nimbus_ui`):**
  - **Inputs & Controls:** `Button`, `Check`, `Radio`, `Switch`, `Slider`, `Interval`, `SpinBox`, `FloatSpinBox`, `Edit`, `TextArea`, `CodeEditor`, `ComboBox`, `DragSource`, `DropZone`.
  - **Navigation & Data:** `Tabs`, `Choice`, `MenuBar`, `Popup`, `TreeView`, `Collapsible`.
  - **Feedback & Display:** `Text`, `ProgressBar`, `MultiProgressBar`, `Spinner`, `Tooltip`, `Dialog`, `Toast`.
  - **Layout & Containers:** `HBox`, `VBox`, `Flow`, `Stack`, `Card`, `ScrollView`, `SafeArea`, `Spacer`, `Viewport`. On phones the content stays clear of the system bars, the camera cutout and the keyboard; `WindowBuilder::edge_to_edge(true)` gives it the whole screen, with `SafeArea` for the parts that must stay visible.
- **Extensions:** Optional crates for docking (`nimbus_ui_dock`), property inspection with colour, file and vector fields (`nimbus_ui_inspector`), a code editor (`nimbus_ui_code`), timelines (`nimbus_ui_timeline`), 3D gizmos (`nimbus_ui_gizmo`), and node graphs (`nimbus_ui_purple_print`).

---

## Running the Demo

Desktop, all widgets and a small notes application:

```bash
cargo run --example demo
cargo run --example notes
```

Android (requires Android SDK/NDK and `cargo-ndk`):

```bash
cd examples/demo_android && ./build_apk.sh
```

---

## Development

`cargo self-test` runs Clippy and the tests of the whole workspace.

---

## Visuals

![General UI demo](/images/test.png)
*General UI demo.*

![PurplePrint node graph](/images/test_pp.png)
*PurplePrint node graph.*

![3D gizmo](/images/test_gizmo.png)
*3D gizmo.*

### Test on Android

![Android demo](/images/test_on_android.png)
*Android demo.*

---

## License

This project is licensed under the Mozilla Public License Version 2.0 (MPL-2.0).

Copyright (c) 2025-2026 Kadir Aydın.

---

Built with ❤️ by the open-source community.
