package com.zhuolabs.voiceclock

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaPlayer
import android.os.IBinder
import android.os.PowerManager
import android.util.Log
import java.io.File
import java.time.Instant
import java.time.ZoneId

class PlaybackService : Service() {
    private val audioAttributes = AudioAttributes.Builder()
        .setUsage(AudioAttributes.USAGE_ALARM)
        .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
        .build()
    private val focus = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT)
        .setAudioAttributes(audioAttributes)
        .setOnAudioFocusChangeListener { if (it < 0) stopSelf() }
        .build()
    private var player: MediaPlayer? = null
    private var queue: List<Occurrence> = emptyList()
    private var position = 0
    private var snapshot: Snapshot? = null
    private var scheduledTime: Long? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent == null || intent.action == ACTION_STOP) {
            stopSelf()
            return START_NOT_STICKY
        }

        val timeMillis = intent.getLongExtra(EXTRA_TIME, 0)
        if (scheduledTime == timeMillis && snapshot?.generation == intent.getStringExtra(EXTRA_GENERATION)) {
            return START_NOT_STICKY
        }
        ensureChannel(this)
        startForeground(NOTIFICATION_ID, notification("音声を準備中"))
        try {
            val store = PackStore(this)
            val current = store.current()
            val time = Instant.ofEpochMilli(timeMillis)
            val batch = current?.let { nextBatch(it.pack, time.minusMillis(1), ZoneId.systemDefault()) }
            if (store.paused || current == null || current.generation != intent.getStringExtra(EXTRA_GENERATION) ||
                batch?.instant != time || !channelEnabled(this)) {
                stopSelf()
                return START_NOT_STICKY
            }
            if (getSystemService(AudioManager::class.java).requestAudioFocus(focus) != AudioManager.AUDIOFOCUS_REQUEST_GRANTED) {
                stopSelf()
                return START_NOT_STICKY
            }
            snapshot = current
            scheduledTime = timeMillis
            queue = batch.occurrences
            position = 0
            playNext()
        } catch (error: Exception) {
            Log.e("VoiceClock", "アラーム音声を再生できません", error)
            stopSelf()
        }
        return START_NOT_STICKY
    }

    private fun playNext() {
        player?.release()
        player = null
        val active = snapshot ?: return
        if (PackStore(this).generation != active.generation) {
            stopSelf()
            return
        }
        if (position == queue.size) {
            queue = queue.filter { it.alarm.repeatUntilStopped }
            position = 0
        }
        if (queue.isEmpty()) {
            stopSelf()
            return
        }

        val occurrence = queue[position++]
        getSystemService(NotificationManager::class.java)
            .notify(NOTIFICATION_ID, notification(occurrence.alarm.name))
        val next = MediaPlayer()
        player = next
        try {
            next.setAudioAttributes(audioAttributes)
            next.setWakeMode(this, PowerManager.PARTIAL_WAKE_LOCK)
            val level = occurrence.alarm.volume.toInt() / 100f
            next.setVolume(level, level)
            next.setDataSource(File(active.directory, occurrence.voice.file).path)
            next.setOnPreparedListener {
                if (player == it && PackStore(this).generation == active.generation) it.start()
                else if (player == it) stopSelf()
            }
            next.setOnCompletionListener { if (player == it) playNext() }
            next.setOnErrorListener { _, _, _ ->
                stopSelf()
                true
            }
            next.prepareAsync()
        } catch (error: Exception) {
            Log.e("VoiceClock", "音声ファイルを開けません", error)
            stopSelf()
        }
    }

    override fun onDestroy() {
        player?.release()
        player = null
        getSystemService(AudioManager::class.java).abandonAudioFocusRequest(focus)
        stopForeground(STOP_FOREGROUND_REMOVE)
        super.onDestroy()
    }

    private fun notification(title: String): Notification {
        val stop = PendingIntent.getService(this, 0,
            Intent(this, PlaybackService::class.java).setAction(ACTION_STOP), PendingIntent.FLAG_IMMUTABLE)
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_IMMUTABLE)
        return Notification.Builder(this, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.ic_lock_idle_alarm)
            .setContentTitle(title)
            .setContentText("Voice Clock")
            .setCategory(Notification.CATEGORY_ALARM)
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            .setContentIntent(open)
            .setOngoing(true)
            .addAction(Notification.Action.Builder(null, "停止", stop).build())
            .build()
    }

    companion object {
        private const val NOTIFICATION_ID = 1
        private const val CHANNEL_ID = "playback"
        private const val ACTION_STOP = "com.zhuolabs.voiceclock.STOP"

        internal fun channelEnabled(context: Context): Boolean {
            ensureChannel(context)
            val manager = context.getSystemService(NotificationManager::class.java)
            return manager.getNotificationChannel(CHANNEL_ID).importance != NotificationManager.IMPORTANCE_NONE
        }

        private fun ensureChannel(context: Context) {
            context.getSystemService(NotificationManager::class.java).createNotificationChannel(
                NotificationChannel(CHANNEL_ID, "アラーム再生", NotificationManager.IMPORTANCE_LOW).apply {
                    setSound(null, null)
                }
            )
        }
    }
}
