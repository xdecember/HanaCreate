package io.github.artcraftandroid.procraft.canvas

import org.junit.Assert.assertEquals
import org.junit.Test

class HanaPreviewDimensionsTest {
    @Test
    fun tallAndWideCanvasesKeepTheirAspectInsideTheBound() {
        val tall = nativePreviewDimensions(600, 1200, 320)
        assertEquals(160, tall.width)
        assertEquals(320, tall.height)
        assertEquals(320.0 / 1200.0, tall.scale, 1e-12)

        val wide = nativePreviewDimensions(1920, 1080, 320)
        assertEquals(320, wide.width)
        assertEquals(180, wide.height)
        assertEquals(1.0 / 6.0, wide.scale, 1e-12)
    }

    @Test
    fun squareAndSmallCanvasesStayWithinTheBound() {
        val square = nativePreviewDimensions(2048, 2048, 320)
        val small = nativePreviewDimensions(80, 40, 320)

        assertEquals(320, square.width)
        assertEquals(320, square.height)
        assertEquals(320, small.width)
        assertEquals(160, small.height)
    }

    @Test
    fun invalidDimensionsAreSafelyNormalized() {
        val result = nativePreviewDimensions(0, -8, 0)

        assertEquals(1, result.width)
        assertEquals(1, result.height)
        assertEquals(1.0, result.scale, 0.0)
    }
}
