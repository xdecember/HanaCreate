package io.github.artcraftandroid.procraft.canvas

import android.content.Context
import android.content.SharedPreferences
import kotlin.math.floor
import kotlin.math.ln
import kotlin.math.pow

/** Small, bounded record of the resources this installation actually uses. */
internal class StartupWorkloadProfile(private val prefs: SharedPreferences) {
    data class Snapshot(
        val brushes: List<String>,
        val toolFamilies: List<String>,
        val tileDensityBuckets: List<Int>,
        val coldStartMillis: Long?,
        val timeToFirstStrokeMillis: Long?,
        val nativeStrokePreviewMillis: Long?,
    )

    @Synchronized fun recordBrush(set: UInt, index: UInt) = record("brush", "$set:$index", MAX_BRUSHES)

    @Synchronized fun recordToolFamily(tool: String) {
        if (tool !in TOOL_FAMILIES) return
        record("tool_family", tool, MAX_TOOL_FAMILIES)
    }

    @Synchronized fun recordTileDensity(zoom: Float) {
        val bucket = densityBucket(zoom) ?: return
        record("density", bucket.toString(), MAX_DENSITIES)
    }

    @Synchronized fun recordColdStart(millis: Long) = recordLatency("cold_start_ms", millis)

    @Synchronized fun recordTimeToFirstStroke(millis: Long) = recordLatency("time_to_first_stroke_ms", millis)

    @Synchronized fun recordNativeStrokePreview(millis: Long) = recordLatency("native_stroke_preview_ms", millis)

    @Synchronized fun snapshot(): Snapshot = Snapshot(
        ranked("brush", MAX_BRUSHES),
        ranked("tool_family", MAX_TOOL_FAMILIES),
        ranked("density", MAX_DENSITIES).mapNotNull(String::toIntOrNull),
        prefs.takeIf { it.contains("cold_start_ms") }?.getLong("cold_start_ms", 0L),
        prefs.takeIf { it.contains("time_to_first_stroke_ms") }?.getLong("time_to_first_stroke_ms", 0L),
        prefs.takeIf { it.contains("native_stroke_preview_ms") }?.getLong("native_stroke_preview_ms", 0L),
    )

    private fun record(kind: String, item: String, limit: Int) {
        val key = "$kind:$item"
        val sequenceKey = "sequence:$kind"
        val seenKey = "seen:$kind:$item"
        val sequence = prefs.getLong(sequenceKey, 0L).coerceAtMost(MAX_COUNT - 1) + 1L
        val count = prefs.getLong(key, 0L).coerceAtMost(MAX_COUNT - 1) + 1L
        prefs.edit().putLong(sequenceKey, sequence).putLong(key, count).putLong(seenKey, sequence).apply()
        val ranked = prefs.all.keys.filter { it.startsWith("$kind:") }
            .mapNotNull { name ->
                val hits = prefs.getLong(name, 0L)
                val lastSeen = prefs.getLong("seen:$name", 0L)
                if (hits <= 0L) null else name to decayedScore(hits, sequence - lastSeen)
            }
            .sortedWith(compareByDescending<Pair<String, Double>> { it.second }.thenBy { it.first })
        prefs.edit().also { edit ->
            ranked.drop(limit).forEach { (name, _) ->
                edit.remove(name)
                edit.remove("seen:$name")
            }
        }.apply()
    }

    private fun ranked(kind: String, limit: Int): List<String> {
        val sequence = prefs.getLong("sequence:$kind", 0L)
        return prefs.all.keys.filter { it.startsWith("$kind:") }
            .mapNotNull { name ->
                val hits = prefs.getLong(name, 0L)
                val lastSeen = prefs.getLong("seen:$name", 0L)
                if (hits <= 0L) null else name.removePrefix("$kind:") to decayedScore(hits, sequence - lastSeen)
            }
            .sortedWith(compareByDescending<Pair<String, Double>> { it.second }.thenBy { it.first })
            .take(limit).map { it.first }
    }

    private fun decayedScore(hits: Long, age: Long): Double = hits.toDouble() * 0.5.pow(age.coerceAtLeast(0L) / PROFILE_HALF_LIFE_EVENTS)

    private fun recordLatency(key: String, millis: Long) {
        if (millis < 0L) return
        val previous = prefs.takeIf { it.contains(key) }?.getLong(key, millis) ?: millis
        // EWMA dampens one slow launch without hiding a persistent regression.
        prefs.edit().putLong(key, if (previous == millis) millis else (previous * 3L + millis) / 4L).apply()
    }

    companion object {
        private const val MAX_BRUSHES = 16
        private const val MAX_TOOL_FAMILIES = 8
        private const val MAX_DENSITIES = 5
        private const val MIN_DENSITY_BUCKET = -4
        private const val MAX_DENSITY_BUCKET = 8
        private const val MAX_COUNT = 1_000_000L
        private const val PROFILE_HALF_LIFE_EVENTS = 64.0
        private val TOOL_FAMILIES = setOf("paint", "erase", "smudge")
        private const val LN_2 = 0.6931471805599453

        internal fun densityBucket(zoom: Float): Int? {
            if (!zoom.isFinite() || zoom <= 0f) return null
            return floor(ln(zoom.toDouble()) / LN_2).toInt().coerceIn(MIN_DENSITY_BUCKET, MAX_DENSITY_BUCKET)
        }

        fun from(context: Context) = StartupWorkloadProfile(
            context.getSharedPreferences("startup_workload_v1", Context.MODE_PRIVATE),
        )
    }
}
