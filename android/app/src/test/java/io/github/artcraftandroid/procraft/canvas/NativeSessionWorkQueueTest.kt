package io.github.artcraftandroid.procraft.canvas

import kotlinx.coroutines.CoroutineExceptionHandler
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.joinAll
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class NativeSessionWorkQueueTest {
    @Test
    fun teardownRegistryTracksOverlappingArtworkClosesIndependently() {
        val registry = NativeSessionTeardownRegistry()

        registry.begin("artwork-a")
        registry.begin("artwork-b")
        registry.begin("artwork-a")

        assertTrue(registry.isClosing("artwork-a"))
        assertTrue(registry.isClosing("artwork-b"))
        registry.end("artwork-a")
        assertTrue(registry.isClosing("artwork-a"))
        assertTrue(registry.isClosing("artwork-b"))
        registry.end("artwork-b")
        assertTrue(!registry.isClosing("artwork-b"))
        assertTrue(registry.isClosing("artwork-a"))
        registry.end("artwork-a")
        assertTrue(!registry.isClosing("artwork-a"))
    }

    @Test
    fun laterTeardownStillRunsAfterAnEarlierOperationFails() = runBlocking {
        val failures = java.util.concurrent.CopyOnWriteArrayList<Throwable>()
        val handler = CoroutineExceptionHandler { _, error -> failures += error }
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default + handler)
        try {
            val queue = NativeSessionWorkQueue(scope)
            val events = java.util.concurrent.CopyOnWriteArrayList<String>()

            val failedSave = queue.enqueue { throw IllegalStateException("save failed") }
            val close = queue.enqueue { events += "close" }
            joinAll(failedSave, close)

            assertEquals(listOf("close"), events)
            assertEquals(1, failures.size)
            assertTrue(failures.single() is IllegalStateException)
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun serializesInputSaveAndCloseInSubmissionOrder() = runBlocking {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        try {
            val queue = NativeSessionWorkQueue(scope)
            val events = mutableListOf<String>()

            val input = queue.enqueue {
                events += "input-start"
                delay(20)
                events += "input-end"
            }
            val save = queue.enqueue { events += "save" }
            val close = queue.enqueue { events += "close" }

            joinAll(input, save, close)

            assertEquals(listOf("input-start", "input-end", "save", "close"), events)
        } finally {
            scope.cancel()
        }
    }
}
