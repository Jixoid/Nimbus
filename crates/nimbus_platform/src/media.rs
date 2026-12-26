// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;


#[derive(Clone, Debug)]
pub struct MediaArtwork {
	pub width: u32,
	pub height: u32,
	/// RGBA8 pixels (`width * height * 4` bytes).
	pub rgba: Vec<u8>,
}

#[derive(Clone, Debug, Default)]
pub struct MediaMetadata {
	pub title: String,
	pub artist: String,
	pub album: String,
	pub duration: Option<Duration>,
	pub artwork: Option<MediaArtwork>,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum MediaPlaybackState {
	#[default]
	Stopped,
	Playing,
	Paused,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MediaAction {
	Play,
	Pause,
	Toggle,
	Next,
	Previous,
	Stop,
	Seek(Duration),
}

type ActionCallback = Arc<dyn Fn(MediaAction) + Send + Sync + 'static>;

static MEDIA_CALLBACK: OnceLock<Mutex<Option<ActionCallback>>> = OnceLock::new();

fn callback_slot() -> &'static Mutex<Option<ActionCallback>> {
	MEDIA_CALLBACK.get_or_init(|| Mutex::new(None))
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn dispatch_media_action(action: MediaAction) {
	let cb = callback_slot().lock().unwrap().clone();
	if let Some(cb) = cb {
		cb(action);
	}
}


/// Bridge to the OS media session (Android `MediaSession` + foreground notification, Linux MPRIS).
pub struct MediaSession {
	#[cfg(target_os = "linux")]
	linux: Option<linux::MprisHandle>,
}

impl MediaSession {
	pub fn new(app_name: impl Into<String>, on_action: impl Fn(MediaAction) + Send + Sync + 'static) -> Self {
		let app_name = app_name.into();
		let cb: ActionCallback = Arc::new(on_action);
		*callback_slot().lock().unwrap() = Some(cb.clone());

		#[cfg(target_os = "linux")]
		let linux = linux::spawn(app_name, cb);
		#[cfg(not(target_os = "linux"))]
		let _ = app_name;

		Self {
			#[cfg(target_os = "linux")]
			linux,
		}
	}

	pub fn set_metadata(&self, meta: &MediaMetadata) {
		#[cfg(target_os = "android")]
		crate::dialog::android::media_set_metadata(meta);
		#[cfg(target_os = "linux")]
		if let Some(h) = &self.linux {
			h.set_metadata(meta.clone());
		}
		#[cfg(not(any(target_os = "android", target_os = "linux")))]
		let _ = meta;
	}

	pub fn set_playback(&self, state: MediaPlaybackState, position: Duration) {
		#[cfg(target_os = "android")]
		crate::dialog::android::media_set_playback(state, position);
		#[cfg(target_os = "linux")]
		if let Some(h) = &self.linux {
			h.set_playback(state, position);
		}
		#[cfg(not(any(target_os = "android", target_os = "linux")))]
		let _ = (state, position);
	}

	pub fn set_active(&self, active: bool) {
		#[cfg(target_os = "android")]
		crate::dialog::android::media_set_active(active);
		#[cfg(target_os = "linux")]
		if let Some(h) = &self.linux {
			h.set_active(active);
		}
		#[cfg(not(any(target_os = "android", target_os = "linux")))]
		let _ = active;
	}
}

impl Drop for MediaSession {
	fn drop(&mut self) {
		self.set_active(false);
		*callback_slot().lock().unwrap() = None;
	}
}


#[cfg(target_os = "linux")]
mod linux {
	use std::collections::HashMap;
	use std::sync::mpsc::{self, Sender};
	use std::sync::{Arc, Mutex};
	use std::thread;
	use std::time::Duration;

	use zbus::blocking::connection::Builder as ConnBuilder;
	use zbus::interface;
	use zbus::zvariant::{ObjectPath, Value};

	use super::{ActionCallback, MediaAction, MediaMetadata, MediaPlaybackState};

	enum Msg {
		Meta(MediaMetadata),
		Playback(MediaPlaybackState, Duration),
		Active(bool),
		Shutdown,
	}

	pub struct MprisHandle {
		tx: Sender<Msg>,
	}

	impl MprisHandle {
		pub fn set_metadata(&self, meta: MediaMetadata) {
			let _ = self.tx.send(Msg::Meta(meta));
		}

		pub fn set_playback(&self, state: MediaPlaybackState, position: Duration) {
			let _ = self.tx.send(Msg::Playback(state, position));
		}

		pub fn set_active(&self, active: bool) {
			let _ = self.tx.send(Msg::Active(active));
		}
	}

	impl Drop for MprisHandle {
		fn drop(&mut self) {
			let _ = self.tx.send(Msg::Shutdown);
		}
	}

	struct SharedState {
		meta: MediaMetadata,
		playback: MediaPlaybackState,
		position: Duration,
		identity: String,
	}

	struct RootIface {
		state: Arc<Mutex<SharedState>>,
	}

	#[interface(name = "org.mpris.MediaPlayer2")]
	impl RootIface {
		#[zbus(property)]
		fn can_quit(&self) -> bool {
			false
		}
		#[zbus(property)]
		fn can_raise(&self) -> bool {
			false
		}
		#[zbus(property)]
		fn has_track_list(&self) -> bool {
			false
		}
		#[zbus(property)]
		fn identity(&self) -> String {
			self.state.lock().unwrap().identity.clone()
		}
		#[zbus(property)]
		fn supported_uri_schemes(&self) -> Vec<String> {
			Vec::new()
		}
		#[zbus(property)]
		fn supported_mime_types(&self) -> Vec<String> {
			Vec::new()
		}
		fn raise(&self) {}
		fn quit(&self) {}
	}

	struct PlayerIface {
		state: Arc<Mutex<SharedState>>,
		on_action: ActionCallback,
	}

	#[interface(name = "org.mpris.MediaPlayer2.Player")]
	impl PlayerIface {
		fn next(&self) {
			(self.on_action)(MediaAction::Next);
		}
		fn previous(&self) {
			(self.on_action)(MediaAction::Previous);
		}
		fn pause(&self) {
			(self.on_action)(MediaAction::Pause);
		}
		fn play_pause(&self) {
			(self.on_action)(MediaAction::Toggle);
		}
		fn stop(&self) {
			(self.on_action)(MediaAction::Stop);
		}
		fn play(&self) {
			(self.on_action)(MediaAction::Play);
		}
		fn set_position(&self, _track_id: ObjectPath<'_>, position_us: i64) {
			(self.on_action)(MediaAction::Seek(Duration::from_micros(position_us.max(0) as u64)));
		}

		#[zbus(property)]
		fn playback_status(&self) -> String {
			match self.state.lock().unwrap().playback {
				MediaPlaybackState::Playing => "Playing",
				MediaPlaybackState::Paused => "Paused",
				MediaPlaybackState::Stopped => "Stopped",
			}
			.to_string()
		}

		#[zbus(property)]
		fn metadata(&self) -> HashMap<String, Value<'static>> {
			let st = self.state.lock().unwrap();
			let mut map = HashMap::new();
			map.insert(
				"mpris:trackid".to_string(),
				Value::from(ObjectPath::from_static_str_unchecked("/org/qaos/nimbus/track/0")),
			);
			map.insert("xesam:title".to_string(), Value::from(st.meta.title.clone()));
			if !st.meta.artist.is_empty() {
				map.insert("xesam:artist".to_string(), Value::from(vec![st.meta.artist.clone()]));
			}
			if !st.meta.album.is_empty() {
				map.insert("xesam:album".to_string(), Value::from(st.meta.album.clone()));
			}
			if let Some(dur) = st.meta.duration {
				map.insert("mpris:length".to_string(), Value::from(dur.as_micros() as i64));
			}
			map
		}

		#[zbus(property)]
		fn position(&self) -> i64 {
			self.state.lock().unwrap().position.as_micros() as i64
		}

		#[zbus(property)]
		fn can_go_next(&self) -> bool {
			true
		}
		#[zbus(property)]
		fn can_go_previous(&self) -> bool {
			true
		}
		#[zbus(property)]
		fn can_play(&self) -> bool {
			true
		}
		#[zbus(property)]
		fn can_pause(&self) -> bool {
			true
		}
		#[zbus(property)]
		fn can_seek(&self) -> bool {
			true
		}
		#[zbus(property)]
		fn can_control(&self) -> bool {
			true
		}
	}

	fn sanitize_bus_name(app_name: &str) -> String {
		let clean: String = app_name
			.chars()
			.filter(|c| c.is_ascii_alphanumeric() || *c == '_')
			.collect();
		if clean.is_empty() { "NimbusApp".to_string() } else { clean }
	}

	pub fn spawn(app_name: String, on_action: ActionCallback) -> Option<MprisHandle> {
		let (tx, rx) = mpsc::channel();
		let state = Arc::new(Mutex::new(SharedState {
			meta: MediaMetadata::default(),
			playback: MediaPlaybackState::Stopped,
			position: Duration::ZERO,
			identity: app_name.clone(),
		}));
		let state_thread = state.clone();
		let bus_name = format!("org.mpris.MediaPlayer2.{}", sanitize_bus_name(&app_name));

		thread::Builder::new()
			.name("nimbus-mpris".to_string())
			.spawn(move || {
				let Ok(conn) = ConnBuilder::session()
					.and_then(|b| b.name(bus_name.as_str()))
					.and_then(|b| b.serve_at("/org/mpris/MediaPlayer2", RootIface { state: state_thread.clone() }))
					.and_then(|b| {
						b.serve_at(
							"/org/mpris/MediaPlayer2",
							PlayerIface {
								state: state_thread.clone(),
								on_action,
							},
						)
					})
					.and_then(|b| b.build())
				else {
					return;
				};

				let Ok(iface_ref) = conn.object_server().interface::<_, PlayerIface>("/org/mpris/MediaPlayer2") else {
					return;
				};

				while let Ok(msg) = rx.recv() {
					match msg {
						Msg::Meta(meta) => {
							state_thread.lock().unwrap().meta = meta;
							let _ = zbus::block_on(async {
								iface_ref.get().metadata_changed(iface_ref.signal_emitter()).await
							});
						}
						Msg::Playback(playback, position) => {
							{
								let mut st = state_thread.lock().unwrap();
								st.playback = playback;
								st.position = position;
							}
							let _ = zbus::block_on(async {
								iface_ref.get().playback_status_changed(iface_ref.signal_emitter()).await
							});
						}
						Msg::Active(false) => {
							state_thread.lock().unwrap().playback = MediaPlaybackState::Stopped;
							let _ = zbus::block_on(async {
								iface_ref.get().playback_status_changed(iface_ref.signal_emitter()).await
							});
						}
						Msg::Active(true) => {}
						Msg::Shutdown => break,
					}
				}
			})
			.ok()?;

		Some(MprisHandle { tx })
	}
}
