package com.zhuolabs.voiceclock

import com.zhuolabs.voiceclock.pack.AlarmDay
import com.zhuolabs.voiceclock.pack.ClockAlarm
import com.zhuolabs.voiceclock.pack.ClockPack
import com.zhuolabs.voiceclock.pack.VoiceAsset
import java.time.Instant
import java.time.ZoneId
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ScheduleTest {
    private val baseVoice = VoiceAsset("base", "基本", "基本", "voices/base.wav", 3u, 1.0, null)
    private val mondayVoice = VoiceAsset("mon", "月曜", "月曜", "voices/monday.wav", 3u, 1.0, null)
    private val utc = ZoneId.of("UTC")

    @Test
    fun weekdayOverrideAndRemovedAlarmsFollowTheActiveSnapshot() {
        val alarm = alarm("a", "06:30", 1 to "mon", 2 to "base")
        val original = pack(alarm)
        val monday = nextBatch(original, Instant.parse("2026-12-07T06:29:00Z"), utc)!!
        assertEquals("mon", monday.occurrences.single().voice.id)
        val tuesday = nextBatch(original, monday.instant, utc)!!
        assertEquals("base", tuesday.occurrences.single().voice.id)
        assertNull(nextBatch(pack(), monday.instant, utc))
    }

    @Test
    fun sameMinuteAlarmsPlayInStableIdOrder() {
        val result = nextBatch(
            pack(alarm("b", "06:30", 1 to "mon"), alarm("a", "06:30", 1 to "base")),
            Instant.parse("2026-12-07T06:29:00Z"),
            utc,
        )!!
        assertEquals(listOf("a", "b"), result.occurrences.map { it.alarm.id })
    }

    @Test
    fun daylightSavingGapSkipsAndOverlapRunsOnce() {
        val newYork = ZoneId.of("America/New_York")
        val gap = nextBatch(pack(alarm("a", "02:30", 7 to "base")), Instant.parse("2026-03-08T06:00:00Z"), newYork)
        assertEquals(Instant.parse("2026-03-15T06:30:00Z"), gap?.instant)
        val overlapPack = pack(alarm("a", "01:30", 7 to "base"))
        val first = nextBatch(overlapPack, Instant.parse("2026-11-01T04:00:00Z"), newYork)!!
        assertEquals(Instant.parse("2026-11-01T05:30:00Z"), first.instant)
        val second = nextBatch(overlapPack, first.instant, newYork)
        assertEquals(Instant.parse("2026-11-08T06:30:00Z"), second?.instant)
    }

    private fun alarm(id: String, time: String, vararg scheduled: Pair<Int, String>): ClockAlarm =
        ClockAlarm(id, id, time, true, false, 100u, scheduled.map { (day, voice) ->
            AlarmDay(day.toUByte(), voice, voice)
        })

    private fun pack(vararg alarms: ClockAlarm): ClockPack =
        ClockPack("project", "sample", listOf(baseVoice, mondayVoice), alarms.toList(), emptyList())
}
