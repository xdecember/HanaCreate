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

    @Synchronized
    fun tail(): Job? = tail
}
