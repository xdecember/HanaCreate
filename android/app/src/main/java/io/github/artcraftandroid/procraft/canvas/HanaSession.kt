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
import kotlin.math.cos
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.sin

/**
 * The native Standard Paint session Kotlin owns for one artwork, kept in `native.hanacreate` in its
 * folder. The legacy canvas still draws and saves; this session is opened beside it so the native
 * input path and renderer have an owner to draw into.
 */
class HanaSession private constructor(
    val file: File,
    private val session: NativeStandardPaintSession,
    private val canvasWidth: Int,
    private val canvasHeight: Int,
) : AutoCloseable {
    val revision: Long get() = session.documentRevision().toLong()

    /** A ring in the middle of the canvas, so the native render has a stroke to show. */
    fun paintFirstMark() {
        val short = min(canvasWidth, canvasHeight).toDouble()
        val brush = NativeBrushSettings(
            brushId = 1uL,
            brushVersion = 1u,
            diameter = (short / 60.0).coerceAtLeast(4.0),
            red = 0xFFFFu.toUShort(),
            green = 0xFFFFu.toUShort(),
            blue = 0xFFFFu.toUShort(),
            alpha = 0xFFFFu.toUShort(),
            blendMode = 0u.toUByte(),
            deterministicSeed = 7uL,
        )
        val radius = short * 0.25
        val cx = canvasWidth / 2.0
        val cy = canvasHeight / 2.0
        fun at(i: Int): NativePenSample {
            val turn = i / 96.0 * 2.0 * Math.PI
            return NativePenSample(
                x = cx + radius * cos(turn),
                y = cy + radius * sin(turn),
                pressure = 1.0,
                tiltX = 0.0,
                tiltY = 0.0,
                azimuthDegrees = 0.0,
                timestampNs = i.toULong() * 4_000_000uL,
            )
        }
        if (!session.beginStroke(1uL, brush, at(0))) return
        session.appendSamples(1uL, (1..96).map(::at))
        session.endStroke(1uL)
        session.processPendingInput(64u)
    }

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

        /** The artwork's kept native session, else one started for it. Null when it can't be made. */
        fun openOrCreate(dir: File, width: Int, height: Int, dpi: Int, title: String): HanaSession? = try {
            val file = File(dir, FILE_NAME)
            val session = if (file.isFile) {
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
            HanaSession(file, session, width.coerceAtLeast(1), height.coerceAtLeast(1))
        } catch (e: NativeSessionBridgeException) {
            AppLog.w("HanaCreate", "the native session did not open", e)
            null
        }
    }
}
