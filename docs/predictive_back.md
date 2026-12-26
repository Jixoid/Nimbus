# Predictive Back Navigation

Nimbus provides first-class predictive back support across Android 14+ (live edge-swipe progress), Android 10–13 (smooth synthesized transition on discrete back press), and desktops (`MouseButton::Back` or programmatic dispatch).

## How It Works

```text
Android 14+ (API 34+) : OnBackAnimationCallback -> Started / Progressed / Committed / Cancelled
Android 13  (API 33)  : OnBackInvokedCallback   -> Committed
Android 10–12 (29–32) : onBackPressed()         -> Committed
Desktop               : MouseButton::Back       -> Committed
```

1. **Interception is automatic.** Every frame, `AppRunner` asks `window.wants_back()` (true when any visible widget/overlay returns `Widget::wants_back() == true`, or when `Window::set_on_back` is enabled). When nothing wants back (e.g. at the root screen), Nimbus **unregisters** its Android callback so the OS plays its native **predictive back-to-home** animation.
2. **Event routing is top-down.** `UiTree::dispatch_back(event)` delivers `InputEvent::Back(event)` to the topmost visible overlay first (`Dialog`), then visible widgets in reverse draw order (`PageStack`, custom widgets), and finally `Window::set_on_back`.
3. **Graceful animation fallback.** `BackAnimator` handles both live scrubbing (`Started`/`Progressed`) and discrete `Committed` events. When `Committed` arrives from `Idle` (Android 10–13, API 33, Desktop), it synthesizes a short `180 ms` Material 3 ease-out transition before returning `BackStep::Complete`. With `reduced_motion = true`, it completes immediately.
4. **Android 15/16+ `NativeActivity` progress bridge.** When Android delegates progress generation to the app process (`isAppProgressGenerationAllowed()`) for `OnBackAnimationCallback`, `NativeActivity`'s `AInputQueue` receives touch motion before `ViewRootImpl`'s `WindowOnBackInvokedDispatcher`. While an OS back gesture is active, `Window` seamlessly computes smooth Material 3 progress from live touch movement until real OS progress updates take over, suppresses accidental widget touches/scrolls, and still leaves commit/cancel decisions and edge indicators to the system.

## Android Manifest Requirement

Add `android:enableOnBackInvokedCallback="true"` to `<application>` in your `AndroidManifest.xml`:

```xml
<application
    android:label="My App"
    android:enableOnBackInvokedCallback="true"
    ...>
```

## Using `PageStack` (Recommended)

`PageStack` (`qstd::page_stack`) gives you layered Material 3 predictive back with zero boilerplate:

```rust
use nimbus::core::UiTree;
use nimbus::ui::PageStack;

let stack = tree.insert_root(PageStack::new());
let home = tree.insert_child(stack, home_page);
let detail = tree.insert_child(stack, detail_page);
tree.set_visible(detail, false);

PageStack::push_id(&mut tree, stack, home);   // root: wants_back() == false (system back-to-home)
PageStack::push_id(&mut tree, stack, detail); // depth 2: wants_back() == true (predictive pop)
```

During a back gesture:
- The previous page (`home`) becomes visible underneath with a subtle fading scrim.
- The top page (`detail`) scales smoothly toward the opposite edge (`1.0 -> 0.90`) and slides away (`8%` width).
- Releasing past the threshold pops `detail` and fires `on_pop`; cancelling eases it back to rest.

## `Dialog` Support

Closable `Dialog` overlays automatically implement `wants_back()` and scrub their `progress` animation during `Started`/`Progressed`, easing back on `Cancelled` and closing on `Committed`.

## Building a Custom Animated Widget

For custom views, embed `nimbus::core::BackAnimator`:

```rust
struct MySheet {
    open: bool,
    back: BackAnimator,
}

impl Widget for MySheet {
    fn wants_back(&self) -> bool {
        self.open || self.back.is_active()
    }

    fn child_transform(&self, _child: ObjectID) -> Option<([f32; 2], [f32; 2], [f32; 2])> {
        self.back.card_transform(self.bounds)
    }

    fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
        let InputEvent::Back(ev) = *event else { return EventResponse::Ignored };
        if self.back.feed(ev, false) == BackStep::Complete {
            self.open = false;
        }
        ctx.request_redraw();
        EventResponse::Handled
    }
}
```
