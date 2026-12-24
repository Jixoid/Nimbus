// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


//! A notes application: a list, two text fields, a menu whose shortcuts work, and a dialog.
//! `cargo run --example notes -- [file]`

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use nimbus::core::{Application, MethodTable, ObjectID, UiTree, WidgetRegistry, Window};
use nimbus::except::*;
use nimbus::math::Color;
use nimbus::theme::{Monet, Theme};
use nimbus::ui::{Button, Dialog, Edit, HBox, TextArea, Toast, ToastKind, TreeItem, TreeView};


#[derive(Clone, Default)]
struct Note {
	title: String,
	body: String,
}

#[derive(Copy, Clone)]
struct Ids {
	root: ObjectID,
	search: ObjectID,
	list: ObjectID,
	title: ObjectID,
	body: ObjectID,
}

struct Notes {
	file: PathBuf,
	notes: Vec<Note>,
	current: usize,
	search: String,
	ids: Option<Ids>,
}

type Shared = Arc<Mutex<Notes>>;

impl Notes {
	const SEPARATOR: &str = "\n\u{c}\n";

	fn open(file: PathBuf) -> Self {
		let text = std::fs::read_to_string(&file).unwrap_or_else(|_| "Welcome\nCtrl+N makes a note, Ctrl+S saves all of them.".to_string());
		let read = |text: &str| {
			let (title, body) = text.split_once('\n').unwrap_or((text, ""));
			Note {
				title: title.to_string(),
				body: body.to_string(),
			}
		};
		Self {
			file,
			notes: text.split(Self::SEPARATOR).map(read).collect(),
			current: 0,
			search: String::new(),
			ids: None,
		}
	}

	fn save(&self, tree: &mut UiTree) {
		let notes: Vec<String> = self.notes.iter().map(|n| format!("{}\n{}", n.title, n.body)).collect();
		let toast = match std::fs::write(&self.file, notes.join(Self::SEPARATOR)) {
			Ok(()) => Toast::builder()
				.message(format!("Saved to {}", self.file.display()))
				.kind(ToastKind::Success),
			Err(e) => Toast::builder().message(format!("Not saved: {e}")).kind(ToastKind::Error),
		};
		toast.show(tree);
	}

	fn show_list(&self, tree: &mut UiTree) {
		let Some(list) = self.ids.and_then(|ids| tree.get_widget_mut::<TreeView>(ids.list)) else {
			return;
		};
		let search = self.search.to_lowercase();
		let matches = |n: &Note| n.title.to_lowercase().contains(&search) || n.body.to_lowercase().contains(&search);
		let found: Vec<usize> = (0..self.notes.len()).filter(|&i| matches(&self.notes[i])).collect();
		list.items = found
			.iter()
			.map(|&i| {
				let title = &self.notes[i].title;
				TreeItem::new(if title.is_empty() { "Untitled" } else { title }).with_id(i.to_string())
			})
			.collect();
		list.selected = found.iter().position(|&i| i == self.current).map(|i| vec![i]);
		tree.needs_layout = true;
	}

	fn show_note(&self, tree: &mut UiTree) {
		let (Some(ids), Some(note)) = (self.ids, self.notes.get(self.current)) else {
			return;
		};
		if let Some(title) = tree.get_widget_mut::<Edit>(ids.title) {
			title.editor.set_text(note.title.as_str());
		}
		if let Some(body) = tree.get_widget_mut::<TextArea>(ids.body) {
			body.set_text(note.body.as_str());
		}
		self.show_list(tree);
	}
}

fn menu(shared: &Shared, tree: &mut UiTree, action: &str) {
	let mut notes = shared.lock().unwrap();
	let Some(ids) = notes.ids else { return };
	match action {
		"new" => {
			notes.notes.push(Note::default());
			notes.current = notes.notes.len() - 1;
			notes.show_note(tree);
			tree.set_focus(Some(ids.title));
		}
		"save" => notes.save(tree),
		"delete" => ask_delete(shared, tree, ids.root),
		"find" => tree.set_focus(Some(ids.search)),
		"larger" | "smaller" => {
			if let Some(body) = tree.get_widget_mut::<TextArea>(ids.body) {
				body.font_size = (body.font_size + if action == "larger" { 1.0 } else { -1.0 }).clamp(10.0, 32.0);
			}
		}
		_ => {}
	}
}

fn ask_delete(shared: &Shared, tree: &mut UiTree, root: ObjectID) {
	let dialog = Dialog::builder()
		.title("Delete this note?")
		.open(true)
		.closable(true)
		.width(320.0)
		.build();
	let dialog = tree.insert_overlay(root, dialog);
	let buttons = tree.insert_child(dialog, HBox::builder().spacing(12.0).background(Color::TRANSPARENT).build());

	let close = tree.task_queue();
	let cancel = Button::builder().label("Keep").on_click(move || {
		close.push_tree(move |tree| tree.remove(dialog));
	});
	let (delete, shared) = (tree.task_queue(), shared.clone());
	let confirm = Button::builder().label("Delete").on_click(move || {
		let shared = shared.clone();
		delete.push_tree(move |tree| {
			tree.remove(dialog);
			let mut notes = shared.lock().unwrap();
			let current = notes.current;
			notes.notes.remove(current);
			if notes.notes.is_empty() {
				notes.notes.push(Note::default());
			}
			notes.current = current.min(notes.notes.len() - 1);
			notes.show_note(tree);
		});
	});
	let cancel = tree.insert_child(buttons, cancel.build());
	tree.insert_child(buttons, confirm.build());
	tree.set_focus(Some(cancel));
}

fn main() {
	nimbus::except::start();
	nimbus::ui::register_widgets(&mut WidgetRegistry::global().write().unwrap());

	let file = std::env::args().nth(1).unwrap_or_else(|| "notes.txt".to_string());
	let shared: Shared = Arc::new(Mutex::new(Notes::open(file.into())));

	let monet = Monet::from_system().unwrap_or_else(|| Monet::from_seed(Color::from_oklch(0.675, 0.138, 65.0), true));
	let mut app = Application::new(Theme {
		elevation: Default::default(),
		radius: Default::default(),
		stroke: Default::default(),
		monet,
	});
	let theme = app.theme;
	let handle = app.create_window(Window::new("Notes", 760, 520));
	let window = app.window_mut(handle).unwrap();
	let tasks = window.task_queue();

	let mut events = MethodTable::new();
	let on_change = |change: fn(&mut Notes, String)| {
		let (shared, tasks) = (shared.clone(), tasks.clone());
		move |text: String| {
			let shared = shared.clone();
			tasks.push_tree(move |tree| {
				let mut notes = shared.lock().unwrap();
				change(&mut notes, text);
				notes.show_list(tree);
			});
		}
	};
	events.register("OnSearch", on_change(|notes, text| notes.search = text));
	events.register(
		"OnTitle",
		on_change(|notes, text| {
			let current = notes.current;
			notes.notes[current].title = text;
		}),
	);
	events.register(
		"OnBody",
		on_change(|notes, text| {
			let current = notes.current;
			notes.notes[current].body = text;
		}),
	);
	let (state, queue) = (shared.clone(), tasks.clone());
	events.register("OnSelect", move |id: String, _label: String| {
		let state = state.clone();
		queue.push_tree(move |tree| {
			let mut notes = state.lock().unwrap();
			notes.current = id.parse().unwrap_or(0);
			notes.show_note(tree);
		});
	});
	let state = shared.clone();
	events.register("OnMenu", move |action: String, _menu: String| {
		let state = state.clone();
		tasks.push_tree(move |tree| menu(&state, tree, &action));
	});

	let tree = window.tree_mut();
	let scene = nimbus::qdl::load_into_tree(include_str!("main.qdl"), tree, &theme, &events).expect("main.qdl");
	let id = |name: &str| scene.find(name).expect(name);
	{
		let mut notes = shared.lock().unwrap();
		notes.ids = Some(Ids {
			root: scene.root_id,
			search: id("search"),
			list: id("list"),
			title: id("title"),
			body: id("body"),
		});
		notes.show_note(tree);
	}
	tree.set_focus(Some(id("body")));

	if let Err(e) = app.run() {
		nimbus_error!("Application exited with error: {}", e);
	}
}
