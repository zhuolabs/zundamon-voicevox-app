package com.zhuolabs.voiceclock

import android.app.AlarmManager
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Build
import android.util.Log
import java.time.Instant
import java.time.ZoneId
import java.util.concurrent.Executors

internal const val ACTION_ALARM = "com.zhuolabs.voiceclock.ALARM"
internal const val EXTRA_GENERATION = "generation"
internal const val EXTRA_TIME = "time"

internal class AlarmScheduler(private val context: Context) {
    private val manager = context.getSystemService(AlarmManager::class.java)

    fun exactAllowed() = Build.VERSION.SDK_INT < 31 || manager.canScheduleExactAlarms()

    fun notificationAllowed() = context.getSystemService(NotificationManager::class.java)
        .areNotificationsEnabled() && PlaybackService.channelEnabled(context)

    fun reschedule(): Unit = synchronized(scheduleLock) {
        val store = PackStore(context)
        val snapshot = store.current()
        val batch = snapshot?.let { nextBatch(it.pack, Instant.now(), ZoneId.systemDefault()) }
        if (snapshot == null || batch == null || store.paused || !exactAllowed() || !notificationAllowed()) {
            manager.cancel(alarmIntent())
            return
        }

        val time = batch.instant.toEpochMilli()
        val show = PendingIntent.getActivity(context, 0, Intent(context, MainActivity::class.java),
            PendingIntent.FLAG_IMMUTABLE)
        try {
            manager.setAlarmClock(AlarmManager.AlarmClockInfo(time, show),
                alarmIntent(snapshot.generation, time))
        } catch (error: SecurityException) {
            manager.cancel(alarmIntent())
            Log.w("VoiceClock", "Exact-alarm permission changed while scheduling", error)
        }
    }

    private companion object {
        val scheduleLock = Any()
    }

    private fun alarmIntent(generation: String? = null, time: Long = 0): PendingIntent {
        val intent = Intent(context, AlarmReceiver::class.java).setAction(ACTION_ALARM)
        if (generation != null) {
            intent.putExtra(EXTRA_GENERATION, generation).putExtra(EXTRA_TIME, time)
        }
        return PendingIntent.getBroadcast(context, 0, intent,
            PendingIntent.FLAG_IMMUTABLE or if (generation != null) PendingIntent.FLAG_UPDATE_CURRENT else 0)
    }
}

class AlarmReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val pending = goAsync()
        executor.execute {
            try {
                val store = PackStore(context)
                val scheduler = AlarmScheduler(context)
                val now = Instant.now()
                scheduler.reschedule()
                if (intent.action == ACTION_ALARM && !store.paused &&
                    scheduler.exactAllowed() && scheduler.notificationAllowed()) {
                    val generation = intent.getStringExtra(EXTRA_GENERATION)
                    val time = Instant.ofEpochMilli(intent.getLongExtra(EXTRA_TIME, 0))
                    if (generation == store.generation && time <= now && time.plusSeconds(120) >= now) {
                        val play = Intent(context, PlaybackService::class.java)
                            .putExtra(EXTRA_GENERATION, generation)
                            .putExtra(EXTRA_TIME, time.toEpochMilli())
                        context.startForegroundService(play)
                    }
                }
            } catch (error: Exception) {
                Log.e("VoiceClock", "アラームの更新に失敗しました", error)
            } finally {
                pending.finish()
            }
        }
    }

    private companion object {
        val executor = Executors.newSingleThreadExecutor()
    }
}
