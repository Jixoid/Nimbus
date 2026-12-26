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

## Native Notifications (`nimbus_platform::notification`)

- **Android:** `NotificationChannel` + `NotificationManager.notify` via `NimbusActivity`.
- **Linux:** `org.freedesktop.Notifications` over D-Bus (`zbus`).

```rust
use nimbus::platform::Notification;

let _ = Notification::new("Download Complete")
    .body("Track saved locally")
    .channel("downloads", "Downloads")
    .id(42)
    .show();
```

On Android 13+ (API 33+), declare and request `android.permission.POST_NOTIFICATIONS` before posting user-visible notifications.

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
