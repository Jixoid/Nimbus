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
use nimbus_math::{Rect, Vec2};
use nimbus_render2d::{Canvas2D, CurveShape, Font, FontId, RectShape, TextShape};
use nimbus_theme::{DColor, MonetRole};

use crate::model::{Key, Keyframe, KeyframeInterp, TimelineTrack, copy_keys, parse_tracks_from_property, paste_keys, remove_keys, select_key, sort_tracks};


const GUTTER_WIDTH: f32 = 44.0;
const NODE_HIT_RADIUS: f32 = 13.0;
const HANDLE_HIT_RADIUS: f32 = 12.0;


#[derive(Copy, Clone, Debug, PartialEq)]
enum CurveHover {
	Keyframe(usize, usize),
	InTangent(usize, usize),
	OutTangent(usize, usize),
}

#[derive(Copy, Clone, Debug, PartialEq)]
enum CurveDrag {
	/// Moves the selected keys; `from` is where the pressed one was.
	Selection {
		start: Vec2<f32>,
		from: f32,
	},
	Box {
		start: Vec2<f32>,
	},
	InTangent {
		track_idx: usize,
		kf_idx: usize,
	},
	OutTangent {
		track_idx: usize,
		kf_idx: usize,
	},
	Pan {
		start: Vec2<f32>,
		orig_min_t: f32,
		orig_max_t: f32,
		orig_min_v: f32,
		orig_max_v: f32,
	},
}


pub struct CurveEditor {
	pub tracks: Vec<TimelineTrack>,
	pub playhead: f32,
	pub time_min: f32,
	pub time_max: f32,
	pub value_min: f32,
	pub value_max: f32,
	pub fps: f32,
	pub snap: bool,
	pub background: Option<DColor>,
	pub corner_radius: Option<f32>,
	pub font: Option<FontId>,
	pub font_size: f32,
	/// The selected keys: their track and their place in it.
	pub selection: Vec<Key>,
	/// Only the tangents can be changed.
	pub fixed_keys: bool,
	/// Also during a drag.
	pub on_curve_changed: Option<MethodCallback>,
	/// Once after each edit, such as when a drag ends.
	pub on_submit: Option<MethodCallback>,

	hovered: Option<CurveHover>,
	drag: Option<CurveDrag>,
	/// The keys that move, with the times and values they had.
	moving: Vec<(Key, Vec2<f32>)>,
	copied: Vec<(usize, Keyframe)>,
	/// Since the last `on_submit`.
	has_changed: bool,
	/// A press beside the keys, which a finger may turn into a scroll.
	lane_press: Option<Instant>,
	last_pointer: Vec2<f32>,
	last_bounds: Cell<Rect<f32>>,
}

impl Default for CurveEditor {
	fn default() -> Self {
		Self {
			tracks: Vec::new(),
			playhead: 0.0,
			time_min: 0.0,
			time_max: 6.0,
			value_min: -1.5,
			value_max: 1.5,
			fps: 30.0,
			snap: false,
			background: None,
			corner_radius: None,
			font: None,
			font_size: 11.0,
			selection: Vec::new(),
			fixed_keys: false,
			on_curve_changed: None,
			on_submit: None,
			moving: Vec::new(),
			copied: Vec::new(),
			has_changed: false,
			lane_press: None,
			hovered: None,
			drag: None,
			last_pointer: Vec2::ZERO,
			last_bounds: Cell::new(Rect::ZERO),
		}
	}
}

impl CurveEditor {
	pub fn new() -> Self {
		Self::default()
	}

	/// The only selected key, which shows its tangents.
	fn active(&self) -> Option<Key> {
		if let [key] = self.selection[..] { Some(key) } else { None }
	}

	fn changed(&mut self) {
		self.has_changed = true;
		if let Some(call) = &self.on_curve_changed {
			call.call0();
		}
	}

	fn submit(&mut self) {
		if std::mem::take(&mut self.has_changed)
			&& let Some(call) = &self.on_submit
		{
			call.call0();
		}
	}

	fn keys(&self) -> impl Iterator<Item = (Key, &Keyframe)> {
		let shown = self.tracks.iter().enumerate().filter(|(_, track)| !track.muted);
		shown.flat_map(|(t, track)| track.keyframes.iter().enumerate().map(move |(k, key)| ((t, k), key)))
	}

	fn key_at(&self, plot: Rect<f32>, at: Vec2<f32>) -> Option<Key> {
		self.keys().find(|(_, key)| (at - self.to_screen(plot, key.time, key.value)).length() <= NODE_HIT_RADIUS).map(|(key, _)| key)
	}

	fn move_selection(&mut self, plot: Rect<f32>, start: Vec2<f32>, from: f32, to: Vec2<f32>) {
		if (to - start).length() < 3.0 && !self.has_changed {
			return;
		}
		let ((t0, v0), (t1, v1)) = (self.to_curve(plot, start), self.to_curve(plot, to));
		let first = self.moving.iter().map(|m| m.1.x).fold(f32::MAX, f32::min);
		let mut time = from + t1 - t0;
		if self.snap && self.fps > 0.0 {
			time = (time * self.fps).round() / self.fps;
		}
		let by = Vec2::new((time - from).max(-first), v1 - v0);
		for ((t, k), was) in &self.moving {
			if let Some(key) = self.tracks.get_mut(*t).and_then(|track| track.keyframes.get_mut(*k)) {
				(key.time, key.value) = (was.x + by.x, was.y + by.y);
			}
		}
		self.changed();
	}

	fn box_to(&self, start: Vec2<f32>) -> Rect<f32> {
		let to = self.last_pointer;
		let min = Vec2::new(start.x.min(to.x), start.y.min(to.y));
		Rect::new(min.x, min.y, (to.x - start.x).abs(), (to.y - start.y).abs())
	}

	fn command(&mut self, key_name: &str) -> bool {
		match key_name.to_ascii_lowercase().as_str() {
			"c" => self.copied = copy_keys(&self.tracks, &self.selection),
			"v" if !self.copied.is_empty() && !self.fixed_keys => {
				self.selection = paste_keys(&mut self.tracks, &self.copied, self.playhead);
				self.changed();
				self.submit();
			}
			"a" => self.selection = self.keys().map(|(key, _)| key).collect(),
			_ => return false,
		}
		true
	}

	fn pan(&mut self, plot: Rect<f32>, delta: Vec2<f32>) {
		let times = (self.time_max - self.time_min).max(0.1);
		self.time_min = (self.time_min - delta.x / plot.width().max(1.0) * times).max(0.0);
		self.time_max = self.time_min + times;
		let up = delta.y / plot.height().max(1.0) * (self.value_max - self.value_min);
		self.value_min += up;
		self.value_max += up;
	}

	pub fn builder() -> CurveEditorBuilder {
		CurveEditorBuilder::new()
	}

	fn plot_rect(&self, bounds: Rect<f32>) -> Rect<f32> {
		Rect::new(
			bounds.x() + GUTTER_WIDTH,
			bounds.y() + 8.0,
			(bounds.width() - GUTTER_WIDTH - 10.0).max(1.0),
			(bounds.height() - 16.0).max(1.0),
		)
	}

	fn to_screen(&self, plot: Rect<f32>, time: f32, value: f32) -> Vec2<f32> {
		let tx = (time - self.time_min) / (self.time_max - self.time_min).max(1e-4);
		let ty = (value - self.value_min) / (self.value_max - self.value_min).max(1e-4);
		Vec2::new(plot.x() + tx * plot.width(), plot.max.y - ty * plot.height())
	}

	fn to_curve(&self, plot: Rect<f32>, pos: Vec2<f32>) -> (f32, f32) {
		let tx = (pos.x - plot.x()) / plot.width().max(1.0);
		let ty = (plot.max.y - pos.y) / plot.height().max(1.0);
		let t = self.time_min + tx * (self.time_max - self.time_min);
		let v = self.value_min + ty * (self.value_max - self.value_min);
		(t, v)
	}
}

impl Widget for CurveEditor {
	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		constraints.constrain(Vec2::new(
			if constraints.max_width.is_finite() {
				constraints.max_width
			} else {
				640.0
			},
			if constraints.max_height.is_finite() {
				constraints.max_height
			} else {
				220.0
			},
		))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		self.last_bounds.set(ctx.bounds);
		let bounds = ctx.bounds;
		if bounds.width() <= 8.0 || bounds.height() <= 8.0 {
			return;
		}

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

		let plot = self.plot_rect(bounds);
		let font = Font::of(self.font, self.font_size);

		canvas.push_clip(bounds);

		// Value grid (horizontal)
		let mut grid_col = monet[MonetRole::OnSurface];
		grid_col.a = 0.08;
		let mut zero_col = monet[MonetRole::OnSurface];
		zero_col.a = 0.22;

		let v_steps = 4usize;
		for i in 0..=v_steps {
			let frac = i as f32 / v_steps as f32;
			let val = self.value_min + (self.value_max - self.value_min) * frac;
			let y = plot.max.y - frac * plot.height();
			canvas.draw(RectShape::new(
				Rect::new(plot.x(), y, plot.width(), 1.0),
				if val.abs() < 1e-3 { zero_col } else { grid_col },
			));
			let lbl = format!("{:.1}", val);
			let (lw, lh) = Font::of(self.font, self.font_size).measure_text(&lbl);
			canvas.draw(TextShape::new(
				&lbl,
				font,
				self.font_size,
				Vec2::new(plot.x() - lw - 6.0, y - lh * 0.5),
				monet[MonetRole::OnSurfaceVariant],
			));
		}

		canvas.push_clip(plot);

		// Vertical time grid
		let t_span = (self.time_max - self.time_min).max(0.1);
		let t_step = if t_span <= 2.0 { 0.5 } else { 1.0 };
		let first_t = (self.time_min / t_step).ceil() * t_step;
		let mut t = first_t;
		while t <= self.time_max + 1e-3 {
			let p = self.to_screen(plot, t, 0.0);
			canvas.draw(RectShape::new(Rect::new(p.x, plot.y(), 1.0, plot.height()), grid_col));
			t += t_step;
		}

		// Draw curves using GPU CurvePipeline
		for (ti, track) in self.tracks.iter().enumerate() {
			if track.muted || track.keyframes.is_empty() {
				continue;
			}
			let tcol = track.resolved_color(ti, monet);

			for i in 0..track.keyframes.len().saturating_sub(1) {
				let k0 = &track.keyframes[i];
				let k1 = &track.keyframes[i + 1];
				let p0 = self.to_screen(plot, k0.time, k0.value);
				let p3 = self.to_screen(plot, k1.time, k1.value);

				match k0.interp {
					KeyframeInterp::Step => {
						let corner = Vec2::new(p3.x, p0.y);
						canvas.draw(CurveShape::line(p0, corner, 2.2, tcol));
						canvas.draw(CurveShape::line(corner, p3, 2.2, tcol));
					}
					KeyframeInterp::Linear => {
						canvas.draw(CurveShape::line(p0, p3, 2.2, tcol));
					}
					KeyframeInterp::Bezier => {
						let p1 = self.to_screen(plot, k0.time + k0.out_tangent.x.max(0.0), k0.value + k0.out_tangent.y);
						let p2 = self.to_screen(plot, k1.time + k1.in_tangent.x.min(0.0), k1.value + k1.in_tangent.y);
						canvas.draw(CurveShape::cubic(p0, p1, p2, p3, 2.4, tcol));
					}
				}
			}

			// Keyframe nodes & tangent handles
			for (ki, kf) in track.keyframes.iter().enumerate() {
				let p = self.to_screen(plot, kf.time, kf.value);
				let is_sel = self.selection.contains(&(ti, ki));
				let is_hov = self.hovered == Some(CurveHover::Keyframe(ti, ki));

				if self.active() == Some((ti, ki)) && kf.interp == KeyframeInterp::Bezier {
					let h_in = self.to_screen(plot, kf.time + kf.in_tangent.x.min(0.0), kf.value + kf.in_tangent.y);
					let h_out = self.to_screen(plot, kf.time + kf.out_tangent.x.max(0.0), kf.value + kf.out_tangent.y);
					let hcol = monet[MonetRole::OnSurfaceVariant];
					canvas.draw(CurveShape::line(p, h_in, 1.5, hcol));
					canvas.draw(CurveShape::line(p, h_out, 1.5, hcol));
					let in_hov = self.hovered == Some(CurveHover::InTangent(ti, ki));
					let out_hov = self.hovered == Some(CurveHover::OutTangent(ti, ki));
					for (h, hov) in [(h_in, in_hov), (h_out, out_hov)] {
						let hr = if hov { 6.5 } else { 5.0 };
						canvas.draw(
							RectShape::new(Rect::new(h.x - hr, h.y - hr, hr * 2.0, hr * 2.0), monet[MonetRole::Primary])
								.radius(hr)
								.border(monet[MonetRole::OnPrimary], 1.5),
						);
					}
				}

				let nr = if is_sel {
					6.5
				} else if is_hov {
					6.0
				} else {
					4.8
				};
				canvas.draw(
					RectShape::new(Rect::new(p.x - nr, p.y - nr, nr * 2.0, nr * 2.0), tcol)
						.radius(nr)
						.border(
							if is_sel || is_hov {
								monet[MonetRole::OnPrimary]
							} else {
								monet[MonetRole::SurfaceContainerLowest]
							},
							if is_sel { 2.0 } else { 1.5 },
						),
				);
			}

			// Sampled live value dot on playhead
			let sampled = track.sample(self.playhead);
			let sp = self.to_screen(plot, self.playhead, sampled);
			canvas.draw(RectShape::new(Rect::new(sp.x - 4.5, sp.y - 4.5, 9.0, 9.0), monet[MonetRole::Error]).radius(4.5));
		}

		if let Some(CurveDrag::Box { start }) = self.drag {
			let mut fill = monet[MonetRole::Primary];
			fill.a = 0.15;
			canvas.draw(RectShape::new(self.box_to(start), fill).border(monet[MonetRole::Primary], 1.0));
		}

		// Playhead vertical line
		let ph_x = self.to_screen(plot, self.playhead, 0.0).x;
		canvas.draw(RectShape::new(
			Rect::new(ph_x - 0.75, plot.y(), 1.5, plot.height()),
			monet[MonetRole::Error],
		));

		canvas.pop_clip();
		canvas.pop_clip();
	}

	fn blocks_touch_scroll(&self, _delta: Vec2<f32>) -> bool {
		match self.drag {
			None | Some(CurveDrag::Pan { .. }) => false,
			Some(CurveDrag::Box { .. }) => self.lane_press.is_none_or(|since| since.elapsed() >= TOUCH_HOLD_TIME),
			Some(_) => true,
		}
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		let bounds = self.last_bounds.get();
		let plot = self.plot_rect(bounds);

		match event {
			InputEvent::PointerMoved { position } => {
				self.last_pointer = *position;
				if let Some(drag) = self.drag {
					match drag {
						CurveDrag::Selection { start, from } => {
							self.move_selection(plot, start, from, *position);
							ctx.request_redraw();
						}
						CurveDrag::Box { .. } => ctx.request_redraw(),
						CurveDrag::InTangent { track_idx, kf_idx } => {
							let (t, v) = self.to_curve(plot, *position);
							if let Some(track) = self.tracks.get_mut(track_idx)
								&& !track.locked
								&& let Some(kf) = track.keyframes.get_mut(kf_idx)
							{
								kf.in_tangent = Vec2::new((t - kf.time).min(0.0), v - kf.value);
								self.changed();
								ctx.request_redraw();
							}
						}
						CurveDrag::OutTangent { track_idx, kf_idx } => {
							let (t, v) = self.to_curve(plot, *position);
							if let Some(track) = self.tracks.get_mut(track_idx)
								&& !track.locked
								&& let Some(kf) = track.keyframes.get_mut(kf_idx)
							{
								kf.out_tangent = Vec2::new((t - kf.time).max(0.0), v - kf.value);
								self.changed();
								ctx.request_redraw();
							}
						}
						CurveDrag::Pan {
							start,
							orig_min_t,
							orig_max_t,
							orig_min_v,
							orig_max_v,
						} => {
							let dx = position.x - start.x;
							let dy = position.y - start.y;
							let t_span = (orig_max_t - orig_min_t).max(0.1);
							let dt = -(dx / plot.width().max(1.0)) * t_span;
							let dv = (dy / plot.height().max(1.0)) * (orig_max_v - orig_min_v);
							self.time_min = (orig_min_t + dt).max(0.0);
							self.time_max = self.time_min + t_span;
							self.value_min = orig_min_v + dv;
							self.value_max = orig_max_v + dv;
							ctx.request_redraw();
						}
					}
					return EventResponse::Handled;
				}

				// Hover feedback for handles and keyframe nodes
				let mut new_hov = None;
				if let Some((ti, ki)) = self.active()
					&& let Some(track) = self.tracks.get(ti)
					&& !track.muted
					&& let Some(kf) = track.keyframes.get(ki)
					&& kf.interp == KeyframeInterp::Bezier
				{
					let h_in = self.to_screen(plot, kf.time + kf.in_tangent.x.min(0.0), kf.value + kf.in_tangent.y);
					let h_out = self.to_screen(plot, kf.time + kf.out_tangent.x.max(0.0), kf.value + kf.out_tangent.y);
					if (*position - h_in).length() <= HANDLE_HIT_RADIUS {
						new_hov = Some(CurveHover::InTangent(ti, ki));
					} else if (*position - h_out).length() <= HANDLE_HIT_RADIUS {
						new_hov = Some(CurveHover::OutTangent(ti, ki));
					}
				}
				if new_hov.is_none() {
					new_hov = self.key_at(plot, *position).map(|(t, k)| CurveHover::Keyframe(t, k));
				}
				if new_hov != self.hovered {
					self.hovered = new_hov;
					ctx.request_redraw();
				}
				EventResponse::Ignored
			}

			InputEvent::PointerButton {
				button: MouseButton::Middle | MouseButton::Right,
				state: ButtonState::Pressed,
				position,
			} => {
				self.drag = Some(CurveDrag::Pan {
					start: *position,
					orig_min_t: self.time_min,
					orig_max_t: self.time_max,
					orig_min_v: self.value_min,
					orig_max_v: self.value_max,
				});
				EventResponse::Handled
			}

			InputEvent::PointerButton {
				button: MouseButton::Middle | MouseButton::Right,
				state: ButtonState::Released,
				..
			} => {
				if matches!(self.drag, Some(CurveDrag::Pan { .. })) {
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
				// 1. Check tangent handles of currently selected keyframe
				if let Some((ti, ki)) = self.active()
					&& let Some(track) = self.tracks.get(ti)
					&& !track.muted
					&& !track.locked
					&& let Some(kf) = track.keyframes.get(ki)
					&& kf.interp == KeyframeInterp::Bezier
				{
					let h_in = self.to_screen(plot, kf.time + kf.in_tangent.x.min(0.0), kf.value + kf.in_tangent.y);
					if (*position - h_in).length() <= HANDLE_HIT_RADIUS {
						self.drag = Some(CurveDrag::InTangent { track_idx: ti, kf_idx: ki });
						return EventResponse::Handled;
					}
					let h_out = self.to_screen(plot, kf.time + kf.out_tangent.x.max(0.0), kf.value + kf.out_tangent.y);
					if (*position - h_out).length() <= HANDLE_HIT_RADIUS {
						self.drag = Some(CurveDrag::OutTangent { track_idx: ti, kf_idx: ki });
						return EventResponse::Handled;
					}
				}

				self.last_pointer = *position;
				ctx.request_redraw();
				if let Some(key) = self.key_at(plot, *position) {
					select_key(&mut self.selection, key, ctx.modifiers());
					if self.selection.contains(&key) && !self.fixed_keys {
						let place = |&(t, k): &Key| {
							let key = self.tracks.get(t).filter(|track| !track.locked)?.keyframes.get(k)?;
							Some(((t, k), Vec2::new(key.time, key.value)))
						};
						self.moving = self.selection.iter().filter_map(place).collect();
						self.drag = Some(CurveDrag::Selection { start: *position, from: self.tracks[key.0].keyframes[key.1].time });
					}
				} else {
					self.lane_press = Some(Instant::now());
					self.drag = Some(CurveDrag::Box { start: *position });
				}
				EventResponse::Handled
			}

			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Released,
				..
			} => {
				if let Some(drag) = self.drag.take() {
					match drag {
						CurveDrag::Selection { .. } => sort_tracks(&mut self.tracks, &mut self.selection),
						CurveDrag::Box { start } => {
							if !(ctx.modifiers().shift || ctx.modifiers().command()) {
								self.selection.clear();
							}
							let area = self.box_to(start);
							let inside = |key: &Keyframe| area.contains_point(self.to_screen(plot, key.time, key.value));
							let found: Vec<_> = self.keys().filter(|(key, k)| inside(k) && !self.selection.contains(key)).map(|(key, _)| key).collect();
							self.selection.extend(found);
						}
						_ => {}
					}
					self.submit();
					ctx.request_redraw();
					return EventResponse::Handled;
				}
				EventResponse::Ignored
			}

			InputEvent::TouchScroll { delta } => {
				self.pan(plot, *delta);
				ctx.request_redraw();
				EventResponse::Handled
			}

			InputEvent::PointerScroll { delta } if ctx.is_touch() => {
				self.pan(plot, *delta);
				ctx.request_redraw();
				EventResponse::Handled
			}

			InputEvent::Key { key_name, pressed: true, .. } => {
				if matches!(key_name.as_str(), "Delete" | "Backspace") && !self.selection.is_empty() && !self.fixed_keys {
					remove_keys(&mut self.tracks, &std::mem::take(&mut self.selection));
					self.changed();
					self.submit();
				} else if !(ctx.modifiers().command() && self.command(key_name)) {
					return EventResponse::Ignored;
				}
				ctx.request_redraw();
				EventResponse::Handled
			}

			InputEvent::PointerCancel => {
				if matches!(self.drag.take(), Some(CurveDrag::Selection { .. })) {
					for ((t, k), was) in std::mem::take(&mut self.moving) {
						if let Some(key) = self.tracks.get_mut(t).and_then(|track| track.keyframes.get_mut(k)) {
							(key.time, key.value) = (was.x, was.y);
						}
					}
					self.changed();
				}
				self.submit();
				ctx.request_redraw();
				EventResponse::Handled
			}

			InputEvent::PointerScroll { delta } => {
				if delta.x.abs() > 0.01 {
					let span = (self.time_max - self.time_min).max(0.1);
					let shift = -delta.x * span * 0.06;
					self.time_min = (self.time_min + shift).max(0.0);
					self.time_max = self.time_min + span;
				}
				if delta.y.abs() > 0.01 {
					let frac = ((self.last_pointer.x - plot.x()) / plot.width().max(1.0)).clamp(0.0, 1.0);
					let old_span = (self.time_max - self.time_min).max(0.1);
					let t_anchor = self.time_min + frac * old_span;
					let factor = if delta.y > 0.0 { 1.0 / 1.12 } else { 1.12 };
					let new_span = (old_span * factor).clamp(0.5, 120.0);
					let new_min = (t_anchor - frac * new_span).max(0.0);
					self.time_min = new_min;
					self.time_max = new_min + new_span;
				}
				ctx.request_redraw();
				EventResponse::Handled
			}

			_ => EventResponse::Ignored,
		}
	}

	fn cursor(&self) -> Cursor {
		match self.drag {
			Some(CurveDrag::Pan { .. }) => Cursor::Grabbing,
			Some(CurveDrag::Selection { .. } | CurveDrag::InTangent { .. } | CurveDrag::OutTangent { .. }) => Cursor::Move,
			Some(CurveDrag::Box { .. }) => Cursor::Crosshair,
			None => Cursor::Default,
		}
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"playhead" => self.playhead = value.expect_f32()?.max(0.0),
			"time_min" => self.time_min = value.expect_f32()?,
			"time_max" => self.time_max = value.expect_f32()?,
			"value_min" => self.value_min = value.expect_f32()?,
			"value_max" => self.value_max = value.expect_f32()?,
			"fps" => self.fps = value.expect_f32()?.clamp(1.0, 240.0),
			"snap" => self.snap = value.expect_bool()?,
			"color" => self.background = Some(value.expect_dcolor()?),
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
		matches!(name, "on_curve_changed" | "on_submit")
	}

	fn bind_method(&mut self, method_name: &str, callback: MethodCallback) -> bool {
		match method_name {
			"on_curve_changed" => self.on_curve_changed = Some(callback),
			"on_submit" => self.on_submit = Some(callback),
			_ => return false,
		}
		true
	}
}


#[derive(Default)]
pub struct CurveEditorBuilder {
	inner: CurveEditor,
}

impl CurveEditorBuilder {
	pub fn new() -> Self {
		Self {
			inner: CurveEditor::default(),
		}
	}

	pub fn tracks(mut self, tracks: Vec<TimelineTrack>) -> Self {
		self.inner.tracks = tracks;
		self
	}

	pub fn time_range(mut self, min: f32, max: f32) -> Self {
		self.inner.time_min = min;
		self.inner.time_max = max.max(min + 0.1);
		self
	}

	pub fn value_range(mut self, min: f32, max: f32) -> Self {
		self.inner.value_min = min;
		self.inner.value_max = max.max(min + 0.1);
		self
	}

	pub fn on_curve_changed<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_curve_changed = Some(MethodCallback::new(callback));
		self
	}

	pub fn fixed_keys(mut self, fixed: bool) -> Self {
		self.inner.fixed_keys = fixed;
		self
	}

	pub fn on_submit<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_submit = Some(MethodCallback::new(callback));
		self
	}

	pub fn build(self) -> CurveEditor {
		self.inner
	}
}

impl From<CurveEditorBuilder> for CurveEditor {
	fn from(builder: CurveEditorBuilder) -> Self {
		builder.build()
	}
}


#[cfg(test)]
mod tests {
	use std::rc::Rc;

	use nimbus_core::UiTree;

	use super::*;

	#[test]
	fn a_box_selects_a_drag_moves_and_delete_removes() {
		let submits = Rc::new(Cell::new(0));
		let count = Rc::clone(&submits);
		let keys = [1.0, 2.0, 5.0].map(|t| Keyframe::new(t, 0.0)).to_vec();
		let editor = CurveEditorBuilder::new().tracks(vec![TimelineTrack::new("a").with_keyframes(keys)]).on_submit(move || count.set(count.get() + 1));
		let mut tree = UiTree::new();
		let id = tree.insert_root(editor.build());
		tree.layout_all(Vec2::new(700.0, 300.0));
		let view = tree.get_widget::<CurveEditor>(id).unwrap();
		view.last_bounds.set(tree.bounds(id));
		let plot = view.plot_rect(tree.bounds(id));
		let at = |t: f32, v: f32| tree.get_widget::<CurveEditor>(id).unwrap().to_screen(plot, t, v);
		let [from, to, first, moved] = [at(0.5, 0.5), at(2.5, -0.5), at(1.0, 0.0), at(2.0, 0.5)];
		let mut drag = |from: Vec2<f32>, to: Vec2<f32>| {
			tree.dispatch_pointer_move(from);
			tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Pressed, from);
			tree.dispatch_pointer_move(to);
			tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Released, to);
		};
		drag(from, to);
		drag(first, moved);
		let view = tree.get_widget::<CurveEditor>(id).unwrap();
		assert_eq!((view.selection.clone(), submits.get()), (vec![(0, 0), (0, 1)], 1));
		let places: Vec<_> = view.tracks[0].keyframes.iter().map(|k| ((k.time * 10.0).round(), (k.value * 10.0).round())).collect();
		assert_eq!(places, [(20.0, 5.0), (30.0, 5.0), (50.0, 0.0)]);
		tree.dispatch_key(&InputEvent::Key { key_name: "Delete".into(), text: None, pressed: true });
		assert_eq!((tree.get_widget::<CurveEditor>(id).unwrap().tracks[0].keyframes.len(), submits.get()), (1, 2));
	}
}
