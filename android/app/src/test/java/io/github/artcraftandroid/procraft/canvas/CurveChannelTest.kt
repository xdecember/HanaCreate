package io.github.artcraftandroid.procraft.canvas

import org.junit.Assert.assertEquals
import org.junit.Test

class CurveChannelTest {
    /** Discord, 2026-12-07: Curves' Alpha chose Blue, as every row past the fourth was taken as Blue. */
    @Test
    fun eachRowChoosesItsOwnChannelAlphaToo() {
        for (row in 0 until 5) assertEquals(row, curveChannelChosen(row, 5))
        // four rows (no Alpha): each its own
        for (row in 0 until 4) assertEquals(row, curveChannelChosen(row, 4))
    }

    @Test
    fun aRowPastTheChannelsIsTheLast() {
        assertEquals(3, curveChannelChosen(4, 4))
        assertEquals(0, curveChannelChosen(-1, 5))
        assertEquals(0, curveChannelChosen(2, 0))
    }
}
