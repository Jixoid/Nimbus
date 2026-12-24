// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın

//! A small notes application, used the way a person uses it.

use std::cell::RefCell;
use std::rc::Rc;

use nimbus_core::{ButtonState, InputEvent, MouseButton, ObjectID, Shortcut, UiTree};
use nimbus_math::Vec2;
use nimbus_ui::*;

struct Notes {
	tree: UiTree,
	title: ObjectID,
	search: ObjectID,
	save: ObjectID,
	list: ObjectID,
	log: Rc<RefCell<Vec<String>>>,
}

impl Notes {
	fn open() -> Self {
		let mut tree = UiTree::new();
		let log = Rc::new(RefCell::new(Vec::new()));
		let logger = |name: &'static str| {
			let log = log.clone();
			move |v: String| log.borrow_mut().push(format!("{name} {v}"))
		};
		let root = tree.insert_root(VBox::builder().spacing(8.0).padding(8.0).build());
		let file = vec![
			PopupItem::builder().text("Save").action("save").shortcut("Ctrl+S").build(),
			PopupItem::builder().text("Find").action("find").shortcut("Ctrl+F").build(),
			PopupItem::builder().text("Copy").action("copy").shortcut("Ctrl+C").build(),
			PopupItem::builder().text("Paste").action("paste").shortcut("Ctrl+V").build(),
		];
		tree.insert_child(root, MenuBar::builder().menu("File", file).on_action(logger("menu")).build());
		let title = tree.insert_child(
			root,
			Edit::builder()
				.title("Title")
				.text("hello world")
				.on_changed(logger("title"))
				.build(),
		);
		let search = tree.insert_child(root, Edit::builder().title("Search").build());
		let save = tree.insert_child(root, Button::builder().label("Save").on_click(logger("button")).build());
		let items = ["One", "Two", "Three"].map(TreeItem::new).to_vec();
		let list = tree.insert_child(root, TreeView::builder().items(items).build());
		tree.layout_all(Vec2::new(480.0, 640.0));
		Self {
			tree,
			title,
			search,
			save,
			list,
			log,
		}
	}

	fn center(&self, id: ObjectID) -> Vec2<f32> {
		let b = self.tree.bounds(id);
		Vec2::new(b.x() + b.width() * 0.5, b.y() + b.height() * 0.5)
	}

	fn click_with(&mut self, id: ObjectID, button: MouseButton) {
		self.click_at(self.center(id), button);
	}

	fn click_at(&mut self, at: Vec2<f32>, button: MouseButton) {
		self.tree.dispatch_pointer_move(at);
		self.tree.dispatch_pointer_button(button, ButtonState::Pressed, at);
		self.tree.dispatch_pointer_button(button, ButtonState::Released, at);
	}

	fn click(&mut self, id: ObjectID) {
		self.click_with(id, MouseButton::Left);
	}

	fn key(&mut self, name: &str, text: Option<&str>, pressed: bool) {
		let event = InputEvent::Key {
			key_name: name.into(),
			text: text.map(Into::into),
			pressed,
		};
		self.tree.dispatch_key(&event);
	}

	/// `Ctrl+Shift+ArrowLeft`, `a`.
	fn press(&mut self, keys: &str) {
		let keys: Vec<&str> = keys.split('+').collect();
		let (key, modifiers) = keys.split_last().unwrap();
		for m in modifiers {
			self.key(if *m == "Ctrl" { "Control" } else { m }, None, true);
		}
		self.key(key, (key.chars().count() == 1).then_some(key), true);
		self.key(key, None, false);
		for m in modifiers {
			self.key(if *m == "Ctrl" { "Control" } else { m }, None, false);
		}
	}

	/// Opens the menu with the pointer and chooses the item `index`.
	fn choose(&mut self, index: usize) {
		let bar = self.tree.bounds(self.tree.children(self.tree.roots[0])[0]);
		self.click_at(Vec2::new(bar.x() + 20.0, bar.y() + bar.height() * 0.5), MouseButton::Left);
		for _ in 0..=index {
			self.press("ArrowDown");
		}
		self.press("Enter");
	}

	fn text(&self, id: ObjectID) -> String {
		self.tree.get_widget::<Edit>(id).unwrap().text().to_string()
	}

	fn selected(&self, id: ObjectID) -> String {
		self.tree.get_widget::<Edit>(id).unwrap().editor.selected_text().to_string()
	}
}

#[test]
fn shift_and_ctrl_select() {
	let mut app = Notes::open();
	app.click(app.title);
	app.press("End");
	app.press("Shift+ArrowLeft");
	assert_eq!(app.selected(app.title), "d");
	app.press("Ctrl+Shift+ArrowLeft");
	assert_eq!(app.selected(app.title), "world");
	app.press("Ctrl+a");
	assert_eq!(app.selected(app.title), "hello world");
}

#[test]
fn a_ctrl_combination_types_nothing() {
	let mut app = Notes::open();
	app.click(app.title);
	app.press("Ctrl+b");
	assert_eq!(app.text(app.title), "hello world");
}

#[test]
fn copy_and_paste_between_fields() {
	let mut app = Notes::open();
	app.click(app.title);
	app.press("Ctrl+a");
	app.press("Ctrl+c");
	app.click(app.search);
	app.press("Ctrl+v");
	assert_eq!(app.text(app.search), "hello world");
}

#[test]
fn undo() {
	let mut app = Notes::open();
	app.click(app.title);
	app.press("End");
	app.press("x");
	app.press("Ctrl+z");
	assert_eq!(app.text(app.title), "hello world");
}

#[test]
fn tab_walks_the_fields() {
	let mut app = Notes::open();
	app.click(app.title);
	app.press("Tab");
	assert_eq!(app.tree.focused_node, Some(app.search));
	app.press("Shift+Tab");
	assert_eq!(app.tree.focused_node, Some(app.title));
}

#[test]
fn enter_presses_the_focused_button() {
	let mut app = Notes::open();
	app.click(app.save);
	app.press("Enter");
	app.press(" ");
	assert_eq!(app.log.borrow().len(), 3);
}

#[test]
fn only_the_left_button_clicks() {
	let mut app = Notes::open();
	app.click_with(app.save, MouseButton::Right);
	app.click_with(app.save, MouseButton::Middle);
	assert!(app.log.borrow().is_empty());
}

#[test]
fn a_menu_shortcut_works() {
	let mut app = Notes::open();
	app.click(app.title);
	app.press("Ctrl+s");
	assert_eq!(*app.log.borrow(), ["menu save"]);
	app.press("Ctrl+x");
	assert_eq!(app.log.borrow().len(), 1);
}

#[test]
fn arrows_move_in_the_list() {
	let mut app = Notes::open();
	app.click(app.list);
	let before = app.tree.get_widget::<TreeView>(app.list).unwrap().selected.clone();
	app.press("ArrowDown");
	let after = app.tree.get_widget::<TreeView>(app.list).unwrap().selected.clone();
	assert_ne!(before, after);
}

#[test]
fn a_double_click_selects_the_word() {
	let mut app = Notes::open();
	app.click(app.title);
	app.click(app.title);
	assert!(["hello", "world"].contains(&app.selected(app.title).as_str()));
	app.click(app.title);
	assert_eq!(app.selected(app.title), "hello world");
}

#[test]
fn tab_selects_the_field_it_enters() {
	let mut app = Notes::open();
	app.press("Tab");
	assert_eq!(app.tree.focused_node, Some(app.title));
	app.press("x");
	assert_eq!(app.text(app.title), "x");
}

#[test]
fn undo_goes_back_step_by_step() {
	let mut app = Notes::open();
	app.click(app.title);
	app.press("Ctrl+a");
	for key in ["a", "b"] {
		app.press(key);
	}
	app.press("Ctrl+z");
	assert_eq!(app.text(app.title), "hello world");
	app.press("Ctrl+Shift+z");
	assert_eq!(app.text(app.title), "ab");
}

#[test]
fn a_note_of_many_lines() {
	let mut app = Notes::open();
	let root = app.tree.roots[0];
	let body = app.tree.insert_child(root, TextArea::builder().build());
	app.tree.layout_all(Vec2::new(480.0, 640.0));
	app.click(body);
	for key in ["a", "b", "c"] {
		app.press(key);
	}
	app.press("Enter");
	app.press("d");
	app.press("ArrowUp");
	app.press("x");
	app.press("Ctrl+End");
	app.press("Shift+ArrowUp");
	let area = app.tree.get_widget::<TextArea>(body).unwrap();
	assert_eq!(area.text(), "axbc\nd");
	assert_eq!(area.editor.selected_text(), "xbc\nd");
	app.press("Tab");
	assert_ne!(app.tree.focused_node, Some(body));
}

#[test]
fn a_dialog_takes_the_keyboard() {
	let mut app = Notes::open();
	let root = app.tree.roots[0];
	let dialog = app
		.tree
		.insert_overlay(root, Dialog::builder().title("Delete?").open(true).closable(true).build());
	let confirm = app.tree.insert_child(dialog, Button::builder().label("Delete").build());
	app.tree.layout_all(Vec2::new(480.0, 640.0));
	app.press("Tab");
	assert_eq!(app.tree.focused_node, Some(confirm));
	app.press("Tab");
	assert_eq!(app.tree.focused_node, Some(confirm));
	app.press("Ctrl+s");
	assert!(app.log.borrow().is_empty());
	app.press("Escape");
	assert!(!app.tree.get_widget::<Dialog>(dialog).unwrap().open);
}

#[test]
fn a_menu_by_keyboard_gives_the_focus_back() {
	let mut app = Notes::open();
	let bar = app.tree.children(app.tree.roots[0])[0];
	app.click(app.title);
	let b = app.tree.bounds(bar);
	let file = Vec2::new(b.x() + 20.0, b.y() + b.height() * 0.5);
	app.click_at(file, MouseButton::Left);
	assert_ne!(app.tree.focused_node, Some(app.title));
	app.press("ArrowDown");
	app.press("ArrowDown");
	app.press("Enter");
	assert_eq!(*app.log.borrow(), ["menu find"]);
	assert_eq!(app.tree.focused_node, Some(app.title));
}

#[test]
fn shortcuts_of_a_node_work_inside_it() {
	let mut app = Notes::open();
	let hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
	for (owner, add) in [(Some(app.list), 1), (None, 10)] {
		let hits = hits.clone();
		let task = move || {
			hits.fetch_add(add, std::sync::atomic::Ordering::Relaxed);
		};
		app.tree.shortcuts.register(owner, Shortcut::parse("Delete").unwrap(), task);
	}
	app.click(app.list);
	app.press("Delete");
	app.click(app.save);
	app.press("Delete");
	app.click(app.title);
	app.press("Delete");
	assert_eq!(hits.load(std::sync::atomic::Ordering::Relaxed), 11);
}

#[test]
fn a_number_field() {
	let mut app = Notes::open();
	let root = app.tree.roots[0];
	let number = app
		.tree
		.insert_child(root, FloatSpinBox::builder().value(1.5).min(-10.0).max(10.0).decimals(2).build());
	app.tree.layout_all(Vec2::new(480.0, 640.0));
	let value = |app: &Notes| app.tree.get_widget::<FloatSpinBox>(number).unwrap().value;
	app.tree.set_focus(Some(number));
	for key in ["-", "2", ",", "2", "5", "x"] {
		app.press(key);
	}
	assert_eq!(value(&app), -2.25);
	app.press("Escape");
	assert_eq!(value(&app), 1.5);
	app.press("Ctrl+s");
	assert_eq!(*app.log.borrow(), ["menu save"]);
}

#[test]
fn a_hidden_field_scrolls_into_view() {
	let mut tree = UiTree::new();
	let scroll = tree.insert_root(ScrollView::builder().build());
	let list = tree.insert_child(scroll, VBox::builder().build());
	for _ in 0..30 {
		tree.insert_child(list, Edit::builder().build());
	}
	tree.layout_all(Vec2::new(200.0, 200.0));
	tree.focus_next(false);
	assert!(tree.get_widget::<ScrollView>(scroll).unwrap().scroll_y.target_offset() > 900.0);
}

#[test]
fn menu_items_act_on_the_focused_field() {
	let mut app = Notes::open();
	app.click(app.title);
	app.press("Ctrl+a");
	app.choose(2);
	app.click(app.search);
	app.choose(3);
	assert_eq!(app.text(app.search), "hello world");
	assert_eq!(app.tree.focused_node, Some(app.search));
	assert!(app.log.borrow().is_empty());
	app.choose(0);
	app.click(app.list);
	app.choose(2);
	assert_eq!(*app.log.borrow(), ["menu save", "menu copy"]);
}

#[test]
fn a_narrow_label_keeps_its_width() {
	let mut tree = UiTree::new();
	let label = tree.insert_root(Text::builder().text("a text that is far too long for its place").build());
	tree.layout_all(Vec2::new(80.0, 40.0));
	assert_eq!(tree.bounds(label).width(), 80.0);
}
