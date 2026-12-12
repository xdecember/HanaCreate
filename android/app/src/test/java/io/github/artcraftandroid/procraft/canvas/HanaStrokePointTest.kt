package io.github.artcraftandroid.procraft.canvas

import kotlin.math.PI
import org.junit.Assert.assertEquals
import org.junit.Test

class HanaStrokePointTest {
    @Test
    fun nativeSampleKeepsPressureTiltAndPlatformTimestamp() {
        val sample = HanaStrokePoint(
            x = 12.5,
            y = 24.0,
            pressure = 0.75,
            tiltRadians = PI / 6.0,
            orientationRadians = PI / 2.0,
            timestampMillis = 123.0,
        ).penSample()

        assertEquals(12.5, sample.x, 1e-9)
        assertEquals(24.0, sample.y, 1e-9)
        assertEquals(0.75, sample.pressure, 1e-9)
        assertEquals(-0.5, sample.tiltX, 1e-9)
        assertEquals(0.0, sample.tiltY, 1e-9)
        assertEquals(180.0, sample.azimuthDegrees, 1e-9)
        assertEquals(123_000_000uL, sample.timestampNs)
    }
}
