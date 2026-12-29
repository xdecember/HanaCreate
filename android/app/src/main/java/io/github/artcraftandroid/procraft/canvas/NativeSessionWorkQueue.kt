package io.github.artcraftandroid.procraft.canvas

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/** A single-writer queue for native session input, saves, and teardown. */
internal class NativeSessionWorkQueue(private val scope: CoroutineScope) {
    private var tail: Job? = null

    @Synchronized
    fun enqueue(operation: suspend () -> Unit): Job {
        val previous = tail
        val next = scope.launch {
            previous?.join()
            operation()
        }
        tail = next
        return next
    }

}


/** Tracks queued/running teardown independently for each artwork directory. */
internal class NativeSessionTeardownRegistry {
    private val closing = java.util.concurrent.ConcurrentHashMap<String, java.util.concurrent.atomic.AtomicInteger>()

    fun begin(directory: String) {
        closing.compute(directory) { _, count ->
            (count ?: java.util.concurrent.atomic.AtomicInteger()).also { it.incrementAndGet() }
        }
    }

    fun end(directory: String) {
        closing.computeIfPresent(directory) { _, count ->
            if (count.decrementAndGet() == 0) null else count
        }
    }

    fun isClosing(directory: String): Boolean = (closing[directory]?.get() ?: 0) > 0
}
