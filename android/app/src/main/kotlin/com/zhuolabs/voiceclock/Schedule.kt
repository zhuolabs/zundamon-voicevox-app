package com.zhuolabs.voiceclock

import com.zhuolabs.voiceclock.pack.ClockAlarm
import com.zhuolabs.voiceclock.pack.ClockPack
import com.zhuolabs.voiceclock.pack.VoiceAsset
import java.time.Instant
import java.time.LocalTime
import java.time.ZoneId

internal data class Occurrence(val alarm: ClockAlarm, val voice: VoiceAsset)
internal data class AlarmBatch(val instant: Instant, val occurrences: List<Occurrence>)

internal fun nextBatch(pack: ClockPack, after: Instant, zone: ZoneId): AlarmBatch? {
    val firstDate = after.atZone(zone).toLocalDate()
    val voices = pack.voices.associateBy { it.id }
    for (offset in 0L..7L) {
        val date = firstDate.plusDays(offset)
        val candidates = pack.alarms.mapNotNull { alarm ->
            val voiceId = alarm.days.firstOrNull { it.isoDay.toInt() == date.dayOfWeek.value }
                ?.effectiveVoiceId ?: return@mapNotNull null
            val local = date.atTime(LocalTime.parse(alarm.time))
            val offsetAtTime = zone.rules.getValidOffsets(local).firstOrNull()
                ?: return@mapNotNull null
            val instant = local.toInstant(offsetAtTime)
            if (instant <= after) return@mapNotNull null
            val voice = voices[voiceId] ?: return@mapNotNull null
            instant to Occurrence(alarm, voice)
        }
        val earliest = candidates.minOfOrNull { it.first } ?: continue
        return AlarmBatch(earliest, candidates.filter { it.first == earliest }
            .map { it.second }.sortedBy { it.alarm.id })
    }
    return null
}
