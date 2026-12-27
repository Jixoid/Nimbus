// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::cell::Cell;
use nimbus_core::Instant;

use nimbus_core::{
	BoxConstraints, ButtonState, Cursor, DrawCtx, EventCtx, EventResponse, InputEvent, IntoMethod, LayoutCtx, MethodCallback, MouseButton,
	PropertyCtx, PropertyError, PropertyValue, TOUCH_HOLD_TIME, Widget,
};
use nimbus_math::{Color, Rect, Vec2};
use nimbus_render2d::{Canvas2D, CurveShape, Font, FontId, RectShape, TextShape};
use nimbus_theme::{DColor, MonetRole};

use crate::model::{Key, Keyframe, TimelineTrack, copy_keys, parse_tracks_from_property, paste_keys, remove_keys, select_key, sort_tracks};


const RULER_HEIGHT: f32 = 30.0;
const ROW_HEIGHT: f32 = 32.0;
const HEADER_WIDTH: f32 = 160.0;
const KF_HIT_RADIUS: f32 = 13.0;
/// Room left of the time 0, so that keys there can be seen and taken.
const LANE_START: f32 = 8.0;
const CLIP_EDGE_WIDTH: f32 = 9.0;


#[derive(Copy, Clone, Debug, PartialEq)]
enum DragAction {
	ScrubPlayhead,
	Pan {
		start_x: f32,
		start_scroll: f32,
	},
	/// Moves all of [`TimelineView::selection`] by the same time.
	MoveSelection {
		/// The time of the key under the pointer, and where it was taken.
		from: f32,
		start_x: f32,
	},
	/// Selects the keys in the box from here to the pointer.
	Box {
		from: Vec2<f32>,
	},
	MoveClip {
		track_idx: usize,
		clip_idx: usize,
		grab_offset_sec: f32,
	},
	ResizeClipLeft {
		track_idx: usize,
		clip_idx: usize,
		orig_end: f32,
	},
	ResizeClipRight {
		track_idx: usize,
		clip_idx: usize,
	},
}


/// A change by the user, for programs that keep the keys themselves and give the view new tracks after each change. Keys
/// are named by their track and their place in it.
#[derive(Clone, Debug, PartialEq)]
pub enum TimelineEdit {
	KeysMoved { keys: Vec<(usize, usize)>, by: f32 },
	KeysRemoved(Vec<(usize, usize)>),
	KeyAdded { track: usize, time: f32 },
	/// The selection of the view changed: the keys, or only the track.
	Selected,
	/// A key of the keyboard that the view does not use.
	Pressed(String),
}

pub type OnTimelineEdit = Box<dyn FnMut(TimelineEdit) + Send>;

pub struct TimelineView {
	pub tracks: Vec<TimelineTrack>,
	pub duration: f32,
	pub fps: f32,
	pub playhead: f32,
	pub playing: bool,
	pub looping: bool,
	pub snap: bool,
	pub pixels_per_sec: f32,
	pub scroll_x: f32,
	/// Shows the whole duration from the next layout on.
	pub fit: bool,
	pub header_width: f32,
	pub row_height: f32,
	pub background: Option<DColor>,
	pub corner_radius: Option<f32>,
	pub font: Option<FontId>,
	pub font_size: f32,

	pub selected_track: Option<usize>,
	/// The selected keys: their track and their place in it.
	pub selection: Vec<(usize, usize)>,
	/// The mute and lock buttons of the tracks.
	pub track_buttons: bool,

	/// Takes the edits, instead of the view changing its own `tracks`.
	pub on_edit: Option<OnTimelineEdit>,
	pub on_time_changed: Option<MethodCallback>,
	/// Once after each edit, with the track and the time of its first key, when there is no `on_edit`.
	pub on_keyframe_changed: Option<MethodCallback>,
	pub on_track_selected: Option<MethodCallback>,

	/// How far the tracks are scrolled down.
	scroll_y: f32,
	/// The keys that move, with the times they had.
	moving: Vec<(usize, usize, f32)>,
	drag: Option<DragAction>,
	hovered_kf: Option<(usize, usize)>,
	last_pointer: Vec2<f32>,
	last_click: Option<(Instant, Vec2<f32>)>,
	/// A press beside the keys, which a finger may turn into a scroll.
	lane_press: Option<Instant>,
	copied: Vec<(usize, Keyframe)>,
	last_tick: Cell<Option<Instant>>,
	playhead_cell: Cell<f32>,
	last_bounds: Cell<Rect<f32>>,
}

impl Default for TimelineView {
	fn default() -> Self {
		Self {
			tracks: Vec::new(),
			duration: 6.0,
			fps: 30.0,
			playhead: 0.0,
			playing: false,
			looping: true,
			snap: true,
			pixels_per_sec: 110.0,
			scroll_x: 0.0,
			fit: false,
			header_width: HEADER_WIDTH,
			row_height: ROW_HEIGHT,
			background: None,
			corner_radius: None,
			font: None,
			font_size: 12.0,
			selected_track: Some(0),
			selection: Vec::new(),
			track_buttons: true,
			on_edit: None,
			on_time_changed: None,
			on_keyframe_changed: None,
			on_track_selected: None,
			scroll_y: 0.0,
			moving: Vec::new(),
			drag: None,
			hovered_kf: None,
			last_pointer: Vec2::ZERO,
			last_click: None,
			lane_press: None,
			copied: Vec::new(),
			last_tick: Cell::new(None),
			playhead_cell: Cell::new(0.0),
			last_bounds: Cell::new(Rect::ZERO),
		}
	}
}

impl TimelineView {
	pub fn new() -> Self {
		Self::default()
	}

	pub fn builder() -> TimelineViewBuilder {
		TimelineViewBuilder::new()
	}

	pub fn current_time(&self) -> f32 {
		if self.playing { self.playhead_cell.get() } else { self.playhead }
	}

	pub fn set_playhead(&mut self, t: f32) {
		let clamped = t.clamp(0.0, self.duration.max(0.1));
		self.playhead = clamped;
		self.playhead_cell.set(clamped);
	}

	pub fn set_playing(&mut self, playing: bool) {
		if self.playing && !playing {
			self.playhead = self.playhead_cell.get();
			self.last_tick.set(None);
		} else if !self.playing && playing {
			self.playhead_cell.set(self.playhead);
			self.last_tick.set(Some(Instant::now()));
		}
		self.playing = playing;
	}

	fn time_to_x(&self, bounds: Rect<f32>, t: f32) -> f32 {
		bounds.x() + self.header_width + LANE_START + t * self.pixels_per_sec - self.scroll_x
	}

	fn x_to_time(&self, bounds: Rect<f32>, x: f32) -> f32 {
		((x - bounds.x() - self.header_width - LANE_START + self.scroll_x) / self.pixels_per_sec.max(1.0)).clamp(0.0, self.duration.max(0.1))
	}

	fn snap_time(&self, t: f32) -> f32 {
		let clamped = t.clamp(0.0, self.duration.max(0.1));
		if !self.snap || self.fps <= 0.0 {
			return clamped;
		}
		let step = 1.0 / self.fps;
		(clamped / step).round() * step
	}

	fn track_y(&self, bounds: Rect<f32>, idx: usize) -> f32 {
		bounds.y() + RULER_HEIGHT + idx as f32 * self.row_height - self.scroll_y
	}

	fn track_at_y(&self, bounds: Rect<f32>, y: f32) -> Option<usize> {
		if y < bounds.y() + RULER_HEIGHT {
			return None;
		}
		let idx = ((y - bounds.y() - RULER_HEIGHT + self.scroll_y) / self.row_height).floor() as usize;
		if idx < self.tracks.len() { Some(idx) } else { None }
	}

	fn hit_keyframe(&self, bounds: Rect<f32>, pos: Vec2<f32>) -> Option<(usize, usize)> {
		for (ti, track) in self.tracks.iter().enumerate() {
			let cy = self.track_y(bounds, ti) + self.row_height * 0.5;
			if (pos.y - cy).abs() > KF_HIT_RADIUS + 2.0 {
				continue;
			}
			for (ki, kf) in track.keyframes.iter().enumerate() {
				let cx = self.time_to_x(bounds, kf.time);
				let d = pos - Vec2::new(cx, cy);
				if (d.x * d.x + d.y * d.y).sqrt() <= KF_HIT_RADIUS {
					return Some((ti, ki));
				}
			}
		}
		None
	}

	fn is_selected(&self, key: (usize, usize)) -> bool {
		self.selection.contains(&key)
	}

	fn tell(&mut self, edit: TimelineEdit) {
		if let Some(on_edit) = &mut self.on_edit {
			on_edit(edit);
			return;
		}
		let first = match edit {
			TimelineEdit::KeysMoved { .. } => {
				sort_tracks(&mut self.tracks, &mut self.selection);
				self.selection.first().copied()
			}
			TimelineEdit::KeysRemoved(keys) => {
				self.selection.clear();
				remove_keys(&mut self.tracks, &keys);
				return self.changed(keys.first().map_or(0, |key| key.0), self.playhead);
			}
			TimelineEdit::KeyAdded { track, time } => {
				let Some(row) = self.tracks.get(track).filter(|row| !row.locked) else { return };
				let key = Keyframe::new(0.0, row.sample(time));
				self.selection = paste_keys(&mut self.tracks, &[(track, key)], time);
				self.selection.first().copied()
			}
			TimelineEdit::Selected => {
				if let (Some(track), Some(call)) = (self.selected_track, &self.on_track_selected) {
					call.call1(track as i32);
				}
				return;
			}
			TimelineEdit::Pressed(_) => return,
		};
		if let Some((t, k)) = first {
			self.changed(t, self.tracks[t].keyframes[k].time);
		}
	}

	fn changed(&self, track: usize, time: f32) {
		if let Some(call) = &self.on_keyframe_changed {
			call.call2(track as i32, time);
		}
	}

	/// Copies, pastes or selects all of the keys that the view keeps itself.
	fn command(&mut self, key_name: &str) -> bool {
		match key_name.to_ascii_lowercase().as_str() {
			"c" => self.copied = copy_keys(&self.tracks, &self.selection),
			"v" if !self.copied.is_empty() => {
				self.selection = paste_keys(&mut self.tracks, &self.copied, self.playhead);
				self.changed(self.selection.first().map_or(0, |key| key.0), self.playhead);
			}
			"a" => {
				self.selection = self.keys().collect();
				self.tell(TimelineEdit::Selected);
			}
			_ => return false,
		}
		true
	}

	fn keys(&self) -> impl Iterator<Item = Key> {
		self.tracks.iter().enumerate().flat_map(|(t, track)| (0..track.keyframes.len()).map(move |k| (t, k)))
	}

	fn go_to(&mut self, time: f32) {
		self.set_playhead(time);
		if let Some(call) = &self.on_time_changed {
			call.call1(time);
		}
	}

	fn pan(&mut self, bounds: Rect<f32>, delta: Vec2<f32>) {
		let below = RULER_HEIGHT + self.tracks.len() as f32 * self.row_height - bounds.height();
		self.scroll_x = (self.scroll_x - delta.x).max(0.0);
		self.scroll_y = (self.scroll_y - delta.y).clamp(0.0, below.max(0.0));
	}

	/// The box of a [`DragAction::Box`] that ends at the pointer.
	fn drag_box(&self, from: Vec2<f32>) -> Rect<f32> {
		let to = self.last_pointer;
		Rect::new(from.x.min(to.x), from.y.min(to.y), (from.x - to.x).abs(), (from.y - to.y).abs())
	}

	/// The left button with an `on_edit`, right of the headers and below the ruler.
	fn press_keys(&mut self, ctx: &EventCtx, bounds: Rect<f32>, at: Vec2<f32>) {
		if let Some(key) = self.hit_keyframe(bounds, at) {
			select_key(&mut self.selection, key, ctx.modifiers());
			self.selected_track = Some(key.0);
			if self.selection.contains(&key) {
				let time = |&(t, k): &Key| {
					let track = self.tracks.get(t).filter(|track| !track.locked)?;
					Some((t, k, track.keyframes.get(k)?.time))
				};
				self.moving = self.selection.iter().filter_map(time).collect();
				self.drag = Some(DragAction::MoveSelection { from: self.tracks[key.0].keyframes[key.1].time, start_x: at.x });
			}
			self.tell(TimelineEdit::Selected);
			return;
		}
		let double = self.last_click.is_some_and(|(when, place)| when.elapsed().as_millis() < 350 && (at - place).length() < 6.0);
		self.last_click = Some((Instant::now(), at));
		if let Some(track) = self.track_at_y(bounds, at.y).filter(|_| double) {
			let time = self.snap_time(self.x_to_time(bounds, at.x));
			self.tell(TimelineEdit::KeyAdded { track, time });
			return;
		}
		self.lane_press = Some(Instant::now());
		self.drag = Some(DragAction::Box { from: at });
	}

	/// Selects what is in the box; a press that did not move sets the time.
	fn end_box(&mut self, ctx: &EventCtx, bounds: Rect<f32>, from: Vec2<f32>) {
		let adds = ctx.modifiers().shift || ctx.modifiers().command();
		if !adds {
			self.selection.clear();
		}
		if (self.last_pointer - from).length() < 4.0 {
			self.selected_track = self.track_at_y(bounds, from.y).or(self.selected_track);
			self.go_to(self.snap_time(self.x_to_time(bounds, from.x)));
		} else {
			let area = self.drag_box(from);
			let inside = |&(t, k): &Key| {
				let y = self.track_y(bounds, t) + self.row_height * 0.5;
				area.contains_point(Vec2::new(self.time_to_x(bounds, self.tracks[t].keyframes[k].time), y))
			};
			let found: Vec<_> = self.keys().filter(inside).filter(|key| !self.selection.contains(key)).collect();
			self.selection.extend(found);
		}
		self.tell(TimelineEdit::Selected);
	}

	fn header_btn_rects(&self, bounds: Rect<f32>, ti: usize) -> (Rect<f32>, Rect<f32>) {
		let y = self.track_y(bounds, ti);
		let btn_s = 18.0;
		let cy = y + (self.row_height - btn_s) * 0.5;
		let right = bounds.x() + self.header_width - 8.0;
		let lock_r = Rect::new(right - btn_s, cy, btn_s, btn_s);
		let mute_r = Rect::new(right - btn_s * 2.0 - 4.0, cy, btn_s, btn_s);
		(mute_r, lock_r)
	}
}

fn draw_diamond(canvas: &mut Canvas2D, center: Vec2<f32>, r: f32, fill: Color, border: Color) {
	// Crisp rotated-square diamond via horizontal scanlines + border outline
	let steps = (r * 2.0).ceil().max(6.0) as i32;
	for i in 0..=steps {
		let dy = -r + (i as f32 / steps as f32) * (r * 2.0);
		let half_w = (r - dy.abs()).max(0.8);
		canvas.draw(RectShape::new(
			Rect::new(center.x - half_w, center.y + dy - 0.5, half_w * 2.0, 1.2),
			fill,
		));
	}
	let pts = [
		Vec2::new(center.x, center.y - r),
		Vec2::new(center.x + r, center.y),
		Vec2::new(center.x, center.y + r),
		Vec2::new(center.x - r, center.y),
	];
	for i in 0..4 {
		canvas.draw(CurveShape::line(pts[i], pts[(i + 1) % 4], 1.2, border));
	}
}

impl Widget for TimelineView {
	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let min_h = RULER_HEIGHT + (self.tracks.len().max(3) as f32) * self.row_height + 4.0;
		let w = if constraints.max_width.is_finite() {
			constraints.max_width
		} else {
			640.0
		};
		let h = if constraints.max_height.is_finite() && constraints.min_height >= constraints.max_height {
			constraints.max_height
		} else {
			min_h.min(constraints.max_height)
		};
		let size = constraints.constrain(Vec2::new(w, h));
		if self.fit {
			let room = size.x - self.header_width - 32.0;
			(self.fit, self.scroll_x) = (false, 0.0);
			self.pixels_per_sec = (room / self.duration.max(0.1)).clamp(24.0, 500.0);
		}
		size
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		self.last_bounds.set(ctx.bounds);
		let bounds = ctx.bounds;
		if bounds.width() <= 4.0 || bounds.height() <= 4.0 {
			return;
		}

		// Advance playhead smoothly when playing
		let cur_time = if self.playing {
			let now = Instant::now();
			let prev = self.last_tick.get().unwrap_or(now);
			let dt = now.duration_since(prev).as_secs_f32().min(0.1);
			self.last_tick.set(Some(now));
			let mut t = self.playhead_cell.get() + dt;
			let dur = self.duration.max(0.1);
			if t > dur {
				t = if self.looping { t % dur } else { dur };
			}
			self.playhead_cell.set(t);
			if let Some(cb) = &self.on_time_changed {
				cb.call1(t);
			}
			ctx.request_redraw();
			t
		} else {
			self.playhead_cell.set(self.playhead);
			self.playhead
		};

		let theme = ctx.theme;
		let monet = &theme.monet;
		let radius = self.corner_radius.unwrap_or(theme.radius.medium);
		let bg = self
			.background
			.map(|c| c.get(monet))
			.unwrap_or_else(|| monet[MonetRole::SurfaceContainer]);

		canvas.draw(
			RectShape::new(bounds, bg)
				.radius(radius)
				.border(monet[MonetRole::SurfaceOutlineVariant], theme.stroke.thin),
		);

		let font = Font::of(self.font, self.font_size);

		canvas.push_clip(bounds);

		// Top ruler bar & corner header
		let ruler_rect = Rect::new(
			bounds.x() + self.header_width,
			bounds.y(),
			(bounds.width() - self.header_width).max(0.0),
			RULER_HEIGHT,
		);
		let corner_rect = Rect::new(bounds.x(), bounds.y(), self.header_width, RULER_HEIGHT);
		canvas.draw(RectShape::new(
			Rect::new(bounds.x(), bounds.y(), bounds.width(), RULER_HEIGHT),
			monet[MonetRole::SurfaceContainerHigh],
		));

		// Corner time readout
		let frame_num = (cur_time * self.fps).round() as i32;
		let time_label = format!("{:.2}s  (f{})", cur_time, frame_num);
		let (_, th) = Font::of(self.font, self.font_size).measure_text(&time_label);
		canvas.draw(TextShape::new(
			&time_label,
			font,
			self.font_size,
			Vec2::new(corner_rect.x() + 10.0, corner_rect.center().y - th * 0.5),
			monet[MonetRole::Primary],
		));

		// Left header column background
		let header_body = Rect::new(
			bounds.x(),
			bounds.y() + RULER_HEIGHT,
			self.header_width,
			(bounds.height() - RULER_HEIGHT).max(0.0),
		);
		canvas.draw(RectShape::new(header_body, monet[MonetRole::SurfaceContainerLow]));

		// Track rows (left header + alternating lane tint)
		let mut grid_tint = monet[MonetRole::OnSurface];
		grid_tint.a = 0.035;
		let mut sep_col = monet[MonetRole::SurfaceOutlineVariant];
		sep_col.a = 0.55;

		let rows = Rect::new(bounds.x(), bounds.y() + RULER_HEIGHT, bounds.width(), (bounds.height() - RULER_HEIGHT).max(0.0));
		canvas.push_clip(rows);
		for (ti, track) in self.tracks.iter().enumerate() {
			let y = self.track_y(bounds, ti);
			if y > bounds.max.y {
				break;
			}
			let is_selected = self.selected_track == Some(ti);
			if is_selected {
				let mut sel = monet[MonetRole::Primary];
				sel.a = 0.12;
				canvas.draw(RectShape::new(Rect::new(bounds.x(), y, bounds.width(), self.row_height), sel));
			} else if ti % 2 == 1 {
				canvas.draw(RectShape::new(
					Rect::new(bounds.x() + self.header_width, y, ruler_rect.width(), self.row_height),
					grid_tint,
				));
			}

			// Bottom divider
			canvas.draw(RectShape::new(
				Rect::new(bounds.x(), y + self.row_height - 1.0, bounds.width(), 1.0),
				sep_col,
			));

			// Track color dot + name
			let tcol = track.resolved_color(ti, monet);
			canvas.draw(RectShape::new(Rect::new(bounds.x() + 10.0, y + self.row_height * 0.5 - 4.0, 8.0, 8.0), tcol).radius(4.0));
			let name_col = if track.muted {
				monet[MonetRole::OnSurfaceVariant]
			} else {
				monet[MonetRole::OnSurface]
			};
			let (mute_r, lock_r) = self.header_btn_rects(bounds, ti);
			let name_end = if self.track_buttons { mute_r.x() } else { bounds.x() + self.header_width };
			let (_, nth) = font.measure_text(&track.name);
			canvas.draw(TextShape::new(
				&font.fit(&track.name, name_end - 6.0 - (bounds.x() + 24.0)),
				font,
				self.font_size,
				Vec2::new(bounds.x() + 24.0, y + (self.row_height - nth) * 0.5),
				name_col,
			));

			// Mute (M) & Lock (L) buttons
			for (btn_r, active, lbl) in [(mute_r, track.muted, "M"), (lock_r, track.locked, "L")].into_iter().filter(|_| self.track_buttons) {
				let bcol = if active {
					monet[MonetRole::Primary]
				} else {
					monet[MonetRole::SurfaceContainerHigh]
				};
				let lcol = if active {
					monet[MonetRole::OnPrimary]
				} else {
					monet[MonetRole::OnSurfaceVariant]
				};
				canvas.draw(RectShape::new(btn_r, bcol).radius(theme.radius.xsmall));
				let (lw, lh) = Font::of(self.font, 10.0).measure_text(lbl);
				let small_font = Font::of(self.font, 10.0);
				canvas.draw(TextShape::new(
					lbl,
					small_font,
					10.0,
					Vec2::new(btn_r.center().x - lw * 0.5, btn_r.center().y - lh * 0.5),
					lcol,
				));
			}
		}

		canvas.pop_clip();

		// Clip right timeline area
		let timeline_area = Rect::new(
			bounds.x() + self.header_width,
			bounds.y(),
			(bounds.width() - self.header_width).max(0.0),
			bounds.height(),
		);
		canvas.push_clip(timeline_area);

		// Ruler ticks + vertical grid lines
		let major_step = if self.pixels_per_sec >= 140.0 {
			0.5
		} else if self.pixels_per_sec >= 60.0 {
			1.0
		} else {
			2.0
		};
		let minor_step = major_step * 0.25;
		let start_t = (self.scroll_x / self.pixels_per_sec).floor().max(0.0);
		let end_t = ((self.scroll_x + timeline_area.width()) / self.pixels_per_sec)
			.ceil()
			.min(self.duration + major_step);

		let mut major_line = monet[MonetRole::OnSurface];
		major_line.a = 0.14;
		let mut minor_line = monet[MonetRole::OnSurface];
		minor_line.a = 0.05;

		let num_steps = ((end_t - start_t) / minor_step).ceil().max(0.0) as i32;
		for i in 0..=num_steps {
			let t = start_t + i as f32 * minor_step;
			if t > self.duration + 1e-3 {
				break;
			}
			let x = self.time_to_x(bounds, t);
			let is_major = i % 4 == 0;
			let tick_h = if is_major { 11.0 } else { 5.0 };
			canvas.draw(RectShape::new(
				Rect::new(x, bounds.y() + RULER_HEIGHT - tick_h, 1.0, tick_h),
				monet[MonetRole::OnSurfaceVariant],
			));
			canvas.draw(RectShape::new(
				Rect::new(x, bounds.y() + RULER_HEIGHT, 1.0, (bounds.height() - RULER_HEIGHT).max(0.0)),
				if is_major { major_line } else { minor_line },
			));
			if is_major {
				let lbl = format!("{:.1}s", t);
				canvas.draw(TextShape::new(
					&lbl,
					font,
					10.5,
					Vec2::new(x + 4.0, bounds.y() + 4.0),
					monet[MonetRole::OnSurfaceVariant],
				));
			}
		}

		// Duration end marker
		let end_x = self.time_to_x(bounds, self.duration);
		if end_x < bounds.max.x {
			let mut dim = monet[MonetRole::Shadow];
			dim.a = 0.14;
			canvas.draw(RectShape::new(
				Rect::new(
					end_x,
					bounds.y() + RULER_HEIGHT,
					(bounds.max.x - end_x).max(0.0),
					(bounds.height() - RULER_HEIGHT).max(0.0),
				),
				dim,
			));
		}

		// Clips & Keyframes
		canvas.push_clip(Rect::new(timeline_area.x(), rows.y(), timeline_area.width(), rows.height()));
		for (ti, track) in self.tracks.iter().enumerate() {
			let y = self.track_y(bounds, ti);
			let cy = y + self.row_height * 0.5;
			let tcol = track.resolved_color(ti, monet);

			for clip in &track.clips {
				let x0 = self.time_to_x(bounds, clip.start);
				let x1 = self.time_to_x(bounds, clip.end());
				let cr = Rect::new(x0, y + 4.0, (x1 - x0).max(6.0), (self.row_height - 8.0).max(8.0));
				let mut cfill = clip.color.map(|c| c.get(monet)).unwrap_or(tcol);
				cfill.a = if track.muted { 0.22 } else { 0.38 };
				canvas.draw(
					RectShape::new(cr, cfill)
						.radius(theme.radius.xsmall)
						.border(tcol, theme.stroke.thin),
				);
				if cr.width() > 28.0 {
					let (_, lh) = Font::of(self.font, 11.0).measure_text(&clip.label);
					canvas.draw(TextShape::new(
						&clip.label,
						font,
						11.0,
						Vec2::new(cr.x() + 6.0, cr.center().y - lh * 0.5),
						monet[MonetRole::OnSurface],
					));
				}
			}

			for (ki, kf) in track.keyframes.iter().enumerate() {
				let cx = self.time_to_x(bounds, kf.time);
				let is_sel = self.is_selected((ti, ki));
				let is_hov = self.hovered_kf == Some((ti, ki));
				let r = if is_sel || is_hov { 6.5 } else { 5.2 };
				let fill = if is_sel {
					monet[MonetRole::Primary]
				} else if track.muted {
					monet[MonetRole::SurfaceOutline]
				} else {
					tcol
				};
				let border = if is_sel {
					monet[MonetRole::OnPrimary]
				} else {
					monet[MonetRole::SurfaceContainerLowest]
				};
				draw_diamond(canvas, Vec2::new(cx, cy), r, fill, border);
			}
		}

		if let Some(DragAction::Box { from }) = self.drag {
			let mut fill = monet[MonetRole::Primary];
			fill.a = 0.15;
			canvas.draw(RectShape::new(self.drag_box(from), fill).border(monet[MonetRole::Primary], theme.stroke.thin));
		}
		canvas.pop_clip();

		// Playhead line + top handle
		let px = self.time_to_x(bounds, cur_time);
		let ph_col = monet[MonetRole::Error];
		canvas.draw(RectShape::new(Rect::new(px - 7.0, bounds.y() + 2.0, 14.0, 15.0), ph_col).radius(theme.radius.xsmall));
		canvas.draw(RectShape::new(
			Rect::new(px - 1.0, bounds.y() + 15.0, 2.0, (bounds.height() - 15.0).max(0.0)),
			ph_col,
		));

		canvas.pop_clip();

		// Vertical separator between header & timeline
		canvas.draw(RectShape::new(
			Rect::new(bounds.x() + self.header_width - 1.0, bounds.y(), 1.0, bounds.height()),
			monet[MonetRole::SurfaceOutlineVariant],
		));
		canvas.draw(RectShape::new(
			Rect::new(bounds.x(), bounds.y() + RULER_HEIGHT - 1.0, bounds.width(), 1.0),
			monet[MonetRole::SurfaceOutlineVariant],
		));

		canvas.pop_clip();
	}

	fn blocks_touch_scroll(&self, _delta: Vec2<f32>) -> bool {
		match self.drag {
			None | Some(DragAction::Pan { .. }) => false,
			Some(DragAction::ScrubPlayhead | DragAction::Box { .. }) => self.lane_press.is_none_or(|since| since.elapsed() >= TOUCH_HOLD_TIME),
			Some(_) => true,
		}
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		let bounds = self.last_bounds.get();

		match event {
			InputEvent::PointerMoved { position } => {
				self.last_pointer = *position;
				if let Some(action) = self.drag {
					match action {
						DragAction::ScrubPlayhead => {
							let t = self.snap_time(self.x_to_time(bounds, position.x));
							self.set_playhead(t);
							if let Some(cb) = &self.on_time_changed {
								cb.call1(t);
							}
							ctx.request_redraw();
						}
						DragAction::Pan { start_x, start_scroll } => {
							self.scroll_x = (start_scroll - (position.x - start_x)).max(0.0);
							ctx.request_redraw();
						}
						DragAction::MoveSelection { from, start_x } => {
							let way = position.x - start_x;
							let still = way.abs() < 3.0 && {
								let now = |t: usize, k: usize| self.tracks.get(t).and_then(|t| t.keyframes.get(k)).map(|k| k.time);
								self.moving.first().is_none_or(|&(t, k, time)| now(t, k) == Some(time))
							};
							if still {
								return EventResponse::Handled;
							}
							let first = self.moving.iter().map(|m| m.2).fold(f32::MAX, f32::min);
							let last = self.moving.iter().map(|m| m.2).fold(0.0, f32::max);
							let by = (self.snap_time(from + way / self.pixels_per_sec.max(1.0)) - from).clamp(-first, (self.duration - last).max(0.0));
							for &(t, k, time) in &self.moving {
								if let Some(key) = self.tracks.get_mut(t).and_then(|t| t.keyframes.get_mut(k)) {
									key.time = time + by;
								}
							}
							ctx.request_redraw();
						}
						DragAction::Box { .. } => ctx.request_redraw(),
						DragAction::MoveClip {
							track_idx,
							clip_idx,
							grab_offset_sec,
						} => {
							let t = self.snap_time(self.x_to_time(bounds, position.x) - grab_offset_sec);
							if let Some(track) = self.tracks.get_mut(track_idx)
								&& !track.locked
								&& let Some(clip) = track.clips.get_mut(clip_idx)
							{
								clip.start = t.clamp(0.0, (self.duration - clip.duration).max(0.0));
								ctx.request_redraw();
							}
						}
						DragAction::ResizeClipLeft {
							track_idx,
							clip_idx,
							orig_end,
						} => {
							let t = self.snap_time(self.x_to_time(bounds, position.x));
							if let Some(track) = self.tracks.get_mut(track_idx)
								&& !track.locked
								&& let Some(clip) = track.clips.get_mut(clip_idx)
							{
								let new_start = t.clamp(0.0, (orig_end - 0.1).max(0.0));
								clip.start = new_start;
								clip.duration = (orig_end - new_start).max(0.1);
								ctx.request_redraw();
							}
						}
						DragAction::ResizeClipRight { track_idx, clip_idx } => {
							let t = self.snap_time(self.x_to_time(bounds, position.x));
							if let Some(track) = self.tracks.get_mut(track_idx)
								&& !track.locked
								&& let Some(clip) = track.clips.get_mut(clip_idx)
							{
								clip.duration = (t - clip.start).max(0.1);
								ctx.request_redraw();
							}
						}
					}
					return EventResponse::Handled;
				}

				let hov = self.hit_keyframe(bounds, *position);
				if hov != self.hovered_kf {
					self.hovered_kf = hov;
					ctx.request_redraw();
				}
				EventResponse::Ignored
			}

			InputEvent::PointerButton {
				button: MouseButton::Middle,
				state: ButtonState::Pressed,
				position,
			} => {
				self.drag = Some(DragAction::Pan {
					start_x: position.x,
					start_scroll: self.scroll_x,
				});
				EventResponse::Handled
			}

			InputEvent::PointerButton {
				button: MouseButton::Middle,
				state: ButtonState::Released,
				..
			} => {
				if matches!(self.drag, Some(DragAction::Pan { .. })) {
					self.drag = None;
					return EventResponse::Handled;
				}
				EventResponse::Ignored
			}

			InputEvent::PointerButton {
				button: MouseButton::Right,
				state: ButtonState::Pressed,
				position,
			} => {
				if let Some(key) = self.hit_keyframe(bounds, *position) {
					let keys = if self.selection.contains(&key) { std::mem::take(&mut self.selection) } else { vec![key] };
					self.selection.clear();
					self.tell(TimelineEdit::KeysRemoved(keys));
					ctx.request_redraw();
					return EventResponse::Handled;
				}
				self.drag = Some(DragAction::Pan {
					start_x: position.x,
					start_scroll: self.scroll_x,
				});
				EventResponse::Handled
			}

			InputEvent::PointerButton {
				button: MouseButton::Right,
				state: ButtonState::Released,
				..
			} => {
				if matches!(self.drag, Some(DragAction::Pan { .. })) {
					self.drag = None;
					return EventResponse::Handled;
				}
				EventResponse::Ignored
			}

			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Pressed,
				position,
			} => {
				// Left header column (select track / mute / lock)
				if position.x < bounds.x() + self.header_width {
					if let Some(ti) = self.track_at_y(bounds, position.y) {
						let (mute_r, lock_r) = self.header_btn_rects(bounds, ti);
						if self.track_buttons && mute_r.contains_point(*position) {
							self.tracks[ti].muted = !self.tracks[ti].muted;
							if let Some(cb) = &self.on_keyframe_changed {
								cb.call2(ti as i32, -2.0f32);
							}
						} else if self.track_buttons && lock_r.contains_point(*position) {
							self.tracks[ti].locked = !self.tracks[ti].locked;
							if let Some(cb) = &self.on_keyframe_changed {
								cb.call2(ti as i32, -2.0f32);
							}
						} else {
							self.selected_track = Some(ti);
							self.selection.clear();
							self.tell(TimelineEdit::Selected);
						}
						ctx.request_redraw();
						return EventResponse::Handled;
					}
					return EventResponse::Ignored;
				}

				self.lane_press = None;
				// Ruler scrubbing
				if position.y <= bounds.y() + RULER_HEIGHT {
					let t = self.snap_time(self.x_to_time(bounds, position.x));
					self.go_to(t);
					self.drag = Some(DragAction::ScrubPlayhead);
					ctx.request_redraw();
					return EventResponse::Handled;
				}

				self.last_pointer = *position;
				// Clip hit (resize left/right or move)
				let has_clips = |ti: &usize| self.on_edit.is_none() && !self.tracks[*ti].locked && self.hit_keyframe(bounds, *position).is_none();
				if let Some(ti) = self.track_at_y(bounds, position.y).filter(has_clips) {
					for (ci, clip) in self.tracks[ti].clips.iter().enumerate() {
						let x0 = self.time_to_x(bounds, clip.start);
						let x1 = self.time_to_x(bounds, clip.end());
						if position.x >= x0 - 2.0 && position.x <= x1 + 2.0 {
							if (position.x - x0).abs() <= CLIP_EDGE_WIDTH {
								self.drag = Some(DragAction::ResizeClipLeft {
									track_idx: ti,
									clip_idx: ci,
									orig_end: clip.end(),
								});
							} else if (position.x - x1).abs() <= CLIP_EDGE_WIDTH {
								self.drag = Some(DragAction::ResizeClipRight {
									track_idx: ti,
									clip_idx: ci,
								});
							} else {
								let t_click = self.x_to_time(bounds, position.x);
								self.drag = Some(DragAction::MoveClip {
									track_idx: ti,
									clip_idx: ci,
									grab_offset_sec: t_click - clip.start,
								});
							}
							ctx.request_redraw();
							return EventResponse::Handled;
						}
					}
				}

				self.press_keys(ctx, bounds, *position);
				ctx.request_redraw();
				EventResponse::Handled
			}

			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Released,
				..
			} => {
				if let Some(action) = self.drag.take() {
					match action {
						DragAction::MoveSelection { .. } => {
							let moving = std::mem::take(&mut self.moving);
							let now = moving.first().and_then(|&(t, k, _)| Some(self.tracks.get(t)?.keyframes.get(k)?.time));
							let by = now.zip(moving.first()).map_or(0.0, |(now, m)| now - m.2);
							if by.abs() > 1e-5 {
								self.tell(TimelineEdit::KeysMoved { keys: moving.iter().map(|m| (m.0, m.1)).collect(), by });
							}
						}
						DragAction::Box { from } => self.end_box(ctx, bounds, from),
						_ => {}
					}
					ctx.request_redraw();
					return EventResponse::Handled;
				}
				EventResponse::Ignored
			}

			InputEvent::TouchScroll { delta } => {
				self.pan(bounds, *delta);
				ctx.request_redraw();
				EventResponse::Handled
			}

			InputEvent::PointerScroll { delta } if ctx.is_touch() => {
				let was = (self.scroll_x, self.scroll_y);
				self.pan(bounds, *delta);
				ctx.request_redraw();
				if was == (self.scroll_x, self.scroll_y) { EventResponse::Ignored } else { EventResponse::Handled }
			}

			InputEvent::PointerCancel => {
				for (t, k, time) in std::mem::take(&mut self.moving) {
					if let Some(key) = self.tracks.get_mut(t).and_then(|t| t.keyframes.get_mut(k)) {
						key.time = time;
					}
				}
				self.drag = None;
				ctx.request_redraw();
				EventResponse::Handled
			}

			InputEvent::PointerScroll { delta } => {
				if delta.x.abs() > 0.01 {
					self.scroll_x = (self.scroll_x - delta.x * 24.0).max(0.0);
				}
				if delta.y.abs() > 0.01 && self.last_pointer.x < bounds.x() + self.header_width {
					let below = RULER_HEIGHT + self.tracks.len() as f32 * self.row_height - bounds.height();
					self.scroll_y = (self.scroll_y - delta.y).clamp(0.0, below.max(0.0));
				} else if delta.y.abs() > 0.01 {
					let lane_left = bounds.x() + self.header_width + LANE_START;
					let rel_x = (self.last_pointer.x - lane_left).clamp(0.0, (bounds.width() - self.header_width).max(1.0));
					let t_anchor = (rel_x + self.scroll_x) / self.pixels_per_sec.max(1.0);
					let factor = if delta.y > 0.0 { 1.12 } else { 1.0 / 1.12 };
					self.pixels_per_sec = (self.pixels_per_sec * factor).clamp(24.0, 500.0);
					self.scroll_x = (t_anchor * self.pixels_per_sec - rel_x).max(0.0);
				}
				ctx.request_redraw();
				EventResponse::Handled
			}

			InputEvent::Key { key_name, pressed: true, .. } => {
				if matches!(key_name.as_str(), "Delete" | "Backspace") {
					let keys = std::mem::take(&mut self.selection);
					if !keys.is_empty() {
						self.tell(TimelineEdit::KeysRemoved(keys));
					}
				} else if self.on_edit.is_some() {
					self.tell(TimelineEdit::Pressed(key_name.clone()));
				} else if !(ctx.modifiers().command() && self.command(key_name)) {
					return EventResponse::Ignored;
				}
				ctx.request_redraw();
				EventResponse::Handled
			}

			InputEvent::FocusGained if self.on_edit.is_some() => EventResponse::Handled,

			_ => EventResponse::Ignored,
		}
	}

	fn cursor(&self) -> Cursor {
		match self.drag {
			Some(DragAction::Pan { .. }) => Cursor::Grabbing,
			Some(
				DragAction::ScrubPlayhead
				| DragAction::MoveSelection { .. }
				| DragAction::MoveClip { .. }
				| DragAction::ResizeClipLeft { .. }
				| DragAction::ResizeClipRight { .. },
			) => Cursor::EwResize,
			Some(DragAction::Box { .. }) => Cursor::Crosshair,
			None => Cursor::Default,
		}
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"duration" => self.duration = value.expect_f32()?.max(0.1),
			"fps" => self.fps = value.expect_f32()?.clamp(1.0, 240.0),
			"playhead" => self.set_playhead(value.expect_f32()?),
			"playing" => self.set_playing(value.expect_bool()?),
			"looping" => self.looping = value.expect_bool()?,
			"snap" => self.snap = value.expect_bool()?,
			"pixels_per_sec" => self.pixels_per_sec = value.expect_f32()?.clamp(24.0, 500.0),
			"header_width" => self.header_width = value.expect_f32()?.clamp(80.0, 320.0),
			"row_height" => self.row_height = value.expect_f32()?.clamp(20.0, 60.0),
			"background" => self.background = Some(value.expect_dcolor()?),
			"corner_radius" => self.corner_radius = Some(value.expect_f32()?.max(0.0)),
			"tracks" => {
				if let Some(tracks) = parse_tracks_from_property(value) {
					self.tracks = tracks;
				} else {
					return Err(PropertyError::InvalidValue {
						expected: "array of track objects",
					});
				}
			}
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}

	fn is_method(&self, name: &str) -> bool {
		matches!(name, "on_time_changed" | "on_keyframe_changed" | "on_track_selected")
	}

	fn bind_method(&mut self, method_name: &str, callback: MethodCallback) -> bool {
		match method_name {
			"on_time_changed" => {
				self.on_time_changed = Some(callback);
				true
			}
			"on_keyframe_changed" => {
				self.on_keyframe_changed = Some(callback);
				true
			}
			"on_track_selected" => {
				self.on_track_selected = Some(callback);
				true
			}
			_ => false,
		}
	}
}


#[derive(Default)]
pub struct TimelineViewBuilder {
	inner: TimelineView,
}

impl TimelineViewBuilder {
	pub fn new() -> Self {
		Self {
			inner: TimelineView::default(),
		}
	}

	pub fn duration(mut self, duration: f32) -> Self {
		self.inner.duration = duration.max(0.1);
		self
	}

	pub fn fps(mut self, fps: f32) -> Self {
		self.inner.fps = fps.clamp(1.0, 240.0);
		self
	}

	pub fn tracks(mut self, tracks: Vec<TimelineTrack>) -> Self {
		self.inner.tracks = tracks;
		self
	}

	pub fn snap(mut self, snap: bool) -> Self {
		self.inner.snap = snap;
		self
	}

	pub fn on_time_changed<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_time_changed = Some(MethodCallback::new(callback));
		self
	}

	pub fn on_keyframe_changed<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_keyframe_changed = Some(MethodCallback::new(callback));
		self
	}

	pub fn build(self) -> TimelineView {
		self.inner
	}
}

impl From<TimelineViewBuilder> for TimelineView {
	fn from(builder: TimelineViewBuilder) -> Self {
		builder.build()
	}
}


#[cfg(test)]
mod tests {
	use std::cell::RefCell;
	use std::rc::Rc;

	use nimbus_core::{ObjectID, UiTree};

	use super::*;

	const SIZE: Vec2<f32> = Vec2::new(900.0, 200.0);

	fn view(edits: &Rc<RefCell<Vec<(i32, f32)>>>) -> (UiTree, ObjectID) {
		let log = Rc::clone(edits);
		let keys = |times: &[f32]| times.iter().map(|t| Keyframe::new(*t, 0.0)).collect();
		let tracks = vec![
			TimelineTrack::new("a").with_keyframes(keys(&[1.0, 2.0, 4.0])),
			TimelineTrack::new("b").with_keyframes(keys(&[1.0, 3.0])),
		];
		let mut view = TimelineView { tracks, pixels_per_sec: 100.0, snap: false, ..Default::default() };
		view.on_keyframe_changed = Some(MethodCallback::new(move |track: i32, time: f32| log.borrow_mut().push((track, time))));
		let mut tree = UiTree::new();
		let id = tree.insert_root(view);
		tree.layout_all(SIZE);
		let view = tree.get_widget::<TimelineView>(id).unwrap();
		view.last_bounds.set(Rect::new(0.0, 0.0, SIZE.x, SIZE.y));
		(tree, id)
	}

	fn at(tree: &UiTree, id: ObjectID, track: usize, time: f32) -> Vec2<f32> {
		let view = tree.get_widget::<TimelineView>(id).unwrap();
		let bounds = view.last_bounds.get();
		Vec2::new(view.time_to_x(bounds, time), view.track_y(bounds, track) + view.row_height * 0.5)
	}

	fn drag(tree: &mut UiTree, from: Vec2<f32>, to: Vec2<f32>) {
		tree.dispatch_pointer_move(from);
		tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Pressed, from);
		tree.dispatch_pointer_move(to);
		tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Released, to);
	}

	#[test]
	fn a_box_selects_and_a_drag_moves_all_in_one_edit() {
		let edits = Rc::default();
		let (mut tree, id) = view(&edits);
		let (from, to) = (at(&tree, id, 0, 0.5), at(&tree, id, 1, 2.5));
		drag(&mut tree, from, to);
		assert_eq!(tree.get_widget::<TimelineView>(id).unwrap().selection, [(0, 0), (0, 1), (1, 0)]);
		let (from, to) = (at(&tree, id, 0, 1.0), at(&tree, id, 0, 3.5));
		drag(&mut tree, from, to);
		let view = tree.get_widget::<TimelineView>(id).unwrap();
		let times = |t: usize| view.tracks[t].keyframes.iter().map(|k| (k.time * 10.0).round() / 10.0).collect::<Vec<_>>();
		assert_eq!((times(0), times(1)), (vec![3.5, 4.0, 4.5], vec![3.0, 3.5]));
		assert_eq!(view.selection, [(0, 0), (0, 2), (1, 1)]);
		assert_eq!(edits.borrow().len(), 1);
	}

	#[test]
	fn a_click_beside_the_keys_sets_the_time() {
		let (mut tree, id) = view(&Rc::default());
		let place = at(&tree, id, 1, 2.0);
		drag(&mut tree, place, place);
		let view = tree.get_widget::<TimelineView>(id).unwrap();
		assert!((view.playhead - 2.0).abs() < 0.01 && view.selected_track == Some(1), "{}", view.playhead);
	}
}
