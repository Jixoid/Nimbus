// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


mod code_editor;

pub use code_editor::{CodeEditor, CodeEditorBuilder, CodeMark, CodeRequest, CodeSpan, Completion, MarkKind};

use nimbus_core::WidgetRegistry;


pub fn register_widgets(registry: &mut WidgetRegistry) {
	registry.register("code::editor", || Box::new(CodeEditor::default()));
}
