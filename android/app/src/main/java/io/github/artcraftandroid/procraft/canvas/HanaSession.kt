package io.github.artcraftandroid.procraft.canvas

import android.graphics.Bitmap
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import io.github.artcraftandroid.procraft.AppLog
import io.github.artcraftandroid.procraft.core.NativeBrushSettings
import io.github.artcraftandroid.procraft.core.NativePenSample
import io.github.artcraftandroid.procraft.core.NativeSessionBridgeException
import io.github.artcraftandroid.procraft.core.NativeStandardPaintSession
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.roundToInt

/** A point of a stroke the pen drew, in the canvas's own pixels. */
class HanaStrokePoint(val x: Double, val y: Double, val pressure: Double) {
    fun penSample(timestampNs: ULong) = NativePenSample(
        x = x,
        y = y,
        pressure = pressure.coerceIn(0.0, 1.0),
        tiltX = 0.0,
        tiltY = 0.0,
        azimuthDegrees = 0.0,
        timestampNs = timestampNs,
    )
}

/**
 * The native Standard Paint session Kotlin owns for one artwork, kept in `native.hanacreate` in its
 * folder. It opens an existing revision and saves a new one as the artwork is used. The legacy
 * canvas still draws for the user and saves the artwork.
 */
class HanaSession private constructor(
    val file: File,
    private val session: NativeStandardPaintSession,
    private val canvasWidth: Int,
    private val canvasHeight: Int,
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
     * The pen's own width is under a pixel in a preview this small, so the stroke is drawn at the least
     * width that still reads on the card.
     */
    private val diameter = (canvasWidth * 1.5 / PREVIEW_SIDE).coerceIn(1.5, 60.0)
    private var nextStroke = 1uL

    /** Draws [points] into the session as one stroke in the colour [rgb]. False when it did not take it. */
    fun addStroke(points: List<HanaStrokePoint>, rgb: Int): Boolean = runCatching {
        if (points.size < 2) return false
        val id = nextStroke++
        if (!session.beginStroke(id, brush(rgb), points.first().penSample(0uL))) return false
        var at = 1uL
        for (chunk in points.subList(1, points.size).chunked(APPEND_BATCH)) {
            session.appendSamples(id, chunk.map { it.penSample(at++ * SAMPLE_PERIOD_NS) })
        }
        session.endStroke(id)
        session.processPendingInput(64u)
        true
    }.getOrElse {
        AppLog.w("HanaCreate", "the native session did not take a stroke", it)
        false
    }

    private fun brush(rgb: Int) = NativeBrushSettings(
        brushId = 1uL,
        brushVersion = 1u,
        diameter = diameter,
        red = (((rgb shr 16) and 0xFF) * 257).toUShort(),
        green = (((rgb shr 8) and 0xFF) * 257).toUShort(),
        blue = ((rgb and 0xFF) * 257).toUShort(),
        alpha = 0xFFFFu.toUShort(),
        blendMode = 0u.toUByte(),
        deterministicSeed = 7uL,
    )

    /** The session's own render of the whole canvas, at most [maxSide] pixels across. */
    fun previewImage(maxSide: Int): ImageBitmap? {
        val scale = maxSide.toDouble() / canvasWidth.coerceAtLeast(1)
        val width = maxSide
        val height = (canvasHeight * scale).roundToInt().coerceIn(1, maxSide)
        val bytes = runCatching {
            session.renderTileRgba16(0.0, 0.0, width.toUInt(), height.toUInt(), scale)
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

    override fun close() = session.close()

    companion object {
        const val FILE_NAME = "native.hanacreate"

        /** The pixels the preview is rendered across; the canvas screen shows it at 110 dp. */
        const val PREVIEW_SIDE = 320

        /** Samples the session takes in one `appendSamples` call, well under its cap. */
        private const val APPEND_BATCH = 256

        /** The pen's own rate, so the engine gets a smooth course whatever arrived with each event. */
        private const val SAMPLE_PERIOD_NS = 4_000_000uL

        /** The artwork's kept native session, else one started for it. Null when it can't be made. */
        fun openOrCreate(dir: File, width: Int, height: Int, dpi: Int, title: String): HanaSession? = try {
            val file = File(dir, FILE_NAME)
            val existing = file.isFile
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
            HanaSession(
                file,
                session,
                width.coerceAtLeast(1),
                height.coerceAtLeast(1),
                if (existing) session.documentRevision().toLong() else null,
            )
        } catch (e: NativeSessionBridgeException) {
            AppLog.w("HanaCreate", "the native session did not open", e)
            null
        }
    }
}
