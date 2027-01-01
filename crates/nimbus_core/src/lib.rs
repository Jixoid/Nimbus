// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


#[cfg(all(feature = "accessibility", any(target_os = "linux", target_os = "windows")))]
mod accessibility;
pub mod anim;
pub mod app;
pub mod back;
pub mod dnd;
pub mod draw;
pub mod event;
mod fling;
#[cfg(all(feature = "gamepad", any(target_os = "linux", target_os = "windows")))]
mod gamepad;
mod gpu;
pub mod id;
pub mod layout;
pub mod method;
pub mod nav;
pub mod node;
mod pipeline_cache;
mod preedit;
pub mod pen;
pub mod property;
pub mod registry;
pub mod semantics;
pub mod shortcut;
pub mod task;
mod text_touch;
pub mod tree;
pub mod widget;
pub mod window;

pub use anim::{Animated, Easing, Interpolate, Spring, animation_scale, set_animation_scale};
pub use app::{AppContext, Application, PreRenderRhi, PreRenderRhiCallback};
pub use back::{BackAnimator, BackEdge, BackEvent, BackStep};
pub use dnd::{DRAG_THRESHOLD_PX, DragPayload, DragPreview, DragSession, DropEffect};
pub use draw::DrawCtx;
pub use event::{ButtonState, Cursor, EventCtx, EventResponse, InputEvent, InputKind, Message, MessageTarget, MouseButton};
pub use fling::fling_distance;
pub use id::{ObjectID, WindowHandle};
pub use layout::{BoxConstraints, LayoutCtx};
pub use method::{ActionCallback, FromMethodArg, IntoMethod, MethodCallback, MethodTable};
pub use nav::{Direction, GamepadInput};
pub use node::{Anchor, NodeData};
pub use pen::{Pen, PenGesture, PenButtons, PenSample, PenTool};
pub use property::{parse_color, PropertyCtx, PropertyError, PropertyValue};
pub use registry::{create_widget, register_global_widget, WidgetFactory, WidgetRegistry};
pub use semantics::{Role, SemanticNumber, Semantics};
pub use shortcut::{Modifiers, Shortcut, ShortcutRegistry};
pub use nimbus_platform::ime::{PenGestureKind, ImeInputType, ImeState, utf16_to_utf8_offset, utf8_to_utf16_offset};
pub use nimbus_render2d::Canvas2D;
pub use task::{AppTask, IntoTask, Task, TaskQueue, TaskSender};
pub use text_touch::{TextHandle, TextSelection};
pub use tree::{TOUCH_HOLD_TIME, UiTree};
pub use widget::{AsAny, Widget};
pub use nimbus_except::Instant;
pub use nimbus_math::Insets;
pub use nimbus_platform::haptics::Haptic;
pub use nimbus_platform::{WindowIcon, WindowStyle};
pub use winit;
pub use winit::window::ResizeDirection;
pub use window::{InputTap, RawInput, Window, WindowBuilder};
