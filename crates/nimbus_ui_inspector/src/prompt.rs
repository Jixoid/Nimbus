// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::sync::{Arc, Mutex};

use nimbus_core::{Anchor, ObjectID, UiTree};
use nimbus_math::Color;
use nimbus_theme::{DColor, MonetRole};
use nimbus_ui::{Button, ButtonVariant, Dialog, Edit, HBox, Spacer, Text, VBox};


/// A question in a dialog.
pub struct Prompt {
	pub title: String,
	/// Text above the buttons.
	pub message: String,
	/// The initial text of the input field; `None` for a question without one.
	pub input: Option<String>,
	/// The text of the button that accepts.
	pub ok: String,
}

/// Asks for a text or for a yes; `on_ok` gets the text (empty without an input field).
pub fn open_prompt(tree: &mut UiTree, prompt: Prompt, on_ok: impl Fn(String) + Send + Sync + 'static) {
	let Some(&root_id) = tree.roots.first() else {
		return;
	};
	let dialog_slot: Arc<Mutex<Option<ObjectID>>> = Arc::new(Mutex::new(None));
	let close = {
		let (tasks, slot) = (tree.task_queue.clone(), Arc::clone(&dialog_slot));
		Arc::new(move || {
			let open = slot.lock().unwrap().take();
			if let Some(id) = open {
				tasks.push_tree(move |tree| {
					tree.remove(id);
					tree.needs_layout = true;
					tree.needs_redraw = true;
				});
			}
			open.is_some()
		})
	};
	let on_close = Arc::clone(&close);
	let dlg_id = tree.insert_overlay(
		root_id,
		Dialog::builder()
			.title(prompt.title)
			.open(true)
			.closable(true)
			.close_on_backdrop(true)
			.width(460.0)
			.spacing(12.0)
			.padding(18.0)
			.on_close(move || {
				on_close();
			})
			.build(),
	);
	*dialog_slot.lock().unwrap() = Some(dlg_id);

	let body = tree.insert_child(dlg_id, VBox::builder().spacing(12.0).color(Color::TRANSPARENT).build());
	tree.set_anchor(body, Some(Anchor::TopFill));
	for line in prompt.message.lines() {
		tree.insert_child(body, Text::builder().text(line).font_size(12.5).color(DColor::from(MonetRole::OnSurfaceVariant)).build());
	}
	let text = Arc::new(Mutex::new(prompt.input.clone().unwrap_or_default()));
	let accept = {
		let (text, close) = (Arc::clone(&text), Arc::clone(&close));
		Arc::new(move || {
			if close() {
				on_ok(text.lock().unwrap().trim().to_string());
			}
		})
	};
	let mut focus = None;
	if let Some(input) = prompt.input {
		let on_enter = Arc::clone(&accept);
		let mut edit = Edit::builder()
			.text(input)
			.on_changed(move |new: String| *text.lock().unwrap() = new)
			.on_enter(move || on_enter())
			.build();
		edit.editor.select_all();
		let edit = tree.insert_child(body, edit);
		tree.set_anchor(edit, Some(Anchor::TopFill));
		focus = Some(edit);
	}

	let actions = tree.insert_child(body, HBox::builder().spacing(8.0).color(Color::TRANSPARENT).build());
	tree.set_anchor(actions, Some(Anchor::TopFill));
	let spacer = tree.insert_child(actions, Spacer::default());
	tree.set_anchor(spacer, Some(Anchor::Fill));
	tree.insert_child(
		actions,
		Button::builder()
			.text(nimbus_i18n::own("nimbus-cancel", "Cancel"))
			.variant(ButtonVariant::Outlined)
			.on_click(move || {
				close();
			})
			.build(),
	);
	let ok = tree.insert_child(actions, Button::builder().text(prompt.ok).on_click(move || accept()).build());
	tree.set_focus(Some(focus.unwrap_or(ok)));
	tree.needs_layout = true;
	tree.needs_redraw = true;
}
