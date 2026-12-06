// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


pub mod file_edit;
pub mod vec_edit;

pub use file_edit::{FileEdit, FileEditBuilder};
pub use vec_edit::{Vec2Edit, Vec3Edit, Vec4Edit, VecEdit};

use nimbus_core::WidgetRegistry;


pub fn register_widgets(registry: &mut WidgetRegistry) {
	registry.register("inspector::vec2", || Box::new(Vec2Edit::default()));
	registry.register("inspector::vec3", || Box::new(Vec3Edit::default()));
	registry.register("inspector::vec4", || Box::new(Vec4Edit::default()));
	registry.register("inspector::file_edit", || Box::new(FileEdit::default()));
}
