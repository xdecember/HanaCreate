package io.github.artcraftandroid.procraft.canvas

import io.github.artcraftandroid.procraft.AppLog
import io.github.artcraftandroid.procraft.core.NativeSessionBridgeException
import io.github.artcraftandroid.procraft.core.NativeStandardPaintSession
import java.io.File

/**
 * The native Standard Paint session Kotlin owns for one artwork, kept in `native.hanacreate` in its
 * folder. The legacy canvas still draws and saves; this session is opened beside it so the native
 * input path and renderer have an owner to draw into.
 */
class HanaSession private constructor(val file: File, private val session: NativeStandardPaintSession) : AutoCloseable {
    val revision: Long get() = session.documentRevision().toLong()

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
            HanaSession(file, session)
        } catch (e: NativeSessionBridgeException) {
            AppLog.w("HanaCreate", "the native session did not open", e)
            null
        }
    }
}
