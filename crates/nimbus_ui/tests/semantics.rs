// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


//! What a screen reader hears of the widgets.

use nimbus_core::{Role, UiTree, WidgetRegistry};
use nimbus_ui::{Button, ComboBox, Edit, IconButton, Tooltip};


#[test]
fn everything_that_gets_the_focus_says_what_it_is() {
	let mut registry = WidgetRegistry::new();
	nimbus_ui::register_widgets(&mut registry);
	let widgets = include_str!("../../../docs/qdl.md").split_once("\n## Widgets\n").unwrap().1;
	// It only scrolls or moves what is in it.
	let silent = ["SplitView", "ScrollView"];
	for part in widgets.split("\n### `").skip(1) {
		let kind = part.split_once('`').unwrap().0;
		let widget = registry.create(kind).unwrap();
		assert!(!widget.focusable() || widget.semantics().is_some() || silent.contains(&kind), "{kind}");
	}
}

#[test]
fn widgets_tell_their_name_and_value() {
	let mut tree = UiTree::new();
	let button = tree.insert_root(Button { label: "Save".into(), ..Button::default() });
	assert_eq!(tree.semantics(button).unwrap().name, "Save");
	tree.set_accessible_name(button, "Save the file");
	assert_eq!(tree.semantics(button).unwrap().name, "Save the file");

	let mut combo = ComboBox::default();
	combo.items = vec!["One".into(), "Two".into()];
	combo.selected = Some(1);
	let combo = tree.insert_root(combo);
	assert_eq!(tree.semantics(combo).unwrap().value.as_deref(), Some("Two"));

	let mut tip = Tooltip::default();
	tip.text = "Delete".into();
	let tip = tree.insert_root(tip);
	let icon = tree.insert_child(tip, IconButton::default());
	assert_eq!(tree.semantics(icon).unwrap().name, "Delete", "an icon is called what its tooltip says");
}

#[test]
fn a_password_is_not_told() {
	let mut edit = Edit::default();
	edit.password = true;
	edit.editor.set_text("1234");
	let mut tree = UiTree::new();
	let edit = tree.insert_root(edit);
	let semantics = tree.semantics(edit).unwrap();
	assert_eq!((semantics.role, semantics.value), (Role::PasswordField, None));
}
