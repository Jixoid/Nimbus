// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın

package org.qaos.nimbus

import android.app.AlertDialog
import android.app.NativeActivity
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.database.ContentObserver
import android.graphics.Color
import android.graphics.PointF
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.drawable.Icon
import android.location.Location
import android.location.LocationListener
import android.location.LocationManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Process
import android.provider.DocumentsContract
import android.provider.Settings
import android.provider.OpenableColumns
import android.text.Editable
import android.text.InputType
import android.text.Selection
import android.text.TextUtils
import android.view.ActionMode
import android.view.HapticFeedbackConstants
import android.view.KeyEvent
import android.view.Menu
import android.view.MenuItem
import android.view.View
import android.view.ViewGroup
import android.view.RoundedCorner
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.WindowManager
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.DeleteGesture
import android.view.inputmethod.DeleteRangeGesture
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.HandwritingGesture
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputMethodManager
import android.view.inputmethod.InsertGesture
import android.view.inputmethod.InsertModeGesture
import android.view.inputmethod.JoinOrSplitGesture
import android.view.inputmethod.RemoveSpaceGesture
import android.view.inputmethod.SelectGesture
import android.view.inputmethod.SelectRangeGesture
import android.view.inputmethod.TextAttribute
import android.widget.FrameLayout
import android.window.BackEvent
import android.window.OnBackAnimationCallback
import android.window.OnBackInvokedCallback
import android.window.OnBackInvokedDispatcher
import java.util.Arrays
import java.util.concurrent.Executor
import java.util.concurrent.atomic.AtomicBoolean
import java.util.function.IntConsumer


private const val FILE_REQ_BASE = 0x4E42
private const val NOTIFICATION_ACTION = "org.qaos.nimbus.NOTIFICATION_ACTION"

@Volatile
internal var currentNimbusActivity: NimbusActivity? = null

internal fun dispatchNimbusMediaAction(kind: Int, seekMs: Long) {
    val inst = currentNimbusActivity
    if (inst != null) {
        inst.nativeOnMediaAction(kind, seekMs)
    }
}

open class NimbusActivity: NativeActivity() {
    private var nextActivityCode = FILE_REQ_BASE
    private val pendingActivityRequests = HashMap<Int, Long>()
    private val pendingPermissionRequests = HashMap<Int, Long>()
    private var backInterceptEnabled = false
    private var backCallback: Any? = null
    private var imeView: ImeInputView? = null
    private var imeInputMode: Int = 0
    private val imeEditable: Editable = Editable.Factory.getInstance().newEditable("")

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        currentNimbusActivity = this
        // The view for text input may get the focus at the start; the keyboard waits for showSoftKeyboard.
        window.setSoftInputMode(
            WindowManager.LayoutParams.SOFT_INPUT_STATE_HIDDEN or WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE
        )
        drawBehindBars()
        ensureImeView()
    }

    // NativeActivity waits here for the native thread, but its event loop never ends (winit), and a process
    // can have only one. Going Home/Back only triggers onStop() so background media keeps playing; once
    // onDestroy() runs (e.g. swiped away from Recents), shut down media and end the process so the UI thread
    // never deadlocks in NativeActivity.onDestroy() and relaunching starts cleanly.
    override fun onDestroy() {
        if (currentNimbusActivity === this) {
            currentNimbusActivity = null
        }
        mediaShutdownImmediate(this)
        Process.killProcess(Process.myPid())
        super.onDestroy()
    }

    external fun nativeOnMessageResult(requestId: Long, resultCode: Int)
    external fun nativeOnFileResult(requestId: Long, uris: Array<String>, names: Array<String>)
    external fun nativeOnPermissionResult(requestId: Long, perms: Array<String>, granted: BooleanArray)
    external fun nativeOnLocation(requestId: Long, known: Boolean, latitude: Double, longitude: Double, accuracy: Float)
    external fun nativeOnImeCommit(text: String)
    external fun nativeOnImeKey(keyName: String)
    external fun nativeOnImeSetSelection(start: Int, end: Int)
    external fun nativeOnImeGesture(kind: Int, area: FloatArray, byWord: Boolean, text: String)
    external fun nativeOnTextPanel(action: Int)
    external fun nativeOnInsets(
        left: Int, top: Int, right: Int, bottom: Int, keyboard: Int,
        topLeft: Int, topRight: Int, bottomRight: Int, bottomLeft: Int
    )
    external fun nativeOnAnimationScale(scale: Float)
    external fun nativeOnBackStarted(progress: Float, y: Float, edge: Int)
    external fun nativeOnBackProgressed(progress: Float, y: Float, edge: Int)
    external fun nativeOnBackCommitted()
    external fun nativeOnBackCancelled()
    external fun nativeOnMediaAction(kind: Int, seekMs: Long)
    external fun nativeOnNotificationAction(id: Int, action: String)

    // How fast the user wants animations to be. The activity lives as long as the process, and so does the observer.

    fun startAnimationScale() {
        val name = Settings.Global.ANIMATOR_DURATION_SCALE
        val observer = object : ContentObserver(Handler(mainLooper)) {
            override fun onChange(selfChange: Boolean) {
                nativeOnAnimationScale(Settings.Global.getFloat(contentResolver, name, 1f))
            }
        }
        contentResolver.registerContentObserver(Settings.Global.getUriFor(name), false, observer)
        observer.onChange(true)
    }

    // System Bars

    private var insetsStarted = false

    // Android 15 and later do this by themselves.
    @Suppress("DEPRECATION")
    private fun drawBehindBars() {
        val decor = window.decorView
        window.statusBarColor = Color.TRANSPARENT
        window.navigationBarColor = Color.TRANSPARENT
        val attributes = window.attributes
        if (Build.VERSION.SDK_INT >= 30) {
            window.setDecorFitsSystemWindows(false)
            attributes.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS
        } else {
            decor.systemUiVisibility = decor.systemUiVisibility or
                View.SYSTEM_UI_FLAG_LAYOUT_STABLE or
                View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN or
                View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
            attributes.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
        }
        window.attributes = attributes
        decor.setOnApplyWindowInsetsListener { view, insets ->
            sendInsets(insets)
            view.onApplyWindowInsets(insets)
        }
    }

    // The native methods do not exist before the native side calls this.
    fun startInsets() {
        runOnUiThread {
            insetsStarted = true
            window.decorView.rootWindowInsets?.let { sendInsets(it) }
        }
    }

    // How round a corner of the screen is, in pixels; 0 when it is square or outside the window.
    private fun cornerRadius(insets: WindowInsets, position: Int): Int {
        if (Build.VERSION.SDK_INT >= 31) {
            return insets.getRoundedCorner(position)?.radius ?: 0
        }
        // Before Android 12 only a resource of the system tells it.
        if (isInMultiWindowMode) return 0
        val top = position == RoundedCorner.POSITION_TOP_LEFT || position == RoundedCorner.POSITION_TOP_RIGHT
        val own = systemDimension(if (top) "rounded_corner_radius_top" else "rounded_corner_radius_bottom")
        return if (own > 0) own else systemDimension("rounded_corner_radius")
    }

    private fun systemDimension(name: String): Int {
        val id = resources.getIdentifier(name, "dimen", "android")
        return if (id != 0) resources.getDimensionPixelSize(id) else 0
    }

    @Suppress("DEPRECATION")
    private fun sendInsets(insets: WindowInsets) {
        if (!insetsStarted) return
        val topLeft = cornerRadius(insets, RoundedCorner.POSITION_TOP_LEFT)
        val topRight = cornerRadius(insets, RoundedCorner.POSITION_TOP_RIGHT)
        val bottomRight = cornerRadius(insets, RoundedCorner.POSITION_BOTTOM_RIGHT)
        val bottomLeft = cornerRadius(insets, RoundedCorner.POSITION_BOTTOM_LEFT)
        if (Build.VERSION.SDK_INT >= 30) {
            val bars = insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout())
            val keyboard = insets.getInsets(WindowInsets.Type.ime()).bottom
            nativeOnInsets(
                bars.left, bars.top, bars.right, bars.bottom, keyboard,
                topLeft, topRight, bottomRight, bottomLeft
            )
            return
        }
        val cutout = insets.displayCutout
        val bottom = insets.systemWindowInsetBottom
        nativeOnInsets(
            Math.max(insets.stableInsetLeft, cutout?.safeInsetLeft ?: 0),
            Math.max(insets.stableInsetTop, cutout?.safeInsetTop ?: 0),
            Math.max(insets.stableInsetRight, cutout?.safeInsetRight ?: 0),
            Math.max(insets.stableInsetBottom, cutout?.safeInsetBottom ?: 0),
            if (bottom > insets.stableInsetBottom) bottom else 0,
            topLeft, topRight, bottomRight, bottomLeft
        )
    }

    // Keeps the window out of screenshots, recordings and screens that are not secure.
    fun setSecure(secure: Boolean) {
        runOnUiThread { window.setFlags(if (secure) WindowManager.LayoutParams.FLAG_SECURE else 0, WindowManager.LayoutParams.FLAG_SECURE) }
    }

    fun setKeepScreenOn(on: Boolean) {
        val flag = WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON
        runOnUiThread { window.setFlags(if (on) flag else 0, flag) }
    }

    @Suppress("DEPRECATION")
    fun setDarkBarIcons(dark: Boolean) {
        runOnUiThread {
            if (Build.VERSION.SDK_INT >= 30) {
                val mask = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or
                    WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
                window.insetsController?.setSystemBarsAppearance(if (dark) mask else 0, mask)
            } else {
                val mask = View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR or View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR
                val decor = window.decorView
                val flags = decor.systemUiVisibility
                decor.systemUiVisibility = if (dark) flags or mask else flags and mask.inv()
            }
        }
    }

    // Soft Keyboard / IME
    
    private inner class ImeInputView(ctx: Context) : View(ctx) {
        init {
            isFocusable = true
            isFocusableInTouchMode = true
            defaultFocusHighlightEnabled = false
        }

        override fun onCheckIsTextEditor(): Boolean = true

        override fun onCreateInputConnection(outAttrs: EditorInfo): InputConnection {
            outAttrs.inputType = when (imeInputMode) {
                1 -> InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_SIGNED
                2 -> InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_SIGNED or InputType.TYPE_NUMBER_FLAG_DECIMAL
                3 -> InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
                else -> InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            }
            outAttrs.imeOptions = EditorInfo.IME_FLAG_NO_EXTRACT_UI or EditorInfo.IME_ACTION_DONE
            outAttrs.initialSelStart = Selection.getSelectionStart(imeEditable)
            outAttrs.initialSelEnd = Selection.getSelectionEnd(imeEditable)
            if (Build.VERSION.SDK_INT >= 34) {
                outAttrs.supportedHandwritingGestures = Arrays.asList(
                    DeleteGesture::class.java,
                    DeleteRangeGesture::class.java,
                    SelectGesture::class.java,
                    SelectRangeGesture::class.java,
                    InsertGesture::class.java,
                    InsertModeGesture::class.java,
                    JoinOrSplitGesture::class.java,
                    RemoveSpaceGesture::class.java
                )
            }
            if (Build.VERSION.SDK_INT >= 35) outAttrs.isStylusHandwritingEnabled = true
            if (handwritingWaits) {
                handwritingWaits = false
                post { imm()?.startStylusHandwriting(this) }
            }
            return object : BaseInputConnection(this, true) {
                // What setComposingText told and commitText did not yet.
                private var composing = ""

                override fun getEditable(): Editable = imeEditable

                private fun commit(text: String, newCursorPosition: Int): Boolean {
                    composing = ""
                    val start = getComposingSpanStart(imeEditable)
                    val end = getComposingSpanEnd(imeEditable)
                    if (start >= 0 && end >= 0) nativeOnImeSetSelection(Math.min(start, end), Math.max(start, end))
                    val ok = super.commitText(text, newCursorPosition)
                    if (text.isNotEmpty()) {
                        nativeOnImeCommit(text)
                    } else if (start != end) {
                        nativeOnImeKey("Backspace")
                    }
                    return ok
                }

                override fun replaceText(start: Int, end: Int, text: CharSequence, newCursorPosition: Int, attributes: TextAttribute?): Boolean {
                    removeComposingSpans(imeEditable)
                    composing = ""
                    setSelection(start, end)
                    return if (text.isEmpty() && start != end) deleteSelection() else commit(text.toString(), newCursorPosition)
                }

                override fun performHandwritingGesture(gesture: HandwritingGesture, executor: Executor?, consumer: IntConsumer?) {
                    val isKnown = sendGesture(gesture)
                    val result = if (isKnown) {
                        InputConnection.HANDWRITING_GESTURE_RESULT_SUCCESS
                    } else {
                        InputConnection.HANDWRITING_GESTURE_RESULT_UNSUPPORTED
                    }
                    if (executor != null && consumer != null) executor.execute { consumer.accept(result) }
                }

                private fun deleteSelection(): Boolean {
                    nativeOnImeKey("Backspace")
                    return super.commitText("", 1)
                }

                override fun getCursorCapsMode(reqModes: Int): Int {
                    if (imeInputMode != 0) return 0
                    val pos = Selection.getSelectionStart(imeEditable)
                    val safe = if (pos < 0) 0 else pos
                    return TextUtils.getCapsMode(imeEditable, safe, reqModes)
                }

                override fun setSelection(start: Int, end: Int): Boolean {
                    val len = imeEditable.length
                    val s = if (start < 0) 0 else if (start > len) len else start
                    val e = if (end < 0) 0 else if (end > len) len else end
                    val ok = super.setSelection(s, e)
                    nativeOnImeSetSelection(s, e)
                    val imm = getSystemService(INPUT_METHOD_SERVICE) as? InputMethodManager
                    imm?.updateSelection(this@ImeInputView, s, e, -1, -1)
                    return ok
                }

                override fun commitText(text: CharSequence?, newCursorPosition: Int): Boolean {
                    return commit(text?.toString() ?: "", newCursorPosition)
                }

                override fun setComposingText(text: CharSequence?, newCursorPosition: Int): Boolean {
                    composing = text?.toString() ?: ""
                    return true
                }

                override fun finishComposingText(): Boolean {
                    if (composing.isNotEmpty()) commit(composing, 1)
                    removeComposingSpans(imeEditable)
                    return true
                }

                override fun closeConnection() {
                    // The focus may already be in another field.
                    composing = ""
                    super.closeConnection()
                }

                override fun deleteSurroundingText(beforeLength: Int, afterLength: Int): Boolean {
                    val ok = super.deleteSurroundingText(beforeLength, afterLength)
                    repeat(beforeLength) { nativeOnImeKey("Backspace") }
                    repeat(afterLength) { nativeOnImeKey("Delete") }
                    return ok
                }

                override fun sendKeyEvent(event: KeyEvent): Boolean {
                    if (event.action == KeyEvent.ACTION_DOWN) {
                        when (event.keyCode) {
                            KeyEvent.KEYCODE_DEL -> {
                                nativeOnImeKey("Backspace")
                                return true
                            }
                            KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_NUMPAD_ENTER -> {
                                nativeOnImeKey("Enter")
                                return true
                            }
                            KeyEvent.KEYCODE_DPAD_LEFT -> {
                                nativeOnImeKey("ArrowLeft")
                                return true
                            }
                            KeyEvent.KEYCODE_DPAD_RIGHT -> {
                                nativeOnImeKey("ArrowRight")
                                return true
                            }
                            else -> {
                                val ch = event.unicodeChar
                                if (ch != 0 && !Character.isISOControl(ch)) {
                                    nativeOnImeCommit(String(Character.toChars(ch)))
                                    return true
                                }
                            }
                        }
                    }
                    return super.sendKeyEvent(event)
                }

                override fun performEditorAction(actionCode: Int): Boolean {
                    nativeOnImeKey("Enter")
                    return true
                }
            }
        }
    }

    private fun ensureImeView(): ImeInputView? {
        val existing = imeView
        if (existing != null) return existing
        val root = findViewById<ViewGroup>(android.R.id.content)
            ?: (window?.decorView as? ViewGroup)
            ?: return null
        val view = ImeInputView(this)
        root.addView(view, FrameLayout.LayoutParams(1, 1))
        imeView = view
        return view
    }

    private fun imm() = getSystemService(INPUT_METHOD_SERVICE) as? InputMethodManager

    // Handwriting

    private var handwritingWaits = false

    // The numbers are those of PenGestureKind.
    private fun sendGesture(gesture: HandwritingGesture): Boolean {
        val word = HandwritingGesture.GRANULARITY_WORD
        val other = gesture.fallbackText ?: ""
        when (gesture) {
            is DeleteGesture -> sendGesture(0, gesture.deletionArea, gesture.deletionArea, gesture.granularity == word, other)
            is DeleteRangeGesture ->
                sendGesture(0, gesture.deletionStartArea, gesture.deletionEndArea, gesture.granularity == word, other)
            is SelectGesture -> sendGesture(1, gesture.selectionArea, gesture.selectionArea, gesture.granularity == word, other)
            is SelectRangeGesture ->
                sendGesture(1, gesture.selectionStartArea, gesture.selectionEndArea, gesture.granularity == word, other)
            is InsertGesture -> sendGesture(2, at(gesture.insertionPoint), at(gesture.insertionPoint), false, gesture.textToInsert)
            // What is written next goes there.
            is InsertModeGesture -> sendGesture(2, at(gesture.insertionPoint), at(gesture.insertionPoint), false, "")
            is JoinOrSplitGesture -> sendGesture(3, at(gesture.joinOrSplitPoint), at(gesture.joinOrSplitPoint), false, other)
            is RemoveSpaceGesture -> sendGesture(4, at(gesture.startPoint), at(gesture.endPoint), false, other)
            else -> return false
        }
        return true
    }

    private fun at(point: PointF) = RectF(point.x, point.y, point.x, point.y)

    private fun sendGesture(kind: Int, from: RectF, to: RectF, byWord: Boolean, text: String) {
        val (x, y) = IntArray(2).also { window.decorView.getLocationOnScreen(it) }
        val area = floatArrayOf(
            from.left - x, from.top - y, from.right - x, from.bottom - y,
            to.left - x, to.top - y, to.right - x, to.bottom - y
        )
        nativeOnImeGesture(kind, area, byWord, text)
    }

    fun canHandwrite(): Boolean =
        Build.VERSION.SDK_INT >= 34 && imm()?.isStylusHandwritingAvailable == true

    // Android gives the pen to the keyboard app, which cancels it here. A NativeActivity gets the input before any view,
    // so that no view does this by itself.
    fun startHandwriting(inputMode: Int, left: Int, top: Int, right: Int, bottom: Int) {
        if (Build.VERSION.SDK_INT < 34) return
        runOnUiThread {
            val view = ensureImeView() ?: return@runOnUiThread
            val place = Rect(left, top, right, bottom)
            view.layoutParams = FrameLayout.LayoutParams(place.width(), place.height()).apply {
                leftMargin = place.left
                topMargin = place.top
            }
            val isReady = imm()?.isActive(view) == true && imeInputMode == inputMode
            imeInputMode = inputMode
            if (isReady) {
                imm()?.startStylusHandwriting(view)
                return@runOnUiThread
            }
            handwritingWaits = true
            if (!view.requestFocusFromTouch()) view.requestFocus()
            imm()?.restartInput(view)
        }
    }

    fun updateImeState(text: String, selStart: Int, selEnd: Int) {
        runOnUiThread {
            val len = text.length
            val s = if (selStart < 0) 0 else if (selStart > len) len else selStart
            val e = if (selEnd < 0) 0 else if (selEnd > len) len else selEnd
            if (!text.equals(imeEditable.toString())) {
                imeEditable.replace(0, imeEditable.length, text)
            }
            Selection.setSelection(imeEditable, s, e)
            val view = imeView
            if (view != null) {
                val imm = getSystemService(INPUT_METHOD_SERVICE) as? InputMethodManager
                imm?.updateSelection(view, s, e, -1, -1)
            }
        }
    }

    fun showSoftKeyboard(inputMode: Int) {
        runOnUiThread {
            imeInputMode = inputMode
            val view = ensureImeView() ?: return@runOnUiThread
            if (!view.requestFocusFromTouch()) {
                view.requestFocus()
            }
            view.post {
                if (!view.requestFocusFromTouch()) {
                    view.requestFocus()
                }
                val imm = getSystemService(INPUT_METHOD_SERVICE) as? InputMethodManager
                imm?.restartInput(view)
                val shown = imm?.showSoftInput(view, 0) ?: false
                if (!shown) {
                    if (Build.VERSION.SDK_INT >= 30) {
                        view.windowInsetsController?.show(WindowInsets.Type.ime())
                    }
                    view.postDelayed({
                        if (!view.requestFocusFromTouch()) {
                            view.requestFocus()
                        }
                        val imm2 = getSystemService(INPUT_METHOD_SERVICE) as? InputMethodManager
                        imm2?.restartInput(view)
                        val shown2 = imm2?.showSoftInput(view, 0) ?: false
                        if (!shown2 && Build.VERSION.SDK_INT >= 30) {
                            view.windowInsetsController?.show(WindowInsets.Type.ime())
                        }
                    }, 60L)
                }
            }
        }
    }

    fun hideSoftKeyboard() {
        runOnUiThread {
            val view = imeView ?: window?.decorView
            if (view != null) {
                if (Build.VERSION.SDK_INT >= 30) {
                    view.windowInsetsController?.hide(WindowInsets.Type.ime())
                }
                val imm = getSystemService(INPUT_METHOD_SERVICE) as? InputMethodManager
                imm?.hideSoftInputFromWindow(view.windowToken, 0)
                imeView?.clearFocus()
            }
        }
    }

    // Clipboard and Text Panel

    private fun clipboard() = getSystemService(CLIPBOARD_SERVICE) as? ClipboardManager

    fun clipboardText(): String? {
        val clip = clipboard()?.primaryClip ?: return null
        return if (clip.itemCount > 0) clip.getItemAt(0).coerceToText(this)?.toString() else null
    }

    fun setClipboardText(text: String) {
        clipboard()?.setPrimaryClip(ClipData.newPlainText(null, text))
    }

    /** The numbers are those of Haptic in Rust. */
    fun playHaptic(kind: Int) {
        val constant = when (kind) {
            0 -> HapticFeedbackConstants.CLOCK_TICK
            1 -> HapticFeedbackConstants.CONTEXT_CLICK
            else -> HapticFeedbackConstants.LONG_PRESS
        }
        runOnUiThread { window.decorView.performHapticFeedback(constant) }
    }

    private var textPanel: ActionMode? = null
    private var textPanelItems = 0
    private val textPanelArea = Rect()

    private val textPanelCallback = object : ActionMode.Callback2() {
        // The numbers are those of nativeOnTextPanel. Asking for the description does not count as reading the clipboard.
        private fun fill(menu: Menu): Boolean {
            menu.clear()
            val canPaste = clipboard()?.primaryClipDescription?.hasMimeType("text/*") == true
            if (textPanelItems and 1 != 0) menu.add(Menu.NONE, 0, 0, android.R.string.cut)
            if (textPanelItems and 2 != 0) menu.add(Menu.NONE, 1, 1, android.R.string.copy)
            if (textPanelItems and 4 != 0 && canPaste) menu.add(Menu.NONE, 2, 2, android.R.string.paste)
            if (textPanelItems and 8 != 0) menu.add(Menu.NONE, 3, 3, android.R.string.selectAll)
            return menu.size() > 0
        }

        override fun onCreateActionMode(mode: ActionMode, menu: Menu): Boolean = fill(menu)

        override fun onPrepareActionMode(mode: ActionMode, menu: Menu): Boolean {
            fill(menu)
            return true
        }

        override fun onActionItemClicked(mode: ActionMode, item: MenuItem): Boolean {
            nativeOnTextPanel(item.itemId)
            return true
        }

        override fun onDestroyActionMode(mode: ActionMode) {
            if (textPanel !== mode) return
            textPanel = null
            nativeOnTextPanel(-1)
        }

        override fun onGetContentRect(mode: ActionMode, view: View, outRect: Rect) {
            outRect.set(textPanelArea)
        }
    }

    fun showTextPanel(items: Int, left: Int, top: Int, right: Int, bottom: Int) {
        runOnUiThread {
            textPanelArea.set(left, top, right, bottom)
            val isSame = items == textPanelItems
            textPanelItems = items
            val panel = textPanel
            if (panel == null) {
                textPanel = window.decorView.startActionMode(textPanelCallback, ActionMode.TYPE_FLOATING)
                return@runOnUiThread
            }
            if (!isSame) panel.invalidate()
            panel.invalidateContentRect()
        }
    }

    fun hideTextPanel() {
        runOnUiThread {
            val panel = textPanel
            textPanel = null
            panel?.finish()
        }
    }

    // Native OS Dialogs
    
    private fun finishMessage(done: AtomicBoolean, requestId: Long, code: Int) {
        if (done.compareAndSet(false, true)) {
            nativeOnMessageResult(requestId, code)
        }
    }

    fun showAlertDialog(requestId: Long, title: String?, message: String?, buttonsMode: Int) {
        runOnUiThread {
            val done = AtomicBoolean(false)

            val builder = AlertDialog.Builder(this@NimbusActivity)
            if (!title.isNullOrEmpty()) builder.setTitle(title)
            if (!message.isNullOrEmpty()) builder.setMessage(message)

            // Result codes: 0 = Cancel, 1 = Ok, 2 = Yes, 3 = No
            when (buttonsMode) {
                1 -> { // OkCancel
                    builder.setPositiveButton(android.R.string.ok) { _, _ -> finishMessage(done, requestId, 1) }
                    builder.setNegativeButton(android.R.string.cancel) { _, _ -> finishMessage(done, requestId, 0) }
                }
                2 -> { // YesNo
                    builder.setPositiveButton(android.R.string.yes) { _, _ -> finishMessage(done, requestId, 2) }
                    builder.setNegativeButton(android.R.string.no) { _, _ -> finishMessage(done, requestId, 3) }
                }
                3 -> { // YesNoCancel
                    builder.setPositiveButton(android.R.string.yes) { _, _ -> finishMessage(done, requestId, 2) }
                    builder.setNegativeButton(android.R.string.no) { _, _ -> finishMessage(done, requestId, 3) }
                    builder.setNeutralButton(android.R.string.cancel) { _, _ -> finishMessage(done, requestId, 0) }
                }
                else -> { // Ok
                    builder.setPositiveButton(android.R.string.ok) { _, _ -> finishMessage(done, requestId, 1) }
                }
            }

            builder.setOnCancelListener { finishMessage(done, requestId, 0) }
            builder.setOnDismissListener { finishMessage(done, requestId, 0) }
            builder.show()
        }
    }

    fun openFilePicker(requestId: Long, title: String?, multiple: Boolean, mimeTypes: Array<String>?) {
        runOnUiThread {
            val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
                addCategory(Intent.CATEGORY_OPENABLE)
                addFlags(
                    Intent.FLAG_GRANT_READ_URI_PERMISSION or
                        Intent.FLAG_GRANT_WRITE_URI_PERMISSION or
                        Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION
                )
                type = if (!mimeTypes.isNullOrEmpty()) mimeTypes[0] else "*/*"
                if (mimeTypes != null && mimeTypes.size > 1) {
                    putExtra(Intent.EXTRA_MIME_TYPES, mimeTypes)
                }
                if (multiple) {
                    putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
                }
            }
            launchPicker(requestId, Intent.createChooser(intent, title ?: ""))
        }
    }

    fun saveFilePicker(requestId: Long, defaultName: String?, mimeType: String?) {
        runOnUiThread {
            val intent = Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
                addCategory(Intent.CATEGORY_OPENABLE)
                addFlags(
                    Intent.FLAG_GRANT_READ_URI_PERMISSION or
                        Intent.FLAG_GRANT_WRITE_URI_PERMISSION or
                        Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION
                )
                type = if (!mimeType.isNullOrEmpty()) mimeType else "*/*"
                if (!defaultName.isNullOrEmpty()) {
                    putExtra(Intent.EXTRA_TITLE, defaultName)
                }
            }
            launchPicker(requestId, intent)
        }
    }

    fun openFolderPicker(requestId: Long) {
        runOnUiThread {
            val intent = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).apply {
                addFlags(
                    Intent.FLAG_GRANT_READ_URI_PERMISSION or
                        Intent.FLAG_GRANT_WRITE_URI_PERMISSION or
                        Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION
                )
            }
            launchPicker(requestId, intent)
        }
    }

    private fun launchPicker(requestId: Long, intent: Intent) {
        val code = nextActivityCode++
        pendingActivityRequests[code] = requestId
        try {
            startActivityForResult(intent, code)
        } catch (_: Exception) {
            pendingActivityRequests.remove(code)
            nativeOnFileResult(requestId, emptyArray(), emptyArray())
        }
    }

    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        val requestId = pendingActivityRequests.remove(requestCode)
        if (requestId == null) {
            super.onActivityResult(requestCode, resultCode, data)
            return
        }

        if (resultCode != RESULT_OK || data == null) {
            nativeOnFileResult(requestId, emptyArray(), emptyArray())
            return
        }

        val uris = ArrayList<String>()
        val names = ArrayList<String>()

        val clip = data.clipData
        if (clip != null && clip.itemCount > 0) {
            for (i in 0 until clip.itemCount) {
                val uri = clip.getItemAt(i).uri
                if (uri != null) {
                    uris.add(uri.toString())
                    names.add(queryDisplayName(uri))
                }
            }
        } else {
            val uri = data.data
            if (uri != null) {
                uris.add(uri.toString())
                names.add(queryDisplayName(uri))
            }
        }

        nativeOnFileResult(requestId, uris.toTypedArray(), names.toTypedArray())
    }

    // SAF File Access Helpers
    
    private fun queryDisplayName(uri: Uri): String {
        try {
            val c = contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
            if (c != null) {
                try {
                    if (c.moveToFirst()) {
                        val idx = c.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                        if (idx >= 0) {
                            val name = c.getString(idx)
                            if (name != null) return name
                        }
                    }
                } finally {
                    c.close()
                }
            }
        } catch (_: Exception) {
        }
        return uri.lastPathSegment ?: uri.toString()
    }

    fun openContentFd(uriStr: String, mode: String): Int {
        return try {
            contentResolver.openFileDescriptor(Uri.parse(uriStr), mode)?.detachFd() ?: -1
        } catch (_: Exception) {
            -1
        }
    }

    fun takePersistablePermission(uriStr: String, write: Boolean): Boolean {
        return try {
            var flags = Intent.FLAG_GRANT_READ_URI_PERMISSION
            if (write) {
                flags = flags or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
            }
            contentResolver.takePersistableUriPermission(Uri.parse(uriStr), flags)
            true
        } catch (_: Exception) {
            false
        }
    }

    fun listTreeChildren(treeUriStr: String): Array<String> {
        val result = ArrayList<String>()
        try {
            val treeUri = Uri.parse(treeUriStr)
            val docId = if (DocumentsContract.isDocumentUri(this, treeUri)) {
                DocumentsContract.getDocumentId(treeUri)
            } else {
                DocumentsContract.getTreeDocumentId(treeUri)
            }
            val childrenUri = DocumentsContract.buildChildDocumentsUriUsingTree(treeUri, docId)
            val projection = arrayOf(
                DocumentsContract.Document.COLUMN_DOCUMENT_ID,
                DocumentsContract.Document.COLUMN_DISPLAY_NAME,
                DocumentsContract.Document.COLUMN_MIME_TYPE
            )
            val c = contentResolver.query(childrenUri, projection, null, null, null)
            if (c != null) {
                try {
                    val idIdx = c.getColumnIndex(DocumentsContract.Document.COLUMN_DOCUMENT_ID)
                    val nameIdx = c.getColumnIndex(DocumentsContract.Document.COLUMN_DISPLAY_NAME)
                    val mimeIdx = c.getColumnIndex(DocumentsContract.Document.COLUMN_MIME_TYPE)
                    while (c.moveToNext()) {
                        val childId = if (idIdx >= 0) c.getString(idIdx) else continue
                        if (childId == null) continue
                        val childName = if (nameIdx >= 0) c.getString(nameIdx) ?: childId else childId
                        val mime = if (mimeIdx >= 0) c.getString(mimeIdx) else null
                        val isDir = if (DocumentsContract.Document.MIME_TYPE_DIR.equals(mime)) "1" else "0"
                        val childUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, childId)
                        result.add(childUri.toString())
                        result.add(childName)
                        result.add(isDir)
                    }
                } finally {
                    c.close()
                }
            }
        } catch (_: Exception) {
        }
        return result.toTypedArray()
    }

    // Runtime Permissions

    fun hasPermission(permission: String): Boolean {
        return checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED
    }

    fun requestPermissionsNative(requestId: Long, perms: Array<String>) {
        runOnUiThread {
            val code = nextActivityCode++
            pendingPermissionRequests[code] = requestId
            try {
                requestPermissions(perms, code)
            } catch (_: Exception) {
                pendingPermissionRequests.remove(code)
                nativeOnPermissionResult(requestId, perms, BooleanArray(perms.size))
            }
        }
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        val requestId = pendingPermissionRequests.remove(requestCode)
        if (requestId == null) {
            super.onRequestPermissionsResult(requestCode, permissions, grantResults)
            return
        }
        val names = Array<String>(permissions.size) { i -> permissions[i] }
        val granted = BooleanArray(grantResults.size)
        var i = 0
        while (i < grantResults.size) {
            granted[i] = grantResults[i] == PackageManager.PERMISSION_GRANTED
            i++
        }
        nativeOnPermissionResult(requestId, names, granted)
    }

    fun openUrl(url: String): Boolean {
        return try {
            startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
            true
        } catch (_: Exception) {
            false
        }
    }

    // Location

    private fun finishLocation(done: AtomicBoolean, requestId: Long, location: Location?) {
        if (!done.compareAndSet(false, true)) return
        if (location == null) {
            nativeOnLocation(requestId, false, 0.0, 0.0, 0f)
        } else {
            nativeOnLocation(requestId, true, location.latitude, location.longitude, location.accuracy)
        }
    }

    @Suppress("DEPRECATION")
    fun requestLocation(requestId: Long) {
        runOnUiThread {
            val done = AtomicBoolean(false)
            try {
                val manager = getSystemService(LocationManager::class.java)
                val provider = when {
                    Build.VERSION.SDK_INT >= 31 && manager.isProviderEnabled(LocationManager.FUSED_PROVIDER) -> LocationManager.FUSED_PROVIDER
                    checkSelfPermission(android.Manifest.permission.ACCESS_FINE_LOCATION) == PackageManager.PERMISSION_GRANTED &&
                        manager.isProviderEnabled(LocationManager.GPS_PROVIDER) -> LocationManager.GPS_PROVIDER
                    manager.isProviderEnabled(LocationManager.NETWORK_PROVIDER) -> LocationManager.NETWORK_PROVIDER
                    else -> null
                }
                if (provider == null) {
                    finishLocation(done, requestId, null)
                } else if (Build.VERSION.SDK_INT >= 30) {
                    manager.getCurrentLocation(provider, null, mainExecutor) { location -> finishLocation(done, requestId, location) }
                } else {
                    val listener = object : LocationListener {
                        override fun onLocationChanged(location: Location) {
                            finishLocation(done, requestId, location)
                        }
                        // Abstract before API 30
                        override fun onStatusChanged(provider: String?, status: Int, extras: Bundle?) {}
                        override fun onProviderEnabled(provider: String) {}
                        override fun onProviderDisabled(provider: String) {}
                    }
                    manager.requestSingleUpdate(provider, listener, mainLooper)
                    window.decorView.postDelayed({
                        manager.removeUpdates(listener)
                        finishLocation(done, requestId, null)
                    }, 30_000L)
                }
            } catch (_: Exception) {
                finishLocation(done, requestId, null)
            }
        }
    }

    // Predictive Back Navigation

    fun setBackIntercept(enabled: Boolean) {
        runOnUiThread {
            backInterceptEnabled = enabled
            if (Build.VERSION.SDK_INT >= 33) {
                val dispatcher = onBackInvokedDispatcher
                val existing = backCallback
                if (enabled && existing == null) {
                    val cb = if (Build.VERSION.SDK_INT >= 34) {
                        object : OnBackAnimationCallback {
                            override fun onBackStarted(backEvent: BackEvent) {
                                nativeOnBackStarted(backEvent.progress, backEvent.touchY, backEvent.swipeEdge)
                            }
                            override fun onBackProgressed(backEvent: BackEvent) {
                                nativeOnBackProgressed(backEvent.progress, backEvent.touchY, backEvent.swipeEdge)
                            }
                            override fun onBackInvoked() {
                                nativeOnBackCommitted()
                            }
                            override fun onBackCancelled() {
                                nativeOnBackCancelled()
                            }
                        }
                    } else {
                        OnBackInvokedCallback { nativeOnBackCommitted() }
                    }
                    dispatcher.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT, cb)
                    backCallback = cb
                } else if (!enabled && existing != null) {
                    dispatcher.unregisterOnBackInvokedCallback(existing as OnBackInvokedCallback)
                    backCallback = null
                }
            }
        }
    }

    @Deprecated("Fallback for API 29-32")
    @Suppress("DEPRECATION")
    override fun onBackPressed() {
        if (backInterceptEnabled) {
            nativeOnBackCommitted()
        } else if (mediaServiceActive) {
            moveTaskToBack(true)
        } else {
            super.onBackPressed()
        }
    }

    // Native Notifications

    fun showNotification(
        id: Int, channelId: String, channelName: String, title: String, body: String, silent: Boolean,
        pinned: Boolean, percent: Int, endsAtMs: Long, live: Boolean, shortText: String,
        actionIds: Array<String>, actionLabels: Array<String>,
    ) {
        runOnUiThread {
            val nm = getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager ?: return@runOnUiThread
            val importance = if (silent) NotificationManager.IMPORTANCE_LOW else NotificationManager.IMPORTANCE_DEFAULT
            val channel = NotificationChannel(channelId, channelName, importance)
            if (silent) {
                channel.setSound(null, null)
                channel.enableVibration(false)
            }
            nm.createNotificationChannel(channel)
            val flags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
            val builder = Notification.Builder(this@NimbusActivity, channelId)
            builder.setSmallIcon(android.R.drawable.ic_dialog_info)
            builder.setContentTitle(title)
            builder.setContentText(body)
            builder.setAutoCancel(!pinned)
            builder.setOngoing(pinned)
            builder.setOnlyAlertOnce(pinned)
            val open = packageManager.getLaunchIntentForPackage(packageName)
            if (open != null) builder.setContentIntent(PendingIntent.getActivity(this@NimbusActivity, 0, open, flags))
            if (endsAtMs > 0L) {
                builder.setWhen(endsAtMs)
                builder.setShowWhen(true)
                builder.setUsesChronometer(true)
                builder.setChronometerCountDown(true)
            }
            if (live && Build.VERSION.SDK_INT >= 36) {
                // What `setRequestPromotedOngoing` of 36.1 sets.
                val extras = Bundle()
                extras.putBoolean("android.requestPromotedOngoing", true)
                builder.addExtras(extras)
                if (shortText.length > 0) builder.setShortCriticalText(shortText)
            }
            if (percent >= 0) {
                // The bar of older notifications keeps one from being a live update.
                if (live && Build.VERSION.SDK_INT >= 36) {
                    builder.setStyle(Notification.ProgressStyle().setProgress(percent))
                } else {
                    builder.setProgress(100, percent, false)
                }
            }
            var i = 0
            while (i < actionIds.size) {
                listenToNotifications()
                val press = Intent(NOTIFICATION_ACTION).setPackage(packageName)
                // Intents that differ only in their extras would be one.
                press.setData(Uri.fromParts("nimbus", "" + id, actionIds[i]))
                val pending = PendingIntent.getBroadcast(this@NimbusActivity, 0, press, flags)
                builder.addAction(Notification.Action.Builder(null as Icon?, actionLabels[i], pending).build())
                i++
            }
            nm.notify(id, builder.build())
        }
    }

    private var notificationReceiver: BroadcastReceiver? = null

    private fun listenToNotifications() {
        if (notificationReceiver != null) return
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                val data = intent.data ?: return
                val action = data.fragment ?: return
                nativeOnNotificationAction(Integer.parseInt(data.schemeSpecificPart), action)
            }
        }
        val filter = IntentFilter(NOTIFICATION_ACTION)
        filter.addDataScheme("nimbus")
        if (Build.VERSION.SDK_INT >= 33) {
            registerReceiver(receiver, filter, Context.RECEIVER_NOT_EXPORTED)
        } else {
            registerReceiver(receiver, filter)
        }
        notificationReceiver = receiver
    }

    fun cancelNotification(id: Int) {
        runOnUiThread {
            val nm = getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager ?: return@runOnUiThread
            nm.cancel(id)
        }
    }

    // Native Media Session Service

    fun mediaSetMetadata(title: String, artist: String, album: String, durationMs: Long, artworkArgb: IntArray?, artWidth: Int, artHeight: Int) {
        mediaUpdateMetadata(this, title, artist, album, durationMs, artworkArgb, artWidth, artHeight)
    }

    fun mediaSetPlayback(state: Int, positionMs: Long) {
        mediaUpdatePlayback(this, state, positionMs)
    }

    fun mediaSetActive(active: Boolean) {
        mediaUpdateActive(this, active)
    }
}
