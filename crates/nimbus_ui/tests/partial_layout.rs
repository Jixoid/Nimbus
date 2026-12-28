// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


//! A layout of what changed has to end like a layout of everything.

use nimbus_core::{ButtonState, InputEvent, MouseButton, ObjectID, UiTree, WidgetRegistry};
use nimbus_math::{Insets, Rect, Vec2};
use nimbus_ui::{Collapsible, HBox, Text, VBox};


const WINDOW: Rect<f32> = Rect { min: Vec2 { x: 0.0, y: 0.0 }, max: Vec2 { x: 700.0, y: 2600.0 } };

/// The same numbers every time.
struct Random(u64);

impl Random {
	fn below(&mut self, end: usize) -> usize {
		self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
		(self.0 >> 33) as usize % end
	}
}

fn text(text: &str) -> Text {
	Text { text: text.into(), wrap: true, ..Text::default() }
}

/// All widgets that can be made by name, in rows and in parts that open and close.
fn everything() -> UiTree {
	let mut registry = WidgetRegistry::new();
	nimbus_ui::register_widgets(&mut registry);
	let doc = include_str!("../../../docs/qdl.md");
	let widgets = doc.split_once("\n## Widgets\n").unwrap().1;

	let mut tree = UiTree::new();
	let page = tree.insert_root(VBox::default());
	for part in widgets.split("\n### `").skip(1) {
		let kind = part.split_once('`').unwrap().0;
		// These cover the others until they are closed.
		if ["Dialog", "Popup", "BottomSheet", "ToastHost"].contains(&kind) {
			continue;
		}
		let mut part = Collapsible::default();
		part.title = kind.into();
		part.open = true;
		let part = tree.insert_child(page, part);
		let row = tree.insert_child(part, HBox::default());
		tree.insert_child(row, text(kind));
		let widget = tree.insert_child_boxed(row, registry.create(kind).unwrap());
		tree.insert_child(widget, text("Something that is long enough to need more than a line in a narrow place"));
	}
	tree
}

fn bounds(tree: &UiTree) -> Vec<(ObjectID, &'static str, Rect<f32>)> {
	tree.nodes.iter().map(|(id, node)| (id, tree.widgets[id].as_ref().unwrap().name(), node.bounds)).collect()
}

#[test]
fn a_partial_layout_ends_like_a_whole_one() {
	let mut tree = everything();
	let mut random = Random(7);
	tree.layout_in_window(WINDOW, Insets::ZERO, false);
	tree.needs_layout = false;
	let mut partial = 0;
	for step in 0..20000 {
		let at = Vec2::new(random.below(700) as f32, random.below(2600) as f32);
		let what = random.below(8);
		match what {
			0 | 1 => {
				tree.dispatch_pointer_move(at);
			}
			2..=4 => {
				tree.dispatch_pointer_move(at);
				tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Pressed, at);
				tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Released, at);
			}
			5 => {
				tree.dispatch_pointer_scroll(at, Vec2::new(0.0, random.below(400) as f32 - 200.0));
			}
			6 => {
				tree.focus_next(true);
			}
			_ => {
				let key = ["ArrowDown", "ArrowRight", "Enter", "Space", "Home", "a"][random.below(6)];
				let event = |pressed| InputEvent::Key { key_name: key.into(), text: None, pressed };
				tree.dispatch_key(&event(true));
				tree.dispatch_key(&event(false));
			}
		}
		if !tree.wants_layout() {
			continue;
		}
		// Time goes on between two layouts, so nothing may move with it. Drawing would ask for these, too.
		for id in bounds(&tree).into_iter().map(|(id, ..)| id) {
			if tree.get_widget::<Collapsible>(id).is_some_and(|part| part.progress.is_animating()) {
				let progress = &mut tree.get_widget_mut::<Collapsible>(id).unwrap().progress;
				progress.snap_to(*progress.target());
			}
		}
		partial += usize::from(!tree.needs_layout);
		tree.update_layout(WINDOW, Insets::ZERO, false);
		let after = bounds(&tree);
		tree.layout_in_window(WINDOW, Insets::ZERO, false);
		for (partly, whole) in after.iter().zip(bounds(&tree)) {
			let is_same = (partly.2.min - whole.2.min).length() < 0.01 && (partly.2.max - whole.2.max).length() < 0.01;
			assert!(is_same, "step {step}, event {what}: {partly:?} should be {whole:?}");
		}
	}
	assert!(partial > 300, "only {partial} partial layouts were tried");
}

#[test]
fn what_an_application_changes_is_laid_out() {
	let mut tree = UiTree::new();
	let root = tree.insert_root(VBox::default());
	let label = tree.insert_child(root, Text { text: "a".into(), ..Text::default() });
	let below = tree.insert_child(root, Text::default());
	tree.update_layout(WINDOW, Insets::ZERO, false);
	assert!(!tree.wants_layout());
	let before = tree.bounds(below).min.y;
	// Nothing asks for a layout, but one that is made for another reason finds the change.
	tree.get_widget_mut::<Text>(label).unwrap().font_size *= 3.0;
	tree.update_layout(WINDOW, Insets::ZERO, false);
	assert!(tree.bounds(below).min.y > before);
}
