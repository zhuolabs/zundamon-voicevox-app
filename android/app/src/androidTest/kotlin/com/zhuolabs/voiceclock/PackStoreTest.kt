package com.zhuolabs.voiceclock

import android.Manifest
import android.app.AlarmManager
import android.app.Notification
import android.app.NotificationManager
import android.content.ContextWrapper
import android.content.Intent
import android.media.AudioAttributes
import android.media.AudioManager
import android.net.Uri
import android.os.Bundle
import android.os.ParcelFileDescriptor
import android.os.PowerManager
import android.os.SystemClock
import android.util.AtomicFile
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasScrollAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToNode
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import com.zhuolabs.voiceclock.pack.PackException
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.time.Instant
import java.time.ZoneId
import java.time.ZoneOffset
import java.time.ZonedDateTime
import java.time.format.DateTimeFormatter
import java.time.temporal.ChronoUnit
import java.util.Locale
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class PackStoreTest {
    private lateinit var directory: File
    private lateinit var context: ContextWrapper

    @get:Rule
    val compose = createEmptyComposeRule()

    @Before
    fun setUp() {
        val app = InstrumentationRegistry.getInstrumentation().targetContext
        directory = java.nio.file.Files.createTempDirectory(app.cacheDir.toPath(), "pack-test-").toFile()
        context = object : ContextWrapper(app) {
            override fun getFilesDir(): File = directory
        }
    }

    @After
    fun tearDown() {
        directory.deleteRecursively()
    }

    @Test
    fun importsAndReplacesStudioPackThroughNativeLibrary() {
        val store = PackStore(context)
        val initial = store.activate(store.stage(pack("original", alarm())))
        val restored = requireNotNull(PackStore(context).current())
        val beforeMonday = Instant.parse("2026-12-07T06:29:00Z")
        val monday = requireNotNull(nextBatch(restored.pack, beforeMonday, ZoneOffset.UTC))
        val tuesday = requireNotNull(nextBatch(restored.pack, monday.instant, ZoneOffset.UTC))

        assertEquals(PROJECT, restored.pack.projectId)
        assertEquals("月曜", monday.occurrences.single().voice.name)
        assertEquals("通常", tuesday.occurrences.single().voice.name)
        assertEquals("2026-12-08T06:30:00Z", tuesday.instant.toString())
        assertArrayEquals(wav(), File(restored.directory, monday.occurrences.single().voice.file).readBytes())

        store.setPaused(true)
        assertTrue(PackStore(context).paused)
        val replacement = store.activate(store.stage(pack("replacement")))
        assertNotEquals(initial.generation, replacement.generation)
        assertFalse(initial.directory.exists())
        assertNull(nextBatch(requireNotNull(PackStore(context).current()).pack, beforeMonday, ZoneOffset.UTC))
        assertTrue(store.paused)
        store.setPaused(false)
        assertFalse(PackStore(context).paused)
    }

    @Test
    fun rejectsBrokenUpdateWithoutChangingTheActivePack() {
        val store = PackStore(context)
        val initial = store.activate(store.stage(pack("original", alarm())))
        assertThrows(PackException.Invalid::class.java) {
            store.stage(pack("missing-audio", includeAudio = false))
        }
        val restored = requireNotNull(PackStore(context).current())
        assertEquals(initial.generation, restored.generation)
        assertEquals(initial.directory, restored.directory)
        assertEquals(1, restored.pack.alarms.size)
        assertTrue(File(restored.directory, "voices/base.wav").isFile)
        assertEquals(listOf(initial.directory), File(context.filesDir, "packs").listFiles()?.toList())
    }

    @Test
    fun systemAlarmIsCancelledOnPauseAndPackReplacement() {
        enableSystemAlarm()
        val store = PackStore(context)
        val scheduler = AlarmScheduler(context)
        val manager = context.getSystemService(AlarmManager::class.java)
        val original = store.activate(store.stage(pack("original", alarm())))
        val expected = requireNotNull(nextBatch(original.pack, Instant.now(), ZoneId.systemDefault()))
            .instant.toEpochMilli()
        assertTrue(scheduler.exactAllowed())
        assertTrue(scheduler.notificationAllowed())

        try {
            scheduler.reschedule()
            awaitSystemAlarm(manager, expected)

            store.setPaused(true)
            scheduler.reschedule()
            awaitSystemAlarm(manager, null)

            store.setPaused(false)
            scheduler.reschedule()
            awaitSystemAlarm(manager, expected)

            store.activate(store.stage(pack("replacement")))
            scheduler.reschedule()
            awaitSystemAlarm(manager, null)
        } finally {
            store.setPaused(true)
            scheduler.reschedule()
        }
    }

    @Test
    fun scheduledAlarmStartsPlaybackWithScreenOffAndNotificationStopsIt() {
        enableSystemAlarm()
        val app = InstrumentationRegistry.getInstrumentation().targetContext
        val store = PackStore(app)
        val scheduler = AlarmScheduler(app)
        val notificationManager = app.getSystemService(NotificationManager::class.java)
        val audioManager = app.getSystemService(AudioManager::class.java)
        val power = app.getSystemService(PowerManager::class.java)
        val stateFile = File(app.filesDir, "clock-state.json")
        check(!stateFile.exists()) { "The playback test requires a fresh emulator app installation" }

        // Leave at least 20 seconds to import, arm the alarm and turn off the screen.
        val scheduled = ZonedDateTime.now().plusSeconds(20).truncatedTo(ChronoUnit.MINUTES).plusMinutes(1)
        val time = scheduled.format(DateTimeFormatter.ofPattern("HH:mm", Locale.ROOT))
        val snapshot = store.activate(store.stage(pack("playback", alarm(time, listOf(scheduled.dayOfWeek.value), repeat = true))))
        val service = Intent(app, PlaybackService::class.java)
        fun playingAlarm() = audioManager.activePlaybackConfigurations.any {
            it.audioAttributes.usage == AudioAttributes.USAGE_ALARM
        }
        fun notification() = notificationManager.activeNotifications.firstOrNull {
            it.notification.extras.getCharSequence(Notification.EXTRA_TITLE) == "起床"
        }?.notification

        try {
            scheduler.reschedule()
            awaitSystemAlarm(app.getSystemService(AlarmManager::class.java), scheduled.toInstant().toEpochMilli())
            shell("input keyevent KEYCODE_SLEEP")
            awaitCondition("Emulator screen did not turn off") { !power.isInteractive }
            val untilAlarm = (scheduled.toInstant().toEpochMilli() - System.currentTimeMillis()).coerceAtLeast(0)
            awaitCondition("Scheduled playback did not start", untilAlarm + 15_000) {
                notification() != null && playingAlarm()
            }
            assertFalse(power.isInteractive)
            val stop = requireNotNull(notification()).actions.single { it.title == "停止" }
            stop.actionIntent.send()
            awaitCondition("Playback or its notification remained after stop") {
                notification() == null && !playingAlarm()
            }
        } finally {
            app.stopService(service)
            store.setPaused(true)
            scheduler.reschedule()
            AtomicFile(stateFile).delete()
            snapshot.directory.deleteRecursively()
            shell("input keyevent KEYCODE_WAKEUP")
        }
    }

    @Test
    fun showsImportedScheduleAndCreditsInTheApp() {
        enableSystemAlarm()
        val app = InstrumentationRegistry.getInstrumentation().targetContext
        val store = PackStore(app)
        val scheduler = AlarmScheduler(app)
        val stateFile = File(app.filesDir, "clock-state.json")
        check(!stateFile.exists()) { "The display test requires a fresh emulator app installation" }
        val snapshot = store.activate(store.stage(pack("display", alarm())))
        val zone = ZoneId.systemDefault()
        val upcoming = requireNotNull(nextBatch(snapshot.pack, Instant.now(), zone))
        val timeLabel = upcoming.instant.atZone(zone).format(DateTimeFormatter.ofPattern("M月d日 HH:mm"))
        val voiceLabel = "起床 · ${upcoming.occurrences.single().voice.name}"

        try {
            ActivityScenario.launch(MainActivity::class.java).use {
                awaitText(voiceLabel)
                compose.onNodeWithText("受入プロジェクト").assertIsDisplayed()
                compose.onNodeWithText("次のアラーム").assertIsDisplayed()
                compose.onNodeWithText(timeLabel).assertIsDisplayed()

                compose.onNodeWithText("一時停止").performClick()
                awaitText("一時停止中")
                compose.onNodeWithText("再開").performClick()
                awaitText(voiceLabel)

                val schedule = compose.onNode(hasScrollAction())
                for (label in listOf("月曜日  月曜", "火曜日  通常", "日曜日  停止", "VOICEVOX:ずんだもん")) {
                    schedule.performScrollToNode(hasText(label))
                    compose.onNodeWithText(label).assertIsDisplayed()
                }
            }
        } finally {
            store.setPaused(true)
            scheduler.reschedule()
            AtomicFile(stateFile).delete()
            snapshot.directory.deleteRecursively()
        }
    }

    private fun awaitText(text: String) {
        compose.waitUntil(timeoutMillis = 10_000) {
            compose.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty()
        }
    }

    @Test
    fun seedSystemAlarmForReboot() {
        assumeTrue(InstrumentationRegistry.getArguments().getString("seedRebootAlarm") == "true")
        enableSystemAlarm()
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val app = instrumentation.targetContext
        val store = PackStore(app)
        check(!File(app.filesDir, "clock-state.json").exists()) { "The reboot test requires a fresh emulator app installation" }

        val scheduled = ZonedDateTime.now().plusHours(1).truncatedTo(ChronoUnit.MINUTES)
        val time = scheduled.format(DateTimeFormatter.ofPattern("HH:mm", Locale.ROOT))
        store.activate(store.stage(pack("reboot", alarm(time, listOf(scheduled.dayOfWeek.value)))))
        AlarmScheduler(app).reschedule()
        val expected = scheduled.toInstant().toEpochMilli()
        awaitSystemAlarm(app.getSystemService(AlarmManager::class.java), expected)
        instrumentation.sendStatus(2, Bundle().apply { putLong("voiceClockRebootAlarmMillis", expected) })
    }

    private fun enableSystemAlarm() {
        assumeTrue(InstrumentationRegistry.getArguments().getString("verifySystemAlarm") == "true")
        InstrumentationRegistry.getInstrumentation().uiAutomation
            .grantRuntimePermission(context.packageName, Manifest.permission.POST_NOTIFICATIONS)
        shell("appops set ${context.packageName} SCHEDULE_EXACT_ALARM allow")
    }

    private fun shell(command: String) {
        val result = InstrumentationRegistry.getInstrumentation().uiAutomation.executeShellCommand(command)
        ParcelFileDescriptor.AutoCloseInputStream(result).use { it.readBytes() }
    }

    private fun awaitCondition(message: String, timeout: Long = 5_000, ready: () -> Boolean) {
        val deadline = SystemClock.elapsedRealtime() + timeout
        while (!ready() && SystemClock.elapsedRealtime() < deadline) {
            SystemClock.sleep(50)
        }
        assertTrue(message, ready())
    }

    private fun awaitSystemAlarm(manager: AlarmManager, expected: Long?) {
        fun scheduled() = manager.nextAlarmClock
            ?.takeIf { it.showIntent.creatorPackage == context.packageName }
            ?.triggerTime
        val deadline = SystemClock.elapsedRealtime() + 5_000
        while (scheduled() != expected && SystemClock.elapsedRealtime() < deadline) {
            SystemClock.sleep(50)
        }
        assertEquals(expected, scheduled())
    }

    private fun alarm(time: String = "06:30", days: List<Int> = listOf(1, 2), repeat: Boolean = false): JSONObject {
        val overrides = JSONObject().apply { if (1 in days) put("1", MONDAY) }
        return JSONObject().put("id", ALARM).put("name", "起床")
            .put("time", time).put("weekdays", JSONArray(days)).put("voice_id", BASE)
            .put("enabled", true).put("playback_mode", if (repeat) "repeat_until_stopped" else "once")
            .put("volume", 100).put("weekday_voice_ids", overrides)
    }

    private fun pack(fileName: String, alarm: JSONObject? = null, includeAudio: Boolean = true): Uri {
        val file = File(directory, "$fileName.voiceclock.zip")
        val alarms = JSONArray()
        if (alarm != null) alarms.put(alarm)
        val manifest = JSONObject().put("version", 2).put("project_id", PROJECT)
            .put("name", "受入プロジェクト").put("alarms", alarms)
            .put("credits", JSONArray(listOf("VOICEVOX:ずんだもん")))
            .put("voices", JSONArray(listOf(voice(BASE, "通常", "base"), voice(MONDAY, "月曜", "monday"))))
        ZipOutputStream(file.outputStream()).use { archive ->
            archive.add("manifest.json", manifest.toString().toByteArray())
            if (includeAudio) {
                archive.add("voices/base.wav", wav())
                archive.add("voices/monday.wav", wav())
            }
        }
        return Uri.fromFile(file)
    }

    private fun voice(id: String, name: String, file: String) = JSONObject()
        .put("id", id).put("name", name).put("text", "おはよう").put("file", "voices/$file.wav")
        .put("style_id", 3).put("speed", 1.0)

    private fun ZipOutputStream.add(name: String, bytes: ByteArray) {
        putNextEntry(ZipEntry(name))
        write(bytes)
        closeEntry()
    }

    private fun wav(): ByteArray {
        val samples = ByteArray(48_000)
        return ByteBuffer.allocate(44 + samples.size).order(ByteOrder.LITTLE_ENDIAN)
            .put("RIFF".toByteArray()).putInt(36 + samples.size).put("WAVEfmt ".toByteArray()).putInt(16)
            .putShort(1).putShort(1).putInt(24000).putInt(48000).putShort(2).putShort(16)
            .put("data".toByteArray()).putInt(samples.size).put(samples).array()
    }

    private companion object {
        const val PROJECT = "345c5256-43cb-4d49-a64e-22ab64ac7af1"
        const val ALARM = "0b0db41e-6104-4a8d-b84e-2d28a01032ca"
        const val BASE = "b4384b00-b606-45c5-96d6-e63b7a983695"
        const val MONDAY = "515c081c-71e7-48fb-b8ab-b6c888cc9ed0"
    }
}
