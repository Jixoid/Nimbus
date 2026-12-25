// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use nimbus::core::{
	BoxConstraints, ButtonState, Canvas2D, Cursor, DrawCtx, EventCtx, EventResponse, InputEvent, LayoutCtx, MouseButton, Pen, PenTool, Widget,
	WidgetRegistry,
};
use nimbus::except::*;
use nimbus::math::{Color, Rect, Vec2};
use nimbus::render2d::{CurveShape, Font, RectShape, TextShape};
use nimbus::theme::MonetRole;


pub fn register_widgets(registry: &mut WidgetRegistry) {
	registry.register("demo::pen_pad", || Box::new(PenPad::default()));
}


/// Draws with a pen, a finger or the mouse, and shows all that is known about the pen.
#[derive(Default)]
struct PenPad {
	/// Places and how thick the line is there.
	strokes: Vec<Vec<(Vec2<f32>, f32)>>,
	is_drawing: bool,
	pen: Option<Pen>,
	at: Vec2<f32>,
	/// How many places the last move told.
	places: usize,
	right_clicks: u32,
}

impl PenPad {
	fn erase(&mut self, at: Vec2<f32>) {
		self.strokes.retain(|stroke| stroke.iter().all(|(place, _)| (*place - at).length() > 12.0));
	}

	fn add(&mut self, ctx: &EventCtx, at: Vec2<f32>) {
		if ctx.pen().is_some_and(|pen| pen.tool == PenTool::Eraser || pen.buttons.primary) {
			return self.erase(at);
		}
		let Some(stroke) = self.strokes.last_mut() else { return };
		if ctx.samples().is_empty() {
			stroke.push((at, 1.0 + 6.0 * ctx.pressure().unwrap_or(0.3)));
		}
		stroke.extend(ctx.samples().iter().map(|sample| (sample.position, 0.8 + 9.0 * sample.pressure)));
	}
}

impl Widget for PenPad {
	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		constraints.max_size()
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		let monet = &ctx.theme.monet;
		canvas.draw(RectShape::new(ctx.bounds, monet[MonetRole::SurfaceContainer]).radius(16.0));
		canvas.push_clip(ctx.bounds);
		let ink = monet[MonetRole::OnSurface];
		for stroke in &self.strokes {
			for pair in stroke.windows(2) {
				canvas.draw(CurveShape::line(pair[0].0, pair[1].0, (pair[0].1 + pair[1].1) * 0.5, ink));
			}
		}
		let mut lines = vec![format!("Places in the last move: {}    Right clicks: {}", self.places, self.right_clicks)];
		if let Some(pen) = self.pen {
			let size = 6.0 + 40.0 * pen.pressure;
			let ring = Rect::new(self.at.x - size * 0.5, self.at.y - size * 0.5, size, size);
			let color = if pen.buttons.primary { Color::new(1.0, 0.4, 0.4, 1.0) } else { monet[MonetRole::Primary] };
			canvas.draw(RectShape::new(ring, Color::TRANSPARENT).radius(size * 0.5).border(color, 1.5));
			canvas.draw(CurveShape::line(self.at, self.at + pen.tilt * 60.0, 2.0, color));
			lines.push(format!("{:?}    Pressure: {:.3}    Distance: {:.1}", pen.tool, pen.pressure, pen.distance));
			let tilt = pen.tilt * (180.0 / std::f32::consts::PI);
			lines.push(format!("Tilt: {:.0}, {:.0}    Buttons: {} {}", tilt.x, tilt.y, pen.buttons.primary, pen.buttons.secondary));
		} else {
			lines.push("No pen".into());
		}
		for (i, line) in lines.iter().enumerate() {
			let at = ctx.bounds.min + Vec2::new(16.0, 12.0 + 20.0 * i as f32);
			canvas.draw(TextShape::new(line, Font::of(None, 14.0), 14.0, at, monet[MonetRole::OnSurfaceVariant]));
		}
		canvas.pop_clip();
	}

	fn cursor(&self) -> Cursor {
		Cursor::Crosshair
	}

	fn blocks_touch_scroll(&self, _delta: Vec2<f32>) -> bool {
		true
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		let name = match event {
			InputEvent::PointerMoved { position } => {
				self.at = *position;
				self.places = ctx.samples().len();
				if self.is_drawing {
					self.add(ctx, *position);
				} else if ctx.pen().is_some_and(|pen| pen.is_touching && pen.buttons.primary) {
					self.erase(*position);
				}
				if self.is_drawing { "draw" } else { "hover" }
			}
			InputEvent::PointerButton { button: MouseButton::Left, state, position } => {
				let is_palm = ctx.has_pen() && ctx.is_touch() && ctx.pen().is_none();
				self.is_drawing = *state == ButtonState::Pressed && !is_palm;
				if self.is_drawing {
					self.strokes.push(Vec::new());
					self.add(ctx, *position);
				}
				if self.is_drawing { "down" } else { "up" }
			}
			InputEvent::PointerButton { button: MouseButton::Right, state, .. } => {
				self.right_clicks += u32::from(*state == ButtonState::Pressed);
				if *state == ButtonState::Pressed { "right down" } else { "right up" }
			}
			InputEvent::PointerCancel => {
				self.is_drawing = false;
				"cancel"
			}
			InputEvent::PointerLeft => "left",
			_ => return EventResponse::Ignored,
		};
		self.pen = ctx.pen();
		nimbus_disp!("PEN {name} touch={} places={} {:?}", ctx.is_touch(), ctx.samples().len(), self.pen);
		ctx.request_redraw();
		EventResponse::Handled
	}
}
