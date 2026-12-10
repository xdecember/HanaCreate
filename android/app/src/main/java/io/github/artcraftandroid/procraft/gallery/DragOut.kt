package io.github.artcraftandroid.procraft.gallery

import android.content.ClipData
import android.content.ClipDescription
import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.database.Cursor
import android.database.MatrixCursor
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Point
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.OpenableColumns
import android.view.View
import android.widget.Toast
import io.github.artcraftandroid.procraft.canvas.CanvasViewModel
import io.github.artcraftandroid.procraft.core.CanvasSession
import io.github.artcraftandroid.procraft.core.PackageTimeLapse
import java.io.File

/**
 * Artworks dragged out of the gallery into other apps. Each is offered in the formats the
 * settings prefer, as a file made only when the other app opens it.
 *
 * Its addresses are `content://<package>.drag/<format>/<the artwork's folder under the gallery>/<file name>`.
 */
class DragProvider : ContentProvider() {
    override fun onCreate() = true

    override fun getType(uri: Uri): String? = uri.pathSegments.firstOrNull()?.let(::mime)

    override fun query(uri: Uri, projection: Array<out String>?, selection: String?, selectionArgs: Array<out String>?, sortOrder: String?): Cursor {
        val name = uri.lastPathSegment?.let { File(it).name } ?: ""
        val made = context?.let { made(it, uri) }?.takeIf { it.exists() }
        return MatrixCursor(arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)).apply { addRow(arrayOf<Any?>(name, made?.length())) }
    }

    override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor? {
        val ctx = context ?: return null
        val segments = uri.pathSegments
        if (segments.size != 3 || mode != "r") return null
        val root = File(ctx.filesDir, "artworks").canonicalFile
        val dir = File(root, segments[1]).canonicalFile
        if (!dir.path.startsWith(root.path + File.separator) || !File(dir, "artwork.json").exists()) return null
        val out = made(ctx, uri) ?: return null
        // made again only if the artwork changed since; the address names the file, so one written
        // under another name isn't served
        if (out.lastModified() < File(dir, "artwork.json").lastModified() || !out.exists()) {
            val written = exportArtwork(dir, segments[0], out)
            if (written?.path != out.path) {
                written?.delete()
                out.delete()
                return null
            }
        }
        return ParcelFileDescriptor.open(out, ParcelFileDescriptor.MODE_READ_ONLY)
    }

    override fun insert(uri: Uri, values: ContentValues?): Uri? = null

    override fun delete(uri: Uri, selection: String?, selectionArgs: Array<out String>?) = 0

    override fun update(uri: Uri, values: ContentValues?, selection: String?, selectionArgs: Array<out String>?) = 0

    companion object {
        private val Extensions = mapOf(
            CanvasViewModel.OWN_LABEL to CanvasViewModel.OWN_EXTENSION,
            CanvasViewModel.PACKAGE_LABEL to CanvasViewModel.PACKAGE_EXTENSION,
            "PSD" to "psd",
            "JPEG" to "jpg",
            "PNG" to "png",
            "TIFF" to "tif",
        )

        fun mime(format: String): String = when (format) {
            "PSD" -> "image/vnd.adobe.photoshop"
            "JPEG" -> "image/jpeg"
            "PNG" -> "image/png"
            "TIFF" -> "image/tiff"
            else -> "application/octet-stream"
        }

        /** Where the file for [uri] is made: one folder per format and artwork. */
        private fun made(ctx: Context, uri: Uri): File? {
            val segments = uri.pathSegments
            if (segments.size != 3) return null
            val folder = (segments[0] + "-" + segments[1]).map { if (it.isLetterOrDigit()) it else '_' }.joinToString("")
            return File(File(ctx.cacheDir, "drags/$folder").apply { mkdirs() }, File(segments[2]).name)
        }

        /** The address of artwork [a] (in the gallery at [root]) as [format]. */
        fun uri(ctx: Context, format: String, a: Artwork, root: File): Uri {
            val base = io.github.artcraftandroid.procraft.core.exportFileName(a.name, false)
            return Uri.Builder().scheme("content").authority(ctx.packageName + ".drag")
                .appendPath(format).appendPath(a.dir.relativeTo(root).path).appendPath("$base.${Extensions[format] ?: "bin"}").build()
        }
    }
}

/**
 * Writes the artwork saved in [dir] to [out] as [format] (one of [CanvasViewModel.DRAG_FORMATS], or
 * of the gallery's still [CanvasViewModel.SHARE_FORMATS]), answering the file it wrote.
 */
fun exportArtwork(dir: File, format: String, out: File, pdfQuality: Int = 100): File? = runCatching {
    CanvasSession.open(dir.path).use { s ->
        if (!s.prepareOffscreen()) return@runCatching null
        when (format) {
            // ours a HanaCreate package, or the layered package named for what it is
            CanvasViewModel.OWN_LABEL ->
                writeOwnFormat(s, out, io.github.artcraftandroid.procraft.canvas.TimeLapse(dir).forPackage()).file
            CanvasViewModel.PACKAGE_LABEL -> {
                s.exportPackage(out.path, System.nanoTime().toULong(), io.github.artcraftandroid.procraft.canvas.TimeLapse(dir).forPackage())
                out
            }
            "PDF" -> out.also { s.exportPdf(out.path, false, pdfQuality.toUByte()) }
            "PSD" -> out.also { s.exportPsd(out.path) }
            "TIFF" -> out.also { s.exportTiff(out.path) }
            "PNG" -> out.also { s.exportPng(out.path) }
            "JPEG" -> out.also { s.exportJpeg(out.path) }
            else -> null
        }
    }
}.getOrNull()

/** The newest of an artwork's generations a HanaCreate package keeps, as the desktop app keeps eight. */
private const val KEPT_GENERATIONS = 8

/**
 * What an artwork was written as: its [file], and [reason], the HanaCreate document's limit this
 * artwork meets, when the file is the layered package instead (none when it is a HanaCreate one).
 */
class OwnWrite(val file: File, val reason: String? = null)

/**
 * Writes the artwork [s] has to [out] as HanaCreate's own format. An artwork a HanaCreate document
 * doesn't keep yet is written as the layered package it has been saved as, beside [out] and named
 * for what it is, rather than left in a `.hanacreate` file that isn't one.
 */
fun writeOwnFormat(s: CanvasSession, out: File, timeLapse: PackageTimeLapse? = null): OwnWrite {
    val packageFile = File(out.parentFile, "${out.nameWithoutExtension}.${CanvasViewModel.PACKAGE_EXTENSION}")
    // a share's file is scratch, written again from scratch: an export left there by an earlier share
    // would otherwise hold a newer revision than this session's and refuse to be saved over
    out.delete()
    packageFile.delete()
    val refused = s.ownFormatRefusal()
    if (refused != null) {
        s.exportPackage(packageFile.path, System.nanoTime().toULong(), timeLapse)
        return OwnWrite(packageFile, refused)
    }
    s.exportHanacreate(out.path, KEPT_GENERATIONS.toUInt())
    return OwnWrite(out)
}

/** Why artwork [a] can't be a HanaCreate artwork yet, as the app says it; null if it can. */
private fun refusalOf(a: Artwork): String? =
    runCatching { CanvasSession.open(a.dir.path).use { it.ownFormatRefusal() } }.getOrNull()

/** What the gallery's own drags carry, so it can tell them from another app's. */
class GalleryDrag(val entry: GalleryEntry)

/** How opaque a dragged artwork's (or stack's) picture is. */
private const val DRAG_PICTURE_ALPHA = 204

/**
 * Starts dragging artwork [a] (in the gallery at [root]) from [view]: out to other apps in the
 * preferred file format (and the preferred picture format too when that file isn't a picture),
 * and within the gallery. Its picture is the thumbnail at [width] x [height] pixels, a little
 * see-through, held at [touch] (from its top left).
 */
fun startArtworkDrag(view: View, a: Artwork, root: File, width: Int, height: Int, touch: Point): Boolean {
    val ctx = view.context
    val prefs = ctx.getSharedPreferences("interface", Context.MODE_PRIVATE)
    val preferred = CanvasViewModel.DRAG_FORMATS.getOrElse(prefs.getInt(CanvasViewModel.DRAG_FORMAT, 0)) { "HanaCreate" }
    // an artwork a HanaCreate document doesn't keep yet goes out as the layered package, so the
    // file the other app gets is named for what it holds
    val refused = if (preferred == CanvasViewModel.OWN_LABEL) refusalOf(a) else null
    if (refused != null) Toast.makeText(ctx, "$refused It is dragged out as a ${CanvasViewModel.PACKAGE_LABEL} package instead.", Toast.LENGTH_LONG).show()
    val file = if (refused != null) CanvasViewModel.PACKAGE_LABEL else preferred
    val image = CanvasViewModel.DRAG_IMAGE_FORMATS.getOrElse(prefs.getInt(CanvasViewModel.DRAG_IMAGE_FORMAT, 0)) { "JPEG" }
    val formats = if (file in CanvasViewModel.DRAG_IMAGE_FORMATS) listOf(file) else listOf(file, image)
    val clip = ClipData(ClipDescription(a.name, formats.map(DragProvider::mime).toTypedArray()), ClipData.Item(DragProvider.uri(ctx, formats[0], a, root)))
    formats.drop(1).forEach { clip.addItem(ClipData.Item(DragProvider.uri(ctx, it, a, root))) }
    // opaque, so the picture keeps its own alpha rather than the system's
    val flags = View.DRAG_FLAG_GLOBAL or View.DRAG_FLAG_GLOBAL_URI_READ or View.DRAG_FLAG_OPAQUE
    return view.startDragAndDrop(clip, dragPicture(view, a.thumbnail, width, height, touch), GalleryDrag(a), flags)
}

/** Starts dragging stack [s] from [view], within the gallery only; its picture as an artwork's is, its top artwork's. */
fun startStackDrag(view: View, s: Stack, width: Int, height: Int, touch: Point): Boolean {
    val top = s.artworks.firstOrNull() ?: return false
    return view.startDragAndDrop(null, dragPicture(view, top.thumbnail, width, height, touch), GalleryDrag(s), View.DRAG_FLAG_OPAQUE)
}

/** A dragged thing's picture: [thumbnail] at [width] x [height] pixels on white with rounded corners, a little see-through, held at [touch]. */
private fun dragPicture(view: View, thumbnail: File, width: Int, height: Int, touch: Point): View.DragShadowBuilder {
    val thumb = BitmapFactory.decodeFile(thumbnail.path)
    val w = width.coerceAtLeast(1)
    val h = height.coerceAtLeast(1)
    val r = 8f * view.resources.displayMetrics.density
    return object : View.DragShadowBuilder(view) {
        override fun onProvideShadowMetrics(size: Point, at: Point) {
            size.set(w, h)
            at.set(touch.x.coerceIn(0, w - 1), touch.y.coerceIn(0, h - 1))
        }

        override fun onDrawShadow(canvas: android.graphics.Canvas) {
            val frame = android.graphics.RectF(0f, 0f, w.toFloat(), h.toFloat())
            val layer = canvas.saveLayerAlpha(frame, DRAG_PICTURE_ALPHA)
            canvas.clipPath(android.graphics.Path().apply { addRoundRect(frame, r, r, android.graphics.Path.Direction.CW) })
            canvas.drawColor(android.graphics.Color.WHITE)
            thumb?.let { canvas.drawBitmap(it, null, frame, android.graphics.Paint(android.graphics.Paint.FILTER_BITMAP_FLAG)) }
            canvas.restoreToCount(layer)
        }
    }
}
