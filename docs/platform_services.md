# Platform Services

`nimbus_platform` exposes lightweight, optional OS bridges without pulling in AndroidX or `kotlin-stdlib` bytecode.

## Runtime Permissions (`nimbus_platform::permissions`)

```rust
use nimbus::platform::{has_permission, request_permission_async};

if !has_permission("android.permission.READ_MEDIA_AUDIO") {
    request_permission_async("android.permission.READ_MEDIA_AUDIO", |granted| {
        // Handle result on your task queue
    });
}
```

On non-Android platforms, `has_permission` returns `true` and `request_permissions_async` resolves immediately with all entries granted.

## Location (`nimbus_platform::location`)

```rust
use nimbus::platform::{request_location_async, supports_location};

if supports_location() {
    request_location_async(|found| {
        // Ok(Location { latitude, longitude, accuracy_m }), or why it is not known
    });
}
```

Asks for the permission itself. The manifest has to list `ACCESS_FINE_LOCATION` and `ACCESS_COARSE_LOCATION`. Only Android has it for now; other platforms answer `Err(LocationError::Unsupported)`.

## Unsaved Work

- `Window::set_on_close_request` runs when the user closes a window. Return `false` to keep it open, ask what to do, and call `Window::close` later.
- `Application::set_on_suspend` runs when an Android application goes to the background, where the system may end it without notice.
- `PickedFile::from_uri` opens a file from an earlier run again. On Android, call `persist_permission` on it when it is picked.

## Links

`nimbus_platform::open_url(url)` opens a page in the browser of the user. It returns `false` if there is none.

## Native Notifications (`nimbus_platform::notification`)

- **Android:** `NotificationChannel` + `NotificationManager.notify` via `NimbusActivity`.
- **Linux:** `org.freedesktop.Notifications` over D-Bus (`zbus`).
- **Browsers:** the Notifications API.
- **Windows:** not supported yet; `show` returns an error.

```rust
use nimbus::platform::Notification;

let _ = Notification::new("Download Complete")
    .body("Track saved locally")
    .channel("downloads", "Downloads")
    .id(42)
    .show();
```

On Android 13+ (API 33+), declare and request `android.permission.POST_NOTIFICATIONS` before posting user-visible notifications.

What goes on for a while, such as a timer, can stay and have buttons:

```rust
use nimbus::platform::{Notification, set_notification_handler};

set_notification_handler(|id, action| println!("{action} of {id}"));
let _ = Notification::new("Tea")
    .countdown_to(end)
    .progress(0.4)
    .live("")
    .action("pause", "Pause")
    .show();
```

- `pinned` keeps it until `cancel_notification`, and `countdown_to` lets Android count down without the application.
- `live` asks for a live update on Android 16: a chip in the status bar and a place on the lock screen. Declare `android.permission.POST_PROMOTED_NOTIFICATIONS` for it. The user can turn them off, and it is an ordinary pinned notification then, as on older versions.
- Buttons work only while the process is alive. An application whose buttons have to work without it needs a receiver of its own.
- Linux shows the progress and the buttons if its server can, and no countdown. Browsers show neither.

## Animation Speed (`nimbus_platform::animation`)

Every `Animated` takes as long as the user wants: `animation_scale()` is the setting of the system times that of the application (`set_animation_scale`). 0.5 is twice as fast, and 0 ends animations at once.

- **Android:** `ANIMATOR_DURATION_SCALE`, the animator duration in the developer options.
- **KDE:** `AnimationDurationFactor`, through the settings portal.
- **Others:** only whether motion is reduced, so the scale is 1 or 0. This needs `follow_system_theme`.

Scrolling that goes on after a finger was lifted, long presses and the like keep their speed. `Animated::set_target_spring_from` goes on with the speed of a finger.

## Keeping the Screen On (`nimbus_platform::awake`)

```rust
use nimbus::platform::KeepAwake;

let awake = KeepAwake::new("Bedside clock");
// The screen may turn off again when it is dropped.
drop(awake);
```

Several may exist at once; the screen stays on until the last one is gone. No permission is needed.

- **Android:** `FLAG_KEEP_SCREEN_ON`, which counts while the window is visible.
- **Linux:** the Inhibit portal, else `org.freedesktop.ScreenSaver`. Some desktops show the reason to the user.
- **Windows:** `SetThreadExecutionState`.
- **macOS:** a power assertion.
- **Browsers:** the Screen Wake Lock API, on secure pages. The browser ends it when the page is hidden, and it is asked again when the page is back.

## Short Vibrations (`nimbus_platform::haptics`)

```rust
use nimbus::platform::{Haptic, play_haptic};

play_haptic(Haptic::Tick);
```

Widgets use `EventCtx::vibrate`, and only for what a finger does: the wheels of a picker tick, for example. On Android it goes through `performHapticFeedback`, which needs no permission and follows the setting of the user. Elsewhere it does nothing.

## Native Media Session (`nimbus_platform::media`)

- **Android:** `NimbusMediaService` (`android.media.session.MediaSession` + foreground `Notification.MediaStyle`).
- **Linux:** MPRIS D-Bus interface (`org.mpris.MediaPlayer2` & `org.mpris.MediaPlayer2.Player`).

```rust
use std::time::Duration;
use nimbus::platform::{MediaAction, MediaMetadata, MediaPlaybackState, MediaSession};

let session = MediaSession::new("MyPlayer", |action| match action {
    MediaAction::Play | MediaAction::Pause | MediaAction::Toggle => {}
    MediaAction::Next => {}
    MediaAction::Previous => {}
    MediaAction::Stop => {}
    MediaAction::Seek(pos) => { let _ = pos; }
});

session.set_metadata(&MediaMetadata {
    title: "Song Title".into(),
    artist: "Artist".into(),
    album: "Album".into(),
    duration: Some(Duration::from_secs(180)),
    artwork: None,
});
session.set_playback(MediaPlaybackState::Playing, Duration::ZERO);
```

## Android Integration Notes

1. Compile **all** Kotlin files in `crates/nimbus_platform/android/org/qaos/nimbus/*.kt` (not just `NimbusActivity.kt`).
2. To use `NimbusMediaService`, add the permissions and service entry to your `AndroidManifest.xml`:

```xml
<uses-permission android:name="android.permission.FOREGROUND_SERVICE" />
<uses-permission android:name="android.permission.FOREGROUND_SERVICE_MEDIA_PLAYBACK" />
<uses-permission android:name="android.permission.POST_NOTIFICATIONS" />

<application ...>
    <service
        android:name="org.qaos.nimbus.NimbusMediaService"
        android:exported="false"
        android:foregroundServiceType="mediaPlayback" />
</application>
```

3. While `NimbusMediaService.isActive` is `true`, `NimbusActivity.onDestroy()` skips `Process.killProcess(...)` so audio playback and the media notification stay alive in the background. When the session stops (`set_active(false)`), normal shutdown resumes.
4. An activity of your own can extend `NimbusActivity`, for instance to override `onNewIntent`. Name it in the manifest instead of `NimbusActivity`, with the same `android.app.lib_name`.
5. `WindowBuilder::transparent(true)` shows what is behind the activity, such as the wallpaper. The activity needs a theme that allows it (`Theme.DeviceDefault.Wallpaper.NoTitleBar`), and has to call `window.setFormat(PixelFormat.TRANSLUCENT)` after `super.onCreate`.
6. `Window::set_content_protected(true)` keeps the window out of screenshots, recordings and shared screens. It sets `FLAG_SECURE`, so the activity must not change that flag itself.
