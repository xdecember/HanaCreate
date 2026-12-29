package io.github.artcraftandroid.procraft.canvas

import kotlin.math.roundToInt

/** Pixel dimensions for a whole-canvas preview, fitted inside a square output bound. */
internal data class HanaPreviewDimensions(val width: Int, val height: Int, val scale: Double)

internal fun nativePreviewDimensions(canvasWidth: Int, canvasHeight: Int, maxSide: Int): HanaPreviewDimensions {
    val sourceWidth = canvasWidth.coerceAtLeast(1)
    val sourceHeight = canvasHeight.coerceAtLeast(1)
    val bound = maxSide.coerceAtLeast(1)
    val scale = bound.toDouble() / maxOf(sourceWidth, sourceHeight)
    return HanaPreviewDimensions(
        width = (sourceWidth * scale).roundToInt().coerceAtLeast(1),
        height = (sourceHeight * scale).roundToInt().coerceAtLeast(1),
        scale = scale,
    )
}
