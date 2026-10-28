package com.while4234.renovel.mobilebridge

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Intent
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import androidx.core.app.NotificationCompat
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.ForwardingSimpleBasePlayer
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.session.MediaSession
import androidx.media3.session.MediaSessionService
import androidx.media3.session.DefaultMediaNotificationProvider
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import org.json.JSONObject
import java.io.File

/** Playback and its JNI connection live with this Service, never the Activity/WebView. */
@UnstableApi
class ListeningService : MediaSessionService() {
    private lateinit var player: ExoPlayer
    private var session: MediaSession? = null
    private val handler = Handler(Looper.getMainLooper())
    private var token = 0L
    private var failure = ""
    private var closed = false
    private var applyingCommand = false
    private var sessionState = "preparing"
    private lateinit var wakeLock: PowerManager.WakeLock
    private external fun nativeAttach()
    private external fun nativeDetach()
    private external fun nativePosition(token: Long, position: Long, finished: Boolean, error: String)
    private external fun nativeControl(action: String)

    private val reporter = object : Runnable {
        override fun run() {
            if (closed) return
            nativePosition(token, player.currentPosition, player.playbackState == Player.STATE_ENDED, failure)
            handler.postDelayed(this, 50)
        }
    }

    override fun onCreate() {
        super.onCreate()
        wakeLock = (getSystemService(POWER_SERVICE) as PowerManager).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "RENovel:listening")
        wakeLock.setReferenceCounted(false)
        player = ExoPlayer.Builder(this).build().apply {
            setAudioAttributes(AudioAttributes.Builder().setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_SPEECH).build(), true)
            setHandleAudioBecomingNoisy(true)
            setWakeMode(C.WAKE_MODE_LOCAL)
            addListener(object : Player.Listener {
                override fun onPlayerError(error: PlaybackException) { failure = "音频播放失败：${error.errorCodeName}" }
                override fun onPlayWhenReadyChanged(ready: Boolean, reason: Int) {
                    if (!ready && !applyingCommand && (reason == Player.PLAY_WHEN_READY_CHANGE_REASON_AUDIO_FOCUS_LOSS || reason == Player.PLAY_WHEN_READY_CHANGE_REASON_AUDIO_BECOMING_NOISY)) {
                        nativeControl("pause")
                    }
                }
                override fun onPlaybackSuppressionReasonChanged(reason: Int) {
                    if (reason == Player.PLAYBACK_SUPPRESSION_REASON_TRANSIENT_AUDIO_FOCUS_LOSS) nativeControl("pause")
                }
            })
        }
        // Expose chapter navigation while keeping sentence files private to the service.
        val controls = object : ForwardingSimpleBasePlayer(player) {
            override fun getState(): State {
                val state = super.getState()
                val commands = state.availableCommands.buildUpon()
                    .remove(Player.COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM)
                    .remove(Player.COMMAND_SEEK_TO_MEDIA_ITEM)
                    .remove(Player.COMMAND_SEEK_BACK).remove(Player.COMMAND_SEEK_FORWARD)
                    .add(Player.COMMAND_SEEK_TO_NEXT).add(Player.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM)
                    .add(Player.COMMAND_SEEK_TO_PREVIOUS).add(Player.COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM).build()
                return state.buildUpon().setAvailableCommands(commands).build()
            }
            override fun handleSetPlayWhenReady(ready: Boolean): ListenableFuture<*> {
                nativeControl(if (ready) "resume" else "pause")
                return Futures.immediateVoidFuture()
            }
            override fun handleSeek(mediaItemIndex: Int, positionMs: Long, seekCommand: Int): ListenableFuture<*> {
                when (seekCommand) {
                    Player.COMMAND_SEEK_TO_NEXT, Player.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM -> nativeControl("next")
                    Player.COMMAND_SEEK_TO_PREVIOUS, Player.COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM -> nativeControl("previous")
                }
                return Futures.immediateVoidFuture()
            }
            override fun handleStop(): ListenableFuture<*> { nativeControl("stop"); return Futures.immediateVoidFuture() }
        }
        val builder = MediaSession.Builder(this, controls)
        packageManager.getLaunchIntentForPackage(packageName)?.let {
            builder.setSessionActivity(PendingIntent.getActivity(this, 0, it, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT))
        }
        session = builder.build()
        setMediaNotificationProvider(DefaultMediaNotificationProvider.Builder(this).setNotificationId(27028).setChannelId("listening").build())
        val notifications = getSystemService(NOTIFICATION_SERVICE) as NotificationManager
        if (Build.VERSION.SDK_INT >= 26) notifications.createNotificationChannel(NotificationChannel("listening", "听书", NotificationManager.IMPORTANCE_LOW))
        startForeground(27028, NotificationCompat.Builder(this, "listening")
            .setSmallIcon(android.R.drawable.ic_media_play).setContentTitle("RENovel 听书")
            .setContentText("正在准备离线语音").setOnlyAlertOnce(true).setOngoing(true).build())
        wakeLock.acquire(300_000)
        nativeAttach()
        handler.post(reporter)
    }

    /** Called from Rust's worker thread; ExoPlayer is always accessed on its main looper. */
    fun onNativeCommand(payload: String) {
        handler.post {
            if (closed) return@post
            try {
                val value = JSONObject(payload)
                val action = value.getString("action")
                if (action == "state") {
                    sessionState = value.getString("state")
                    if (sessionState == "stopped" || sessionState == "completed") stopSelf()
                    return@post
                }
                val incoming = value.getLong("token")
                if (action != "play" && incoming != token) return@post
                applyingCommand = true
                when (action) {
                    "play" -> {
                        token = incoming; failure = ""
                        wakeLock.acquire(3_600_000)
                        val item = MediaItem.Builder().setUri(File(value.getString("path")).toURI().toString())
                            .setMediaId("renovel-current-chapter")
                            .setMediaMetadata(MediaMetadata.Builder().setTitle(value.getString("title")).setArtist(value.getString("book")).build()).build()
                        player.setMediaItem(item, value.getLong("offsetMs")); player.prepare(); player.play()
                    }
                    "pause" -> { player.pause(); if (wakeLock.isHeld) wakeLock.release() }
                    "resume" -> { wakeLock.acquire(3_600_000); player.play() }
                    "stop" -> { player.stop(); player.clearMediaItems(); if (wakeLock.isHeld) wakeLock.release() }
                }
            } catch (error: Exception) { failure = "播放操作失败：${error.message}" }
            finally { applyingCommand = false }
        }
    }
    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo): MediaSession? = session
    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        super.onStartCommand(intent, flags, startId)
        // Process death or a system Stop must never restart speech by itself.
        return START_NOT_STICKY
    }
    override fun onTaskRemoved(rootIntent: Intent?) {
        // Keep playing/buffering across task removal; an explicit system Stop still stops us.
        if (sessionState !in listOf("playing", "preparing", "buffering")) stopSelf()
    }
    override fun onDestroy() {
        closed = true; handler.removeCallbacksAndMessages(null)
        nativeDetach(); session?.release(); player.release()
        if (wakeLock.isHeld) wakeLock.release()
        super.onDestroy()
    }
}
