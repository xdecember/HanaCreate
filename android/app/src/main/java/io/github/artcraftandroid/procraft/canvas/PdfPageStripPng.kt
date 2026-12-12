package io.github.artcraftandroid.procraft.canvas

import android.graphics.Bitmap
import android.graphics.Matrix
import android.graphics.Rect
import android.graphics.pdf.PdfRenderer
import java.io.BufferedOutputStream
import java.io.DataOutputStream
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.util.zip.CRC32
import java.util.zip.Deflater
import java.util.zip.DeflaterOutputStream

/**
 * Rasterizes a PDF page into one PNG using a bounded strip bitmap.
 *
 * PdfRenderer renders in destination coordinates, so each strip uses the same page scale and
 * shifts the destination origin by its top row. The PNG encoder streams scanlines through zlib;
 * neither a full-page Bitmap nor a full-page RGBA byte array is created.
 */
internal object PdfPageStripPng {
    private const val STRIP_HEIGHT = 128
    private const val PNG_SIGNATURE_BYTES = 8

    fun render(
        page: PdfRenderer.Page,
        output: File,
        width: Int,
        height: Int,
        scale: Float,
        offsetX: Float,
        offsetY: Float,
    ) {
        require(width > 0 && height > 0)
        require(scale.isFinite() && scale > 0f)
        require(offsetX.isFinite() && offsetY.isFinite())

        val strip = Bitmap.createBitmap(width, minOf(STRIP_HEIGHT, height), Bitmap.Config.ARGB_8888)
        val pixels = IntArray(width)
        val scanline = ByteArray(1 + width * 4)
        val compressed = File(output.parentFile, "${output.name}.zlib")
        val deflater = Deflater(Deflater.DEFAULT_COMPRESSION)
        try {
            FileOutputStream(compressed).use { raw ->
                DeflaterOutputStream(raw, deflater, 64 * 1024).use { zlib ->
                    var top = 0
                    while (top < height) {
                        val rows = minOf(strip.height, height - top)
                        strip.eraseColor(android.graphics.Color.WHITE)
                        val transform = Matrix().apply {
                            postScale(scale, scale)
                            postTranslate(offsetX, offsetY - top)
                        }
                        page.render(
                            strip,
                            Rect(0, 0, width, rows),
                            transform,
                            PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY,
                        )
                        for (y in 0 until rows) {
                            strip.getPixels(pixels, 0, width, 0, y, width, 1)
                            scanline[0] = 0
                            var at = 1
                            for (pixel in pixels) {
                                scanline[at++] = (pixel shr 16).toByte()
                                scanline[at++] = (pixel shr 8).toByte()
                                scanline[at++] = pixel.toByte()
                                scanline[at++] = (pixel ushr 24).toByte()
                            }
                            zlib.write(scanline)
                        }
                        top += rows
                    }
                }
            }
            writePng(output, width, height, compressed)
        } finally {
            strip.recycle()
            deflater.end()
            compressed.delete()
        }
    }

    private fun writePng(output: File, width: Int, height: Int, compressed: File) {
        val compressedLength = compressed.length()
        require(compressedLength in 1..0xFFFF_FFFFL) { "compressed PDF page is too large for a PNG IDAT chunk" }
        DataOutputStream(BufferedOutputStream(FileOutputStream(output))).use { png ->
            png.write(byteArrayOf(137.toByte(), 80, 78, 71, 13, 10, 26, 10), 0, PNG_SIGNATURE_BYTES)
            val header = java.io.ByteArrayOutputStream(13).also { bytes ->
                DataOutputStream(bytes).use { data ->
                    data.writeInt(width)
                    data.writeInt(height)
                    data.writeByte(8)
                    data.writeByte(6)
                    data.writeByte(0)
                    data.writeByte(0)
                    data.writeByte(0)
                }
            }.toByteArray()
            writeChunk(png, "IHDR", header)

            val type = "IDAT".toByteArray(Charsets.US_ASCII)
            png.writeInt(compressedLength.toInt())
            png.write(type)
            val crc = CRC32().apply { update(type) }
            FileInputStream(compressed).use { input ->
                val buffer = ByteArray(64 * 1024)
                while (true) {
                    val count = input.read(buffer)
                    if (count < 0) break
                    png.write(buffer, 0, count)
                    crc.update(buffer, 0, count)
                }
            }
            png.writeInt(crc.value.toInt())
            writeChunk(png, "IEND", ByteArray(0))
        }
    }

    private fun writeChunk(output: DataOutputStream, typeName: String, data: ByteArray) {
        val type = typeName.toByteArray(Charsets.US_ASCII)
        val crc = CRC32().apply {
            update(type)
            update(data)
        }
        output.writeInt(data.size)
        output.write(type)
        output.write(data)
        output.writeInt(crc.value.toInt())
    }
}
