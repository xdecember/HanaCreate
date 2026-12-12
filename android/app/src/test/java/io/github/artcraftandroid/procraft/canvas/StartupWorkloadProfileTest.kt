package io.github.artcraftandroid.procraft.canvas

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class StartupWorkloadProfileTest {
    @Test
    fun tileDensityUsesLogarithmicZoomBuckets() {
        assertEquals(0, StartupWorkloadProfile.densityBucket(1f))
        assertEquals(1, StartupWorkloadProfile.densityBucket(2f))
        assertEquals(2, StartupWorkloadProfile.densityBucket(4f))
        assertEquals(-1, StartupWorkloadProfile.densityBucket(0.5f))
        assertEquals(-4, StartupWorkloadProfile.densityBucket(0.01f))
        assertEquals(8, StartupWorkloadProfile.densityBucket(1024f))
    }

    @Test
    fun invalidZoomDoesNotCreateAWorkloadBucket() {
        assertNull(StartupWorkloadProfile.densityBucket(0f))
        assertNull(StartupWorkloadProfile.densityBucket(Float.NaN))
        assertNull(StartupWorkloadProfile.densityBucket(Float.POSITIVE_INFINITY))
    }
}
