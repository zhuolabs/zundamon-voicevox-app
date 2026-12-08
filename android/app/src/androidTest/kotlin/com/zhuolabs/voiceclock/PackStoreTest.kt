package com.zhuolabs.voiceclock

import android.Manifest
import android.app.AlarmManager
import android.content.ContextWrapper
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.os.SystemClock
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import com.zhuolabs.voiceclock.pack.PackException
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.time.Instant
import java.time.ZoneId
import java.time.ZoneOffset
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
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class PackStoreTest {
    private lateinit var directory: File
    private lateinit var context: ContextWrapper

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
        val initial = store.activate(store.stage(pack("original", withAlarm = true)))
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
        val replacement = store.activate(store.stage(pack("replacement", withAlarm = false)))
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
        val initial = store.activate(store.stage(pack("original", withAlarm = true)))
        assertThrows(PackException.Invalid::class.java) {
            store.stage(pack("missing-audio", withAlarm = false, includeAudio = false))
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
        assumeTrue(InstrumentationRegistry.getArguments().getString("verifySystemAlarm") == "true")
        val automation = InstrumentationRegistry.getInstrumentation().uiAutomation
        automation.grantRuntimePermission(context.packageName, Manifest.permission.POST_NOTIFICATIONS)
        automation.executeShellCommand("appops set ${context.packageName} SCHEDULE_EXACT_ALARM allow").let {
            ParcelFileDescriptor.AutoCloseInputStream(it).use { output -> output.readBytes() }
        }
        val store = PackStore(context)
        val scheduler = AlarmScheduler(context)
        val manager = context.getSystemService(AlarmManager::class.java)
        val original = store.activate(store.stage(pack("original", withAlarm = true)))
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

            store.activate(store.stage(pack("replacement", withAlarm = false)))
            scheduler.reschedule()
            awaitSystemAlarm(manager, null)
        } finally {
            store.setPaused(true)
            scheduler.reschedule()
        }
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

    private fun pack(fileName: String, withAlarm: Boolean, includeAudio: Boolean = true): Uri {
        val file = File(directory, "$fileName.voiceclock.zip")
        val alarms = JSONArray()
        if (withAlarm) {
            alarms.put(JSONObject().put("id", ALARM).put("name", "起床")
                .put("time", "06:30").put("weekdays", JSONArray(listOf(1, 2)))
                .put("voice_id", BASE).put("enabled", true).put("playback_mode", "once")
                .put("volume", 100).put("weekday_voice_ids", JSONObject().put("1", MONDAY)))
        }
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

    private fun wav(): ByteArray = ByteBuffer.allocate(46).order(ByteOrder.LITTLE_ENDIAN)
        .put("RIFF".toByteArray()).putInt(38).put("WAVEfmt ".toByteArray()).putInt(16)
        .putShort(1).putShort(1).putInt(24000).putInt(48000).putShort(2).putShort(16)
        .put("data".toByteArray()).putInt(2).putShort(0).array()

    private companion object {
        const val PROJECT = "345c5256-43cb-4d49-a64e-22ab64ac7af1"
        const val ALARM = "0b0db41e-6104-4a8d-b84e-2d28a01032ca"
        const val BASE = "b4384b00-b606-45c5-96d6-e63b7a983695"
        const val MONDAY = "515c081c-71e7-48fb-b8ab-b6c888cc9ed0"
    }
}
