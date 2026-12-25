// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


pub mod color_picker;
pub mod file_edit;
pub mod image_view;
pub mod page_list;
pub mod prompt;
pub mod search_picker;
pub mod vec_edit;

pub use color_picker::{ColorEdit, ColorPicker, ColorPickerBuilder, open_color_popup};
pub use file_edit::{FileEdit, FileEditBuilder};
pub use image_view::{Film, ImageMark, ImagePointer, ImageView, PointerPhase};
pub use page_list::{PageEntry, PageList};
pub use prompt::{Prompt, open_prompt};
pub use search_picker::{PickerItem, SearchPicker};
pub use vec_edit::{Vec2Edit, Vec3Edit, Vec4Edit, VecEdit};

use nimbus_core::WidgetRegistry;


pub fn register_widgets(registry: &mut WidgetRegistry) {
	registry.register("inspector::vec2", || Box::new(Vec2Edit::default()));
	registry.register("inspector::vec3", || Box::new(Vec3Edit::default()));
	registry.register("inspector::vec4", || Box::new(Vec4Edit::default()));
	registry.register("inspector::color_picker", || Box::new(ColorPicker::default()));
	registry.register("inspector::color_edit", || Box::new(ColorEdit::default()));
	registry.register("inspector::file_edit", || Box::new(FileEdit::default()));
}
