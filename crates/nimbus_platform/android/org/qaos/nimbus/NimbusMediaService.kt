// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın

package org.qaos.nimbus

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.graphics.Bitmap
import android.graphics.drawable.Icon
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaMetadata
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper


private const val MEDIA_CHANNEL_ID = "nimbus_media_playback"
private const val MEDIA_CHANNEL_NAME = "Media Playback"
private const val MEDIA_NOTIF_ID = 0x4E4D

private const val MEDIA_ACTION_SYNC = "org.qaos.nimbus.MEDIA_SYNC"
private const val MEDIA_ACTION_PREV = "org.qaos.nimbus.MEDIA_PREV"
private const val MEDIA_ACTION_TOGGLE = "org.qaos.nimbus.MEDIA_TOGGLE"
private const val MEDIA_ACTION_NEXT = "org.qaos.nimbus.MEDIA_NEXT"
private const val MEDIA_ACTION_STOP = "org.qaos.nimbus.MEDIA_STOP"

// Action codes matching nimbus_platform/src/dialog/android.rs
private const val MEDIA_KIND_PLAY = 0
private const val MEDIA_KIND_PAUSE = 1
private const val MEDIA_KIND_TOGGLE = 2
private const val MEDIA_KIND_NEXT = 3
private const val MEDIA_KIND_PREV = 4
private const val MEDIA_KIND_STOP = 5
private const val MEDIA_KIND_SEEK = 6

// Playback state codes matching nimbus_platform/src/dialog/android.rs
private const val MEDIA_STATE_STOPPED = 0
private const val MEDIA_STATE_PLAYING = 1
private const val MEDIA_STATE_PAUSED = 2

@Volatile
internal var mediaServiceActive: Boolean = false

@Volatile
private var activeMediaService: NimbusMediaService? = null

@Volatile
private var metaTitle: String = ""
@Volatile
private var metaArtist: String = ""
@Volatile
private var metaAlbum: String = ""
@Volatile
private var metaDurationMs: Long = -1L
@Volatile
private var metaArtwork: Bitmap? = null
@Volatile
private var currentMediaState: Int = MEDIA_STATE_STOPPED
@Volatile
private var currentMediaPosMs: Long = 0L

internal fun mediaUpdateMetadata(
    ctx: Context,
    title: String,
    artist: String,
    album: String,
    durationMs: Long,
    artworkArgb: IntArray?,
    artWidth: Int,
    artHeight: Int
) {
    metaTitle = title
    metaArtist = artist
    metaAlbum = album
    metaDurationMs = durationMs
    metaArtwork = if (artworkArgb != null && artWidth > 0 && artHeight > 0 && artworkArgb.size == artWidth * artHeight) {
        try {
            Bitmap.createBitmap(artworkArgb, artWidth, artHeight, Bitmap.Config.ARGB_8888)
        } catch (_: Exception) {
            null
        }
    } else {
        null
    }
    if (mediaServiceActive) {
        sendMediaSync(ctx)
    }
}

// Audio Focus
//
// Whoever starts to play takes the focus, and the other apps fall silent. When another app takes it from us, we do.

// Set when the playback starts, until the service has asked for the focus.
@Volatile
private var focusWanted: Boolean = false
// Whether a short interruption, such as a call, paused the playback. It then goes on afterwards.
@Volatile
private var resumeAfterInterruption: Boolean = false

private val mainHandler = Handler(Looper.getMainLooper())

private val focusListener = AudioManager.OnAudioFocusChangeListener { change ->
    if (change == AudioManager.AUDIOFOCUS_GAIN) {
        if (resumeAfterInterruption) {
            resumeAfterInterruption = false
            dispatchNimbusMediaAction(MEDIA_KIND_PLAY, 0L)
        }
    } else if (change == AudioManager.AUDIOFOCUS_LOSS || change == AudioManager.AUDIOFOCUS_LOSS_TRANSIENT) {
        // For AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK the system turns us down by itself.
        if (currentMediaState == MEDIA_STATE_PLAYING) {
            resumeAfterInterruption = change == AudioManager.AUDIOFOCUS_LOSS_TRANSIENT
            dispatchNimbusMediaAction(MEDIA_KIND_PAUSE, 0L)
        } else if (change == AudioManager.AUDIOFOCUS_LOSS) {
            resumeAfterInterruption = false
        }
    }
}

private val focusRequest: AudioFocusRequest = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
    .setAudioAttributes(
        AudioAttributes.Builder()
            .setUsage(AudioAttributes.USAGE_MEDIA)
            .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
            .build()
    )
    .setOnAudioFocusChangeListener(focusListener, mainHandler)
    .build()

private fun takeAudioFocus(ctx: Context): Boolean {
    resumeAfterInterruption = false
    val am = ctx.applicationContext.getSystemService(Context.AUDIO_SERVICE) as? AudioManager ?: return true
    return am.requestAudioFocus(focusRequest) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED
}

private fun giveUpAudioFocus(ctx: Context) {
    focusWanted = false
    resumeAfterInterruption = false
    val am = ctx.applicationContext.getSystemService(Context.AUDIO_SERVICE) as? AudioManager ?: return
    val _given = am.abandonAudioFocusRequest(focusRequest)
}

internal fun mediaUpdatePlayback(ctx: Context, state: Int, positionMs: Long) {
    if (state == MEDIA_STATE_PLAYING && currentMediaState != MEDIA_STATE_PLAYING) {
        focusWanted = true
    } else if (state == MEDIA_STATE_STOPPED) {
        giveUpAudioFocus(ctx)
    }
    currentMediaState = state
    currentMediaPosMs = positionMs
    if (state == MEDIA_STATE_PLAYING) {
        mediaServiceActive = true
        sendMediaSync(ctx)
    } else if (mediaServiceActive) {
        sendMediaSync(ctx)
    }
}

internal fun mediaUpdateActive(ctx: Context, active: Boolean) {
    mediaServiceActive = active
    if (active) {
        sendMediaSync(ctx)
    } else {
        val intent = Intent(ctx, NimbusMediaService::class.java)
        intent.action = MEDIA_ACTION_STOP
        try {
            val _stopped = ctx.stopService(intent)
        } catch (_: Exception) {
        }
    }
}

internal fun mediaShutdownImmediate(ctx: Context) {
    mediaServiceActive = false
    currentMediaState = MEDIA_STATE_STOPPED
    giveUpAudioFocus(ctx)
    val svc = activeMediaService
    if (svc != null) {
        svc.shutdown()
    }
    val nm = ctx.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager
    if (nm != null) {
        nm.cancel(MEDIA_NOTIF_ID)
    }
    val intent = Intent(ctx, NimbusMediaService::class.java)
    try {
        val _stopped = ctx.stopService(intent)
    } catch (_: Exception) {
    }
}

private fun sendMediaSync(ctx: Context) {
    // After a call the app may be in the background, where it must not start a foreground service. It still is one then.
    val running = activeMediaService
    if (running != null && running.inForeground) {
        val _posted = mainHandler.post { running.syncSessionAndNotification() }
        return
    }
    val intent = Intent(ctx, NimbusMediaService::class.java)
    intent.action = MEDIA_ACTION_SYNC
    try {
        if (currentMediaState == MEDIA_STATE_PLAYING) {
            ctx.startForegroundService(intent)
        } else {
            ctx.startService(intent)
        }
    } catch (_: Exception) {
    }
}


class NimbusMediaService : Service() {
    private var session: MediaSession? = null
    @Volatile
    internal var inForeground: Boolean = false
    private var listensForNoise: Boolean = false

    // The headphones went away: without this the music would go on over the loudspeaker.
    private val noiseReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (!AudioManager.ACTION_AUDIO_BECOMING_NOISY.equals(intent.action)) return
            // Not after the call either.
            resumeAfterInterruption = false
            if (currentMediaState == MEDIA_STATE_PLAYING) {
                dispatchNimbusMediaAction(MEDIA_KIND_PAUSE, 0L)
            } else {
                syncSessionAndNotification()
            }
        }
    }

    private fun listenForNoise(listen: Boolean) {
        if (listen == listensForNoise) return
        listensForNoise = listen
        if (listen) {
            val _sticky = registerReceiver(noiseReceiver, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY))
        } else {
            unregisterReceiver(noiseReceiver)
        }
    }

    override fun onCreate() {
        super.onCreate()
        ensureChannel()
        val s = MediaSession(this, "NimbusMedia")
        s.setCallback(object : MediaSession.Callback() {
            override fun onPlay() {
                dispatchNimbusMediaAction(MEDIA_KIND_PLAY, 0L)
            }
            override fun onPause() {
                resumeAfterInterruption = false
                dispatchNimbusMediaAction(MEDIA_KIND_PAUSE, 0L)
            }
            override fun onSkipToNext() {
                dispatchNimbusMediaAction(MEDIA_KIND_NEXT, 0L)
            }
            override fun onSkipToPrevious() {
                dispatchNimbusMediaAction(MEDIA_KIND_PREV, 0L)
            }
            override fun onStop() {
                dispatchNimbusMediaAction(MEDIA_KIND_STOP, 0L)
            }
            override fun onSeekTo(pos: Long) {
                dispatchNimbusMediaAction(MEDIA_KIND_SEEK, pos)
            }
        })
        s.isActive = true
        session = s
        activeMediaService = this
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val action = if (intent != null) intent.action else null
        if (MEDIA_ACTION_PREV.equals(action)) {
            dispatchNimbusMediaAction(MEDIA_KIND_PREV, 0L)
            return START_NOT_STICKY
        } else if (MEDIA_ACTION_TOGGLE.equals(action)) {
            dispatchNimbusMediaAction(MEDIA_KIND_TOGGLE, 0L)
            return START_NOT_STICKY
        } else if (MEDIA_ACTION_NEXT.equals(action)) {
            dispatchNimbusMediaAction(MEDIA_KIND_NEXT, 0L)
            return START_NOT_STICKY
        } else if (MEDIA_ACTION_STOP.equals(action)) {
            shutdown()
            return START_NOT_STICKY
        }

        syncSessionAndNotification()
        return START_NOT_STICKY
    }

    override fun onTaskRemoved(rootIntent: Intent?) {
        dispatchNimbusMediaAction(MEDIA_KIND_STOP, 0L)
        shutdown()
        super.onTaskRemoved(rootIntent)
    }

    override fun onDestroy() {
        if (activeMediaService === this) {
            activeMediaService = null
        }
        inForeground = false
        listenForNoise(false)
        val s = session
        if (s != null) {
            s.isActive = false
            s.release()
            session = null
        }
        mediaServiceActive = false
        super.onDestroy()
    }

    internal fun shutdown() {
        mediaServiceActive = false
        currentMediaState = MEDIA_STATE_STOPPED
        giveUpAudioFocus(this)
        inForeground = false
        listenForNoise(false)
        if (activeMediaService === this) {
            activeMediaService = null
        }
        val s = session
        if (s != null) {
            s.isActive = false
            s.release()
            session = null
        }
        if (Build.VERSION.SDK_INT >= 33) {
            stopForeground(Service.STOP_FOREGROUND_REMOVE)
        } else {
            @Suppress("DEPRECATION")
            stopForeground(true)
        }
        stopSelf()
    }

    private fun ensureChannel() {
        val nm = getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager ?: return
        val channel = NotificationChannel(MEDIA_CHANNEL_ID, MEDIA_CHANNEL_NAME, NotificationManager.IMPORTANCE_LOW)
        channel.setShowBadge(false)
        channel.setSound(null, null)
        channel.enableVibration(false)
        nm.createNotificationChannel(channel)
    }

    private fun serviceActionIntent(action: String, reqCode: Int): PendingIntent {
        val intent = Intent(this, NimbusMediaService::class.java)
        intent.action = action
        val flags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        return PendingIntent.getService(this, reqCode, intent, flags)
    }

    private fun buildAction(resId: Int, label: String, action: String, reqCode: Int): Notification.Action {
        val icon = Icon.createWithResource(this, resId)
        return Notification.Action.Builder(icon, label, serviceActionIntent(action, reqCode)).build()
    }

    internal fun syncSessionAndNotification() {
        val s = session ?: return
        // A call may have paused the playback only for a while.
        val keepsGoing = currentMediaState == MEDIA_STATE_PLAYING || resumeAfterInterruption
        listenForNoise(keepsGoing)

        val metaBuilder = MediaMetadata.Builder()
        metaBuilder.putString(MediaMetadata.METADATA_KEY_TITLE, metaTitle)
        metaBuilder.putString(MediaMetadata.METADATA_KEY_ARTIST, metaArtist)
        metaBuilder.putString(MediaMetadata.METADATA_KEY_ALBUM, metaAlbum)
        if (metaDurationMs > 0L) {
            metaBuilder.putLong(MediaMetadata.METADATA_KEY_DURATION, metaDurationMs)
        }
        val art = metaArtwork
        if (art != null) {
            metaBuilder.putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, art)
            metaBuilder.putBitmap(MediaMetadata.METADATA_KEY_DISPLAY_ICON, art)
        }
        s.setMetadata(metaBuilder.build())

        val pbState = if (currentMediaState == MEDIA_STATE_PLAYING) {
            PlaybackState.STATE_PLAYING
        } else if (currentMediaState == MEDIA_STATE_PAUSED) {
            PlaybackState.STATE_PAUSED
        } else {
            PlaybackState.STATE_STOPPED
        }
        val speed = if (currentMediaState == MEDIA_STATE_PLAYING) 1.0f else 0.0f
        val actions = PlaybackState.ACTION_PLAY or
            PlaybackState.ACTION_PAUSE or
            PlaybackState.ACTION_PLAY_PAUSE or
            PlaybackState.ACTION_SKIP_TO_NEXT or
            PlaybackState.ACTION_SKIP_TO_PREVIOUS or
            PlaybackState.ACTION_STOP or
            PlaybackState.ACTION_SEEK_TO
        val stateBuilder = PlaybackState.Builder()
        stateBuilder.setActions(actions)
        stateBuilder.setState(pbState, currentMediaPosMs, speed)
        s.setPlaybackState(stateBuilder.build())

        if (currentMediaState == MEDIA_STATE_STOPPED && !mediaServiceActive) {
            shutdown()
            return
        }

        val notifBuilder = Notification.Builder(this, MEDIA_CHANNEL_ID)
        notifBuilder.setSmallIcon(android.R.drawable.ic_media_play)
        notifBuilder.setContentTitle(metaTitle)
        notifBuilder.setContentText(metaArtist)
        if (art != null) {
            notifBuilder.setLargeIcon(art)
        }
        notifBuilder.setOngoing(currentMediaState == MEDIA_STATE_PLAYING)
        notifBuilder.setOnlyAlertOnce(true)
        notifBuilder.setVisibility(Notification.VISIBILITY_PUBLIC)

        val launch = packageManager.getLaunchIntentForPackage(packageName)
        if (launch != null) {
            launch.addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
            val piFlags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
            notifBuilder.setContentIntent(PendingIntent.getActivity(this, 10, launch, piFlags))
        }

        val prevAction = buildAction(android.R.drawable.ic_media_previous, "Previous", MEDIA_ACTION_PREV, 1)
        val toggleIcon = if (currentMediaState == MEDIA_STATE_PLAYING) {
            android.R.drawable.ic_media_pause
        } else {
            android.R.drawable.ic_media_play
        }
        val toggleLabel = if (currentMediaState == MEDIA_STATE_PLAYING) "Pause" else "Play"
        val toggleAction = buildAction(toggleIcon, toggleLabel, MEDIA_ACTION_TOGGLE, 2)
        val nextAction = buildAction(android.R.drawable.ic_media_next, "Next", MEDIA_ACTION_NEXT, 3)

        notifBuilder.addAction(prevAction)
        notifBuilder.addAction(toggleAction)
        notifBuilder.addAction(nextAction)

        val style = Notification.MediaStyle()
        style.setMediaSession(s.sessionToken)
        style.setShowActionsInCompactView(0, 1, 2)
        notifBuilder.setStyle(style)

        val notif = notifBuilder.build()
        if (keepsGoing) {
            if (Build.VERSION.SDK_INT >= 29) {
                startForeground(MEDIA_NOTIF_ID, notif, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK)
            } else {
                startForeground(MEDIA_NOTIF_ID, notif)
            }
            inForeground = true
            // Since Android 15 only a foreground service or the app on top gets it.
            if (focusWanted && currentMediaState == MEDIA_STATE_PLAYING) {
                focusWanted = false
                if (!takeAudioFocus(this)) {
                    // Something like a call does not let go of it.
                    dispatchNimbusMediaAction(MEDIA_KIND_PAUSE, 0L)
                }
            }
        } else {
            val nm = getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager
            if (nm != null) {
                nm.notify(MEDIA_NOTIF_ID, notif)
            }
            inForeground = false
            if (Build.VERSION.SDK_INT >= 33) {
                stopForeground(Service.STOP_FOREGROUND_DETACH)
            } else {
                @Suppress("DEPRECATION")
                stopForeground(false)
            }
        }
    }
}
