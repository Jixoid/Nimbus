// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


//! Selecting text with a finger: the handles at the ends of the selection, and the panel of the system.


use std::time::{Duration, Instant};

use nimbus_math::{Rect, Vec2};
use nimbus_platform::text_panel::{TextAction, TextPanel, set_text_panel, vibrate_for_hold};
use nimbus_render2d::{Canvas2D, RectShape};
use nimbus_theme::{MonetRole, Theme};

use crate::event::InputEvent;
use crate::id::ObjectID;
use crate::shortcut::{Modifiers, Shortcut};
use crate::tree::{TOUCH_HOLD_TIME, UiTree};
use crate::window::{TouchGesture, Window};


const HANDLE_SIZE: f32 = 20.0;
const HANDLE_REACH: f32 = 12.0;
/// The handle of a caret is not in the way for longer.
const CARET_HANDLE_TIME: Duration = Duration::from_secs(4);
/// How often a finger beside the text moves the selection on.
const EDGE_REPEAT_TIME: Duration = Duration::from_millis(60);
const TAP_DISTANCE: f32 = 8.0;
/// How far beside the text a tap still belongs to it.
const TEXT_MARGIN: f32 = 12.0;


/// The selection of a focused text field, for the handles and the commands that a finger needs.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct TextSelection {
	/// The place of a caret before the first selected character.
	pub start: Rect<f32>,
	/// The place of a caret behind the last one.
	pub end: Rect<f32>,
	/// Where text shows.
	pub area: Rect<f32>,
	/// Nothing is selected.
	pub is_caret: bool,
	pub is_all: bool,
	pub is_empty: bool,
	/// Not a password.
	pub can_copy: bool,
	pub can_edit: bool,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TextHandle {
	Caret,
	Start,
	End,
}

impl TextSelection {
	fn handles(&self) -> impl Iterator<Item = (TextHandle, Rect<f32>)> {
		let handles = match self.is_caret {
			true => [(TextHandle::Caret, self.end), (TextHandle::Caret, self.end)],
			false => [(TextHandle::Start, self.start), (TextHandle::End, self.end)],
		};
		let area = self.area;
		let is_shown = move |bar: &Rect<f32>| {
			let at = bar.center();
			at.x >= area.min.x - 2.0 && at.x <= area.max.x + 2.0 && at.y >= area.min.y && at.y <= area.max.y
		};
		let count = if self.is_empty { 0 } else { 2 - usize::from(self.is_caret) };
		handles.into_iter().take(count).filter(move |(_, bar)| is_shown(bar))
	}

	fn handle_at(&self, point: Vec2<f32>) -> Option<(TextHandle, Rect<f32>)> {
		let distance = |handle: &(TextHandle, Rect<f32>)| (handle_rect(handle.0, handle.1).center() - point).length();
		self
			.handles()
			.filter(|(handle, bar)| {
				let rect = handle_rect(*handle, *bar);
				let reach = Vec2::new(HANDLE_REACH, HANDLE_REACH);
				// Not over the text, which is tapped too.
				Rect::from_min_max(Vec2::new(rect.min.x - HANDLE_REACH, bar.max.y - 2.0), rect.max + reach).contains_point(point)
			})
			.min_by(|a, b| distance(a).total_cmp(&distance(b)))
	}
}

fn handle_rect(handle: TextHandle, bar: Rect<f32>) -> Rect<f32> {
	let (x, y) = match handle {
		TextHandle::Caret => (bar.center().x - HANDLE_SIZE * 0.5, bar.max.y + 4.0),
		TextHandle::Start => (bar.center().x - HANDLE_SIZE, bar.max.y),
		TextHandle::End => (bar.center().x, bar.max.y),
	};
	Rect::new(x, y, HANDLE_SIZE, HANDLE_SIZE)
}

struct Dragged {
	handle: TextHandle,
	from: Vec2<f32>,
	/// From the finger to the text that it moves.
	offset: Vec2<f32>,
	has_moved: bool,
}

pub(crate) struct TextTools {
	/// The field that a finger selected text in.
	owner: Option<ObjectID>,
	has_panel: bool,
	since: Instant,
	dragged: Option<Dragged>,
	repeated: Instant,
	shown: Option<TextPanel>,
}

impl Default for TextTools {
	fn default() -> Self {
		let now = Instant::now();
		Self { owner: None, has_panel: false, since: now, dragged: None, repeated: now, shown: None }
	}
}

impl TextTools {
	pub(crate) fn hide(&mut self) {
		(self.owner, self.has_panel) = (None, false);
	}

	fn show(&mut self, owner: Option<ObjectID>, has_panel: bool) {
		(self.owner, self.has_panel, self.since) = (owner, has_panel, Instant::now());
	}

	fn selection(&self, tree: &UiTree) -> Option<TextSelection> {
		self.owner.filter(|id| tree.focused_node == Some(*id))?;
		tree.text_selection()
	}

	pub(crate) fn draw(&self, tree: &UiTree, canvas: &mut Canvas2D, theme: &Theme) {
		let Some(selection) = self.selection(tree) else { return };
		let color = theme.monet[MonetRole::Primary];
		for (handle, bar) in selection.handles() {
			let rect = handle_rect(handle, bar);
			let round = HANDLE_SIZE * 0.5;
			let radii = match handle {
				TextHandle::Caret => [round; 4],
				TextHandle::Start => [round, 0.0, round, round],
				TextHandle::End => [0.0, round, round, round],
			};
			if handle == TextHandle::Caret {
				let stem = Rect::new(bar.center().x - 1.0, bar.max.y - 1.0, 2.0, rect.min.y - bar.max.y + 3.0);
				canvas.draw(RectShape::new(stem, color));
			}
			canvas.draw(RectShape::new(rect, color).radius4(radii));
		}
	}
}

impl Window {
	/// Whether a finger that comes down at `position` takes a handle.
	pub(crate) fn grab_handle(&mut self, position: Vec2<f32>) -> bool {
		let grabbed = self.text_tools.selection(&self.tree).and_then(|s| s.handle_at(position));
		if let Some((handle, bar)) = grabbed {
			let offset = bar.center() - position;
			self.text_tools.dragged = Some(Dragged { handle, from: position, offset, has_moved: false });
		}
		grabbed.is_some()
	}

	pub(crate) fn drag_handle(&mut self, position: Vec2<f32>) -> bool {
		let Some(dragged) = &mut self.text_tools.dragged else { return false };
		dragged.has_moved |= (position - dragged.from).length() >= TAP_DISTANCE;
		if !dragged.has_moved {
			return false;
		}
		let event = InputEvent::MoveTextHandle { handle: dragged.handle, position: position + dragged.offset };
		self.text_tools.repeated = Instant::now();
		self.tree.dispatch_key(&event)
	}

	/// A tap on a handle shows or hides the panel.
	pub(crate) fn drop_handle(&mut self) {
		let Some(dragged) = self.text_tools.dragged.take() else { return };
		let has_panel = match dragged.has_moved {
			true => dragged.handle != TextHandle::Caret,
			false => !self.text_tools.has_panel,
		};
		self.text_tools.show(self.text_tools.owner, has_panel);
		self.tree.needs_redraw = true;
	}

	/// After a finger or a pen that came down at `position` was lifted from `target`. A field may have other parts than
	/// its text.
	pub(crate) fn show_text_tools(&mut self, target: Option<ObjectID>, position: Option<Vec2<f32>>, is_finger: bool, has_panel: bool) {
		let margin = Vec2::new(TEXT_MARGIN, TEXT_MARGIN);
		let is_on = |area: Rect<f32>| position.is_none_or(|at| Rect::from_min_max(area.min - margin, area.max + margin).contains_point(at));
		let selection = self.tree.text_selection().filter(|s| target == self.tree.focused_node && is_on(s.area));
		match selection {
			Some(selection) if is_finger || has_panel || !selection.is_caret => self.text_tools.show(target, has_panel),
			_ => self.text_tools.hide(),
		}
		self.tree.needs_redraw = true;
	}

	/// What was chosen in the panel, or `None` when the system closed it.
	pub(crate) fn run_text_action(&mut self, action: Option<TextAction>) {
		let key = match action {
			Some(TextAction::Cut) => "x",
			Some(TextAction::Copy) => "c",
			Some(TextAction::Paste) => "v",
			Some(TextAction::SelectAll) => "a",
			None => {
				self.text_tools.has_panel = false;
				return;
			}
		};
		let is_mac = cfg!(target_os = "macos");
		let command = Modifiers { ctrl: !is_mac, super_key: is_mac, ..Modifiers::default() };
		self.tree.command_text_input(&Shortcut::new(command, key));
		match action {
			Some(TextAction::SelectAll) => self.text_tools.show(self.tree.focused_node, true),
			Some(TextAction::Copy) => {
				let to_end = InputEvent::Key { key_name: "ArrowRight".into(), text: None, pressed: true };
				self.tree.dispatch_key(&to_end);
				self.text_tools.hide();
			}
			_ => self.text_tools.hide(),
		}
		self.tree.needs_redraw = true;
	}

	fn is_beside_text(&self) -> bool {
		let offset = self.text_tools.dragged.as_ref().map_or(Vec2::ZERO, |d| d.offset);
		let is_dragging = match self.touch.gesture {
			TouchGesture::Handle => self.text_tools.dragged.as_ref().is_some_and(|d| d.has_moved),
			gesture => gesture == TouchGesture::Holding,
		};
		is_dragging && self.tree.text_selection().is_some_and(|s| !s.area.contains_point(self.touch.last_pos + offset))
	}

	/// When [`Self::tick`] has something to do.
	pub(crate) fn next_tick(&self) -> Option<Instant> {
		let waits_for_hold = self.touch.finger_id.is_some() && self.touch.gesture == TouchGesture::Undecided && !self.touch.was_held;
		if waits_for_hold {
			return Some(self.touch.start_time + TOUCH_HOLD_TIME);
		}
		if self.is_beside_text() {
			return Some(self.text_tools.repeated + EDGE_REPEAT_TIME);
		}
		let tools = &self.text_tools;
		let is_caret = !tools.has_panel && tools.dragged.is_none() && tools.selection(&self.tree).is_some_and(|s| s.is_caret);
		is_caret.then(|| tools.since + CARET_HANDLE_TIME)
	}

	/// Things that happen while a finger rests.
	pub(crate) fn tick(&mut self, now: Instant) {
		if !self.tree.needs_layout && !self.tree.needs_redraw {
			self.sync_text_panel();
		}
		if self.next_tick().is_none_or(|at| at > now) {
			return;
		}
		match self.touch.gesture {
			TouchGesture::Undecided if self.touch.finger_id.is_some() => {
				self.touch.was_held = true;
				if self.tree.dispatch_long_press(self.touch.last_pos) {
					self.touch.gesture = TouchGesture::Holding;
					self.text_tools.show(self.tree.focused_node, true);
					vibrate_for_hold();
				}
			}
			TouchGesture::Handle => {
				self.drag_handle(self.touch.last_pos);
			}
			TouchGesture::Holding => {
				self.text_tools.repeated = now;
				self.tree.dispatch_pointer_move(self.touch.last_pos);
			}
			_ => {
				self.text_tools.hide();
				self.tree.needs_redraw = true;
			}
		}
	}

	/// Puts the panel where the last frame shows the selection.
	pub(crate) fn sync_text_panel(&mut self) {
		let is_still = self.touch.finger_id.is_none() && self.touch.fling_target.is_none();
		let selection = self.text_tools.selection(&self.tree).filter(|_| self.text_tools.has_panel && is_still);
		let scale = self.scale_factor();
		let panel = selection.and_then(|s| {
			let mut place = s.start.union(&s.end);
			if s.start.min.y != s.end.min.y {
				(place.min.x, place.max.x) = (s.area.min.x, s.area.max.x);
			}
			let mut place = place.intersection(&s.area)?;
			if !s.is_empty {
				place.max.y += HANDLE_SIZE;
			}
			let selected = !s.is_caret && s.can_copy;
			Some(TextPanel {
				area: [place.min.x, place.min.y, place.max.x, place.max.y].map(|v| (v * scale).round() as i32),
				can_cut: selected && s.can_edit,
				can_copy: selected,
				can_paste: s.can_edit,
				can_select_all: !s.is_empty && !s.is_all,
			})
		});
		if panel != self.text_tools.shown {
			self.text_tools.shown = panel;
			set_text_panel(panel);
		}
	}
}
