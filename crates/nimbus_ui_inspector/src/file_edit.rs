// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::cell::Cell;
use std::path::{Path, PathBuf};

use nimbus_core::{Role, Semantics};
use nimbus_core::{
	BoxConstraints, ButtonState, Cursor, DragPayload, DrawCtx, DropEffect, EventCtx, EventResponse, InputEvent, IntoMethod, LayoutCtx,
	MethodCallback, MouseButton, PropertyCtx, PropertyError, PropertyValue, Widget,
};
use nimbus_math::{Rect, Vec2};
use nimbus_platform::dialog::FileDialog;
use nimbus_render2d::{Canvas2D, Font, FontId, RectShape, TextShape};
use nimbus_theme::{DColor, MonetRole};


#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
enum DropHoverState {
	#[default]
	Idle,
	Accepted,
	Rejected,
}

pub struct FileEdit {
	pub title: String,
	pub path: String,
	/// Shown while there is no path. If this is empty, it asks for a file in the language of the user.
	pub placeholder: String,
	pub badge: Option<String>,
	pub accept: Vec<String>,
	pub extensions: Vec<String>,
	/// What the dialog calls the files with these extensions. Empty for "Files".
	pub filter_name: String,
	pub base_dir: Option<PathBuf>,
	pub save_mode: bool,
	pub folder_mode: bool,
	pub font: Option<FontId>,
	pub font_size: f32,
	pub corner_radius: Option<f32>,
	pub background: Option<DColor>,
	pub on_changed: Option<MethodCallback>,

	hover_state: DropHoverState,
	hover_browse: bool,
	hover_clear: bool,
	last_bounds: Cell<Rect<f32>>,
}

impl Default for FileEdit {
	fn default() -> Self {
		Self {
			title: String::new(),
			path: String::new(),
			placeholder: String::new(),
			badge: None,
			accept: vec![
				"nimbus/tree_item".to_string(),
				"nimbus/files".to_string(),
				"mochi/asset".to_string(),
				"file".to_string(),
			],
			extensions: Vec::new(),
			filter_name: String::new(),
			base_dir: None,
			save_mode: false,
			folder_mode: false,
			font: None,
			font_size: 12.5,
			corner_radius: None,
			background: None,
			on_changed: None,
			hover_state: DropHoverState::Idle,
			hover_browse: false,
			hover_clear: false,
			last_bounds: Cell::new(Rect::ZERO),
		}
	}
}

impl FileEdit {
	pub fn new(path: impl Into<String>) -> Self {
		Self {
			path: path.into(),
			..Default::default()
		}
	}

	pub fn builder() -> FileEditBuilder {
		FileEditBuilder::new()
	}

	fn browse_btn_rect(&self, bounds: Rect<f32>) -> Rect<f32> {
		let pad = 4.0;
		let btn_w = 30.0;
		let btn_h = (bounds.height() - pad * 2.0).max(20.0);
		Rect::new(bounds.max.x - pad - btn_w, bounds.y() + pad, btn_w, btn_h)
	}

	fn clear_btn_rect(&self, bounds: Rect<f32>) -> Option<Rect<f32>> {
		if self.path.trim().is_empty() {
			return None;
		}
		let browse = self.browse_btn_rect(bounds);
		let btn_w = 22.0;
		Some(Rect::new(browse.x() - 4.0 - btn_w, browse.y(), btn_w, browse.height()))
	}

	fn accepts_payload(&self, payload: &DragPayload) -> bool {
		let kind_ok = self.accept.is_empty()
			|| self
				.accept
				.iter()
				.any(|pat| pat == "*" || pat.eq_ignore_ascii_case(&payload.kind));
		if !kind_ok {
			return false;
		}
		if self.extensions.is_empty() {
			return true;
		}
		if let Some(raw) = Self::extract_path_from_payload(payload) {
			let lower = raw.to_ascii_lowercase();
			return self
				.extensions
				.iter()
				.any(|ext| lower.ends_with(&format!(".{}", ext.trim_start_matches('.').to_ascii_lowercase())));
		}
		true
	}

	fn extract_path_from_payload(payload: &DragPayload) -> Option<String> {
		if let Some(paths) = payload.data.downcast_ref::<Vec<PathBuf>>()
			&& let Some(first) = paths.first()
		{
			return Some(first.to_string_lossy().into_owned());
		}
		if let Some(p) = payload.data.downcast_ref::<PathBuf>() {
			return Some(p.to_string_lossy().into_owned());
		}
		
		if let Some(val) = &payload.value {
			match val {
				PropertyValue::String(s) if !s.trim().is_empty() => return Some(s.clone()),
				PropertyValue::Array(arr) => {
					if let Some(first) = arr.iter().find_map(|v| v.as_str()) {
						return Some(first.to_string());
					}
				}
				_ => {}
			}
		}
		payload.label().map(String::from)
	}

	fn normalize_path(raw: &str, base_dir: Option<&Path>) -> String {
		let mut s = raw.trim();
		if let Some(rest) = s.strip_prefix("file:") {
			s = rest;
		}
		if let Some(rest) = s.strip_prefix("res://") {
			s = rest;
		}
		let p = Path::new(s);
		if let Some(root) = base_dir {
			if let Ok(rel) = p.strip_prefix(root) {
				return rel.to_string_lossy().replace('\\', "/");
			}
			if let (Ok(cp), Ok(cr)) = (std::fs::canonicalize(p), std::fs::canonicalize(root))
				&& let Ok(rel) = cp.strip_prefix(&cr)
			{
				return rel.to_string_lossy().replace('\\', "/");
			}
		}
		s.replace('\\', "/")
	}

	fn set_path_and_notify(&mut self, new_path: String) {
		self.path = new_path.clone();
		if let Some(cb) = &self.on_changed {
			cb.call1(new_path);
		}
	}

	fn launch_file_dialog(&self, ctx: &mut EventCtx) {
		let mut dlg = FileDialog::new();
		if !self.title.is_empty() {
			dlg = dlg.title(self.title.clone());
		}
		if let Some(dir) = &self.base_dir {
			dlg = dlg.directory(dir.clone());
		}
		if !self.extensions.is_empty() {
			let refs: Vec<&str> = self.extensions.iter().map(|s| s.as_str()).collect();
			let name = match self.filter_name.as_str() {
				"" => nimbus_i18n::own("nimbus-files", "Files"),
				name => name.to_string(),
			};
			dlg = dlg.filter(name, &refs);
		}

		let node_id = ctx.node_id();
		let tasks = ctx.task_queue();
		let base_dir = self.base_dir.clone();

		let handle_picked = move |picked: Option<nimbus_platform::dialog::PickedFile>| {
			if let Some(file) = picked {
				// A browser tells only the name.
				let raw = if file.uri().is_empty() { file.name() } else { file.uri() };
				let normalized = Self::normalize_path(raw, base_dir.as_deref());
				tasks.push_tree(move |tree| {
					if let Some(widget) = tree.get_widget_mut::<FileEdit>(node_id) {
						widget.set_path_and_notify(normalized);
						tree.needs_redraw = true;
					}
				});
			}
		};

		if self.folder_mode {
			dlg.pick_folder_async(handle_picked);
		} else if self.save_mode {
			dlg.save_file_async(handle_picked);
		} else {
			dlg.pick_file_async(handle_picked);
		}
	}
}

impl Widget for FileEdit {
	fn semantics(&self) -> Option<Semantics> {
		Some(Semantics::new(Role::Button, &self.title).value(&self.path))
	}

	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let w = if constraints.max_width.is_finite() {
			constraints.max_width
		} else {
			220.0
		};
		let h = 34.0;
		constraints.constrain(Vec2::new(w, h))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		let monet = &ctx.theme.monet;
		let bounds = ctx.bounds;
		self.last_bounds.set(bounds);
		let radius = self.corner_radius.unwrap_or(ctx.theme.radius.small);

		let (bg, border, border_w) = match self.hover_state {
			DropHoverState::Accepted => (
				monet[MonetRole::PrimaryContainer] * 0.4,
				monet[MonetRole::Primary],
				ctx.theme.stroke.thick,
			),
			DropHoverState::Rejected => (
				monet[MonetRole::ErrorContainer] * 0.4,
				monet[MonetRole::Error],
				ctx.theme.stroke.thick,
			),
			DropHoverState::Idle => (
				self.background.map(|c| c.get(monet)).unwrap_or(monet[MonetRole::SurfaceContainerHigh]),
				if ctx.hovered {
					monet[MonetRole::Primary]
				} else {
					monet[MonetRole::PrimaryOutline] * 0.55
				},
				ctx.theme.stroke.thin,
			),
		};

		canvas.draw(RectShape::new(bounds, bg).radius(radius).border(border, border_w));

		let font = Font::of(self.font, self.font_size);

		let mut x = bounds.x() + 8.0;

		// Optional badge pill
		if let Some(badge) = &self.badge {
			let (bw, bh) = Font::of(self.font, 10.5).measure_text(badge);
			let pill = Rect::new(x, bounds.center().y - (bh + 6.0) * 0.5, bw + 10.0, bh + 6.0);
			canvas.draw(RectShape::new(pill, monet[MonetRole::PrimaryContainer]).radius(ctx.theme.radius.xsmall));
			canvas.draw(TextShape::new(
				badge,
				Font::of(self.font, 10.5),
				10.5,
				Vec2::new(pill.x() + 5.0, pill.center().y - bh * 0.5),
				monet[MonetRole::OnPrimaryContainer],
			));
			x = pill.max.x + 6.0;
		}

		// Right-side Browse (`...`) and Clear (`×`) buttons
		let browse_rect = self.browse_btn_rect(bounds);
		let clear_rect = self.clear_btn_rect(bounds);
		let text_max_x = clear_rect.map(|r| r.x() - 6.0).unwrap_or(browse_rect.x() - 6.0);

		let browse_bg = if self.hover_browse {
			monet[MonetRole::Primary]
		} else {
			monet[MonetRole::SurfaceContainerHighest]
		};
		let browse_fg = if self.hover_browse {
			monet[MonetRole::OnPrimary]
		} else {
			monet[MonetRole::OnSurface]
		};
		canvas.draw(RectShape::new(browse_rect, browse_bg).radius(ctx.theme.radius.xsmall));
		let (dw, dh) = Font::of(self.font, 12.0).measure_text("...");
		canvas.draw(TextShape::new(
			"...",
			Font::of(self.font, 12.0),
			12.0,
			Vec2::new(browse_rect.center().x - dw * 0.5, browse_rect.center().y - dh * 0.5),
			browse_fg,
		));

		if let Some(cr) = clear_rect {
			let cbg = if self.hover_clear {
				monet[MonetRole::ErrorContainer]
			} else {
				monet[MonetRole::SurfaceContainerHighest]
			};
			let cfg = if self.hover_clear {
				monet[MonetRole::OnErrorContainer]
			} else {
				monet[MonetRole::OnSurfaceVariant]
			};
			canvas.draw(RectShape::new(cr, cbg).radius(ctx.theme.radius.xsmall));
			let (cw, ch) = Font::of(self.font, 12.0).measure_text("×");
			canvas.draw(TextShape::new(
				"×",
				Font::of(self.font, 12.0),
				12.0,
				Vec2::new(cr.center().x - cw * 0.5, cr.center().y - ch * 0.5),
				cfg,
			));
		}

		// Clipped path / placeholder text
		let clip_w = (text_max_x - x).max(0.0);
		canvas.push_clip(Rect::new(x, bounds.y(), clip_w, bounds.height()));
		let hint = self.placeholder.is_empty().then(|| nimbus_i18n::own("nimbus-pick-file", "Pick a file or drop it here..."));
		let (display, fg) = if self.path.trim().is_empty() {
			(hint.as_deref().unwrap_or(&self.placeholder), monet[MonetRole::OnSurfaceVariant])
		} else {
			(self.path.as_str(), monet[MonetRole::OnSurface])
		};
		let (_, th) = Font::of(self.font, self.font_size).measure_text(display);
		canvas.draw(TextShape::new(
			&font.fit(display, clip_w),
			font,
			self.font_size,
			Vec2::new(x, bounds.center().y - th * 0.5),
			fg,
		));
		canvas.pop_clip();
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		let bounds = self.last_bounds.get();
		match event {
			InputEvent::PointerMoved { position } => {
				let hb = self.browse_btn_rect(bounds).contains_point(*position);
				let hc = self.clear_btn_rect(bounds).is_some_and(|r| r.contains_point(*position));
				if hb != self.hover_browse || hc != self.hover_clear {
					self.hover_browse = hb;
					self.hover_clear = hc;
					ctx.request_redraw();
				}
				EventResponse::Ignored
			}

			InputEvent::PointerLeft => {
				if self.hover_browse || self.hover_clear {
					self.hover_browse = false;
					self.hover_clear = false;
					ctx.request_redraw();
				}
				EventResponse::Ignored
			}

			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Released,
				position,
			} => {
				if let Some(cr) = self.clear_btn_rect(bounds)
					&& cr.contains_point(*position)
				{
					self.set_path_and_notify(String::new());
					ctx.request_redraw();
					return EventResponse::Handled;
				}
				if bounds.contains_point(*position) {
					self.launch_file_dialog(ctx);
					return EventResponse::Handled;
				}
				EventResponse::Ignored
			}

			InputEvent::DragEnter { payload, .. } | InputEvent::DragOver { payload, .. } => {
				let next = if self.accepts_payload(payload) {
					ctx.set_drop_effect(DropEffect::Link);
					DropHoverState::Accepted
				} else {
					ctx.set_drop_effect(DropEffect::None);
					DropHoverState::Rejected
				};
				if self.hover_state != next {
					self.hover_state = next;
					ctx.request_redraw();
				}
				EventResponse::Handled
			}

			InputEvent::DragLeave => {
				if self.hover_state != DropHoverState::Idle {
					self.hover_state = DropHoverState::Idle;
					ctx.request_redraw();
				}
				EventResponse::Handled
			}

			InputEvent::Drop { payload, .. } => {
				self.hover_state = DropHoverState::Idle;
				if !self.accepts_payload(payload) {
					ctx.request_redraw();
					return EventResponse::Ignored;
				}
				if let Some(raw) = Self::extract_path_from_payload(payload) {
					let normalized = Self::normalize_path(&raw, self.base_dir.as_deref());
					if !normalized.is_empty() {
						self.set_path_and_notify(normalized);
					}
				}
				ctx.request_redraw();
				EventResponse::Handled
			}

			_ => EventResponse::Ignored,
		}
	}

	fn cursor(&self) -> Cursor {
		Cursor::Pointer
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"title" => self.title = value.expect_str()?.to_string(),
			"path" => self.path = value.expect_str()?.to_string(),
			"placeholder" => self.placeholder = value.expect_str()?.to_string(),
			"badge" => self.badge = Some(value.expect_str()?.to_string()),
			"save_mode" => self.save_mode = value.expect_bool()?,
			"folder_mode" => self.folder_mode = value.expect_bool()?,
			"font_size" => self.font_size = value.expect_f32()?.clamp(9.0, 24.0),
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}

	fn is_method(&self, name: &str) -> bool {
		matches!(name, "on_changed")
	}

	fn bind_method(&mut self, method_name: &str, callback: MethodCallback) -> bool {
		if method_name == "on_changed" {
			self.on_changed = Some(callback);
			true
		} else {
			false
		}
	}
}


#[derive(Default)]
pub struct FileEditBuilder {
	inner: FileEdit,
}

impl FileEditBuilder {
	pub fn new() -> Self {
		Self {
			inner: FileEdit::default(),
		}
	}

	pub fn title(mut self, title: impl Into<String>) -> Self {
		self.inner.title = title.into();
		self
	}

	pub fn path(mut self, path: impl Into<String>) -> Self {
		self.inner.path = path.into();
		self
	}

	pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
		self.inner.placeholder = placeholder.into();
		self
	}

	pub fn badge(mut self, badge: impl Into<String>) -> Self {
		self.inner.badge = Some(badge.into());
		self
	}

	pub fn accept(mut self, kinds: impl IntoIterator<Item = impl Into<String>>) -> Self {
		self.inner.accept = kinds.into_iter().map(Into::into).collect();
		self
	}

	pub fn filter(mut self, name: impl Into<String>, extensions: &[&str]) -> Self {
		self.inner.filter_name = name.into();
		self.inner.extensions = extensions.iter().map(|s| (*s).to_string()).collect();
		self
	}

	pub fn base_dir(mut self, dir: impl Into<PathBuf>) -> Self {
		self.inner.base_dir = Some(dir.into());
		self
	}

	pub fn save_mode(mut self, save: bool) -> Self {
		self.inner.save_mode = save;
		self
	}

	pub fn folder_mode(mut self, folder: bool) -> Self {
		self.inner.folder_mode = folder;
		self
	}

	pub fn on_changed<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_changed = Some(MethodCallback::new(callback));
		self
	}

	pub fn build(self) -> FileEdit {
		self.inner
	}
}

impl From<FileEditBuilder> for FileEdit {
	fn from(b: FileEditBuilder) -> Self {
		b.build()
	}
}


#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn file_edit_extracts_from_treeview_and_external_os_drops() {
		let mut fe = FileEdit::builder()
			.filter("Scripts", &["qw"])
			.base_dir("/tmp/proj")
			.build();

		// TreeView payload
		let mut tv_payload = DragPayload::new("nimbus/tree_item", "ignored");
		tv_payload.value = Some(PropertyValue::String("file:res://scripts/player.qw".to_string()));
		assert!(fe.accepts_payload(&tv_payload));
		let p = FileEdit::extract_path_from_payload(&tv_payload).unwrap();
		assert_eq!(FileEdit::normalize_path(&p, fe.base_dir.as_deref()), "scripts/player.qw");

		// External OS dropped file payload
		let os_payload = DragPayload::new("nimbus/files", vec![PathBuf::from("/tmp/proj/scripts/enemy.qw")]);
		assert!(fe.accepts_payload(&os_payload));
		let p2 = FileEdit::extract_path_from_payload(&os_payload).unwrap();
		assert_eq!(FileEdit::normalize_path(&p2, fe.base_dir.as_deref()), "scripts/enemy.qw");

		// Incompatible extension rejected
		let bad_payload = DragPayload::new("nimbus/files", vec![PathBuf::from("/tmp/proj/tex.png")]);
		assert!(!fe.accepts_payload(&bad_payload));

		fe.set_path_and_notify("scripts/enemy.qw".to_string());
		assert_eq!(fe.path, "scripts/enemy.qw");
	}
}
