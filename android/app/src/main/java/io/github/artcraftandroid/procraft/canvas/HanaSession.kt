package io.github.artcraftandroid.procraft.canvas

import android.graphics.Bitmap
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import io.github.artcraftandroid.procraft.AppLog
import io.github.artcraftandroid.procraft.core.NativeBrushSettings
import io.github.artcraftandroid.procraft.core.NativePenSample
import io.github.artcraftandroid.procraft.core.NativeRecoveryConfidence
import io.github.artcraftandroid.procraft.core.NativeRecoveryReport
import io.github.artcraftandroid.procraft.core.NativeStandardPaintSession
import io.github.artcraftandroid.procraft.core.inspectStandardPaintRecovery
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.cos
import kotlin.math.roundToInt
import kotlin.math.roundToLong
import kotlin.math.sin

internal fun nativeRecoveryNotice(report: NativeRecoveryReport?): String? {
    report ?: return null
    if (report.confidence == NativeRecoveryConfidence.COMPLETE && report.issue == null) return null
    val status = when (report.confidence) {
        NativeRecoveryConfidence.COMPLETE -> "The native sidecar checkpoint is complete."
        NativeRecoveryConfidence.PENDING_EDITS -> "The native sidecar contains ${report.pendingTransactions} pending journal transactions."
        NativeRecoveryConfidence.NO_CHECKPOINT -> "The native sidecar has no committed checkpoint."
        NativeRecoveryConfidence.UNRECOVERABLE -> "The native sidecar is marked unrecoverable."
    }
    val issue = report.issueDescription?.takeIf(String::isNotBlank)?.let { "\n\nRecovery issue: $it" }
        ?: report.issue?.let { "\n\nRecovery issue: $it" }.orEmpty()
    return "$status\n\nThe visible canvas is still the separate legacy artwork. Native sidecar edits are not merged into that canvas, so this report does not establish complete recovery of the visible artwork.$issue"
}

/** A point of a stroke the pen drew, in the canvas's own pixels. */
class HanaStrokePoint(
    val x: Double,
    val y: Double,
    val pressure: Double,
    val tiltRadians: Double,
    val orientationRadians: Double,
    val timestampMillis: Double,
) {
    fun penSample() = NativePenSample(
        x = x,
        y = y,
        pressure = pressure.coerceIn(0.0, 1.0),
        tiltX = (-sin(tiltRadians) * sin(orientationRadians)).coerceIn(-1.0, 1.0),
        tiltY = (sin(tiltRadians) * cos(orientationRadians)).coerceIn(-1.0, 1.0),
        // Android orientation is clockwise from the screen's positive Y axis; the native
        // sample stores azimuth clockwise from positive X.
        azimuthDegrees = nativeAzimuthDegrees(),
        timestampNs = (timestampMillis * 1_000_000.0).roundToLong().coerceAtLeast(0L).toULong(),
    )

    private fun nativeAzimuthDegrees(): Double {
        val degrees = Math.toDegrees(orientationRadians) + 90.0
        return (degrees % 360.0 + 360.0) % 360.0
    }
}

/**
 * The native Standard Paint session Kotlin owns for one artwork, kept in `native.session.sqlite` in
 * its folder. It opens an existing revision and saves a new one as the artwork is used. The legacy
 * canvas still draws for the user and saves the artwork.
 */
class HanaSession private constructor(
    val file: File,
    private val session: NativeStandardPaintSession,
    private val canvasWidth: Int,
    private val canvasHeight: Int,
    private val recoveryAtOpen: NativeRecoveryReport?,
    alreadySavedAt: Long?,
) : AutoCloseable {
    val revision: Long get() = session.documentRevision().toLong()

    private var savedDocumentRevision: Long? = alreadySavedAt

    /** Releases decoded preview tiles when Android sends an explicit trim callback. */
    fun trimMemory() {
        runCatching { session.trimMemory() }
            .onFailure { AppLog.w("HanaCreate", "the native tile cache could not be trimmed", it) }
    }

    /** Supplies the same platform sample used by the legacy canvas's shared Rust pressure policy. */
    fun updateMemory(totalSystemBytes: ULong, availableSystemBytes: ULong, gpuMemoryCapBytes: ULong? = null) {
        runCatching { session.updateMemory(totalSystemBytes, availableSystemBytes, gpuMemoryCapBytes) }
            .onFailure { AppLog.w("HanaCreate", "the native tile cache could not update its memory budget", it) }
    }

    /**
     * Writes the session's latest revision to its file and returns the new revision id. Null when
     * nothing has changed since the last save, or when the write failed.
     */
    @Synchronized
    fun save(): Long? {
        val documentRevision = revision
        if (documentRevision == savedDocumentRevision) return null
        return runCatching { session.save(null, 0uL) }
            .onSuccess {
                savedDocumentRevision = documentRevision
                AppLog.i("HanaCreate", "the native session saved revision $it")
            }
            .onFailure { AppLog.w("HanaCreate", "the native session did not save", it) }
            .getOrNull()
    }

    /**
     * Reports recovery state only for an existing persisted sidecar. Pending journal edits are
     * replayed by the native session, but they are not merged into the legacy canvas shown by Android.
     */
    fun recoveryNotice(): String? {
        // Keep the pre-open report. Native open may replay and commit pending strokes, but that
        // does not merge those strokes into the separate legacy canvas currently shown to users.
        return nativeRecoveryNotice(recoveryAtOpen)
    }

    /** Tracks the accepted sample sequence of the one active native stroke. */
    private data class ActiveStroke(val id: ULong, var nextSequence: ULong)
    private var activeStroke: ActiveStroke? = null

    /**
     * The bridge may enqueue its retained retry suffix after a drain reports zero processed
     * commands. Require two idle passes so that suffix is processed before a stroke is considered
     * committed.
     */
    private fun drainPendingInput() {
        var idlePasses = 0
        while (idlePasses < 2) {
            if (session.processPendingInput(64u) == 0u) idlePasses++ else idlePasses = 0
        }
    }

    /** Journals the stroke's first accepted sample before the input callback returns to its caller. */
    @Synchronized
    fun beginStroke(id: ULong, first: HanaStrokePoint, rgb: Int, diameter: Double, opacity: Double): Boolean = runCatching {
        check(activeStroke == null) { "a native stroke is already active" }
        require(diameter.isFinite() && diameter > 0.0) { "native brush diameter must be positive" }
        require(opacity.isFinite()) { "native brush opacity must be finite" }
        while (!session.beginStroke(id, brush(rgb, diameter, opacity), first.penSample())) {
            session.processPendingInput(64u)
        }
        session.processPendingInput(64u)
        activeStroke = ActiveStroke(id, 1uL)
        true
    }.getOrElse {
        AppLog.w("HanaCreate", "the native session did not begin a stroke", it)
        false
    }

    /** Journals each newly accepted motion batch, retaining exact per-stroke sample ordering. */
    @Synchronized
    fun appendStroke(id: ULong, points: List<HanaStrokePoint>): Boolean = runCatching {
        val active = checkNotNull(activeStroke) { "no native stroke is active" }
        check(active.id == id) { "native stroke id changed before completion" }
        for (chunk in points.chunked(APPEND_BATCH)) {
            val samples = chunk.map(HanaStrokePoint::penSample)
            var offset = 0
            while (offset < samples.size) {
                val remaining = samples.subList(offset, samples.size)
                val accepted = session.appendSequencedSamples(id, active.nextSequence, remaining)
                if (accepted == 0u) {
                    session.processPendingInput(64u)
                } else {
                    check(accepted <= remaining.size.toUInt()) { "native bridge accepted more samples than supplied" }
                    offset += accepted.toInt()
                    active.nextSequence += accepted.toULong()
                    session.processPendingInput(64u)
                }
            }
        }
        true
    }.getOrElse {
        AppLog.w("HanaCreate", "the native session did not append a stroke batch", it)
        false
    }

    /** Completes the stroke only after all previously accepted samples have been journaled. */
    @Synchronized
    fun endStroke(id: ULong): Boolean = runCatching {
        val active = checkNotNull(activeStroke) { "no native stroke is active" }
        check(active.id == id) { "native stroke id changed before completion" }
        while (!session.endStroke(id)) session.processPendingInput(64u)
        drainPendingInput()
        activeStroke = null
        true
    }.getOrElse {
        AppLog.w("HanaCreate", "the native session did not end a stroke", it)
        false
    }

    /** Cancels a gesture when another pointer or the system takes ownership of the input. */
    @Synchronized
    fun cancelStroke(id: ULong): Boolean = runCatching {
        val active = activeStroke ?: return true
        check(active.id == id) { "native stroke id changed before cancellation" }
        while (!session.cancelStroke(id)) session.processPendingInput(64u)
        drainPendingInput()
        activeStroke = null
        true
    }.getOrElse {
        AppLog.w("HanaCreate", "the native session did not cancel a stroke", it)
        false
    }

    /** Steps the native history back one transaction, as Android undo does. */
    @Synchronized
    fun undo(): Boolean = runCatching {
        session.undo()
        true
    }.getOrElse {
        AppLog.w("HanaCreate", "the native session did not undo", it)
        false
    }

    /** Re-applies the transaction Android redo brings back. */
    @Synchronized
    fun redo(): Boolean = runCatching {
        session.redo()
        true
    }.getOrElse {
        AppLog.w("HanaCreate", "the native session did not redo", it)
        false
    }

    private fun brush(rgb: Int, diameter: Double, opacity: Double) = NativeBrushSettings(
        brushId = 1uL,
        brushVersion = 1u,
        diameter = diameter,
        red = (((rgb shr 16) and 0xFF) * 257).toUShort(),
        green = (((rgb shr 8) and 0xFF) * 257).toUShort(),
        blue = ((rgb and 0xFF) * 257).toUShort(),
        alpha = (opacity.coerceIn(0.0, 1.0) * 0xFFFF).roundToInt().coerceIn(0, 0xFFFF).toUShort(),
        blendMode = 0u.toUByte(),
        deterministicSeed = 7uL,
    )

    /** The session's own render of the whole canvas, at most [maxSide] pixels across. */
    fun previewImage(maxSide: Int): ImageBitmap? {
        val dimensions = nativePreviewDimensions(canvasWidth, canvasHeight, maxSide)
        val width = dimensions.width
        val height = dimensions.height
        val bytes = runCatching {
            session.renderTileRgba16(0.0, 0.0, width.toUInt(), height.toUInt(), dimensions.scale)
        }.getOrNull() ?: return null
        if (bytes.size != width * height * 8) return null
        val buffer = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
        val pixels = IntArray(width * height)
        for (i in pixels.indices) {
            val r = buffer.short.toInt() and 0xFFFF
            val g = buffer.short.toInt() and 0xFFFF
            val b = buffer.short.toInt() and 0xFFFF
            val a = buffer.short.toInt() and 0xFFFF
            pixels[i] = (a * 255 / 0xFFFF shl 24) or (r * 255 / 0xFFFF shl 16) or (g * 255 / 0xFFFF shl 8) or (b * 255 / 0xFFFF)
        }
        val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        bitmap.setPixels(pixels, 0, width, 0, 0, width, height)
        return bitmap.asImageBitmap()
    }

    @Synchronized
    override fun close() = session.close()

    companion object {
        const val FILE_NAME = "native.session.sqlite"
        private const val LEGACY_FILE_NAME = "native.hanacreate"

        /** The pixels the preview is rendered across; the canvas screen shows it at 110 dp. */
        const val PREVIEW_SIDE = 320

        /** Samples the session takes in one `appendSamples` call, well under its cap. */
        private const val APPEND_BATCH = 256

        /** Opens the artwork's kept native session, or creates its first native sidecar. */
        fun openOrCreate(dir: File, width: Int, height: Int, dpi: Int, title: String): HanaSession {
            val file = File(dir, FILE_NAME).takeIf { it.isFile }
                ?: File(dir, LEGACY_FILE_NAME).takeIf { it.isFile }
                ?: File(dir, FILE_NAME)
            val existing = file.isFile
            val recovery = if (existing) inspectStandardPaintRecovery(file.path) else null
            val session = if (existing) {
                NativeStandardPaintSession.open(file.path)
            } else {
                NativeStandardPaintSession.create(
                    file.path,
                    width.coerceAtLeast(1).toUInt(),
                    height.coerceAtLeast(1).toUInt(),
                    dpi.coerceAtLeast(1).toUInt(),
                    title,
                )
            }
            val nativeSize = session.canvasSize()
            val expectedWidth = width.coerceAtLeast(1).toUInt()
            val expectedHeight = height.coerceAtLeast(1).toUInt()
            if (nativeSize.width != expectedWidth || nativeSize.height != expectedHeight) {
                session.close()
                throw IllegalStateException(
                    "HanaCreate native painting data has a ${nativeSize.width} × ${nativeSize.height} canvas, " +
                        "but this artwork is ${expectedWidth} × ${expectedHeight}. The native session was left unchanged.",
                )
            }
            val savedRevision = if (
                !existing || (
                    recovery != null && recovery.confidence == NativeRecoveryConfidence.COMPLETE &&
                        recovery.pendingTransactions == 0uL && recovery.issue == null
                    )
            ) session.documentRevision().toLong() else null
            return HanaSession(
                file,
                session,
                nativeSize.width.toInt(),
                nativeSize.height.toInt(),
                recovery,
                savedRevision,
            )
        }
    }
}
