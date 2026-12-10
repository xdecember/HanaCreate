package io.github.artcraftandroid.procraft.canvas

import android.app.ActivityManager
import android.app.Application
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

internal object StartupPreloader {
    private const val IDLE_DELAY_MS = 5_000L
    private val scheduled = AtomicBoolean(false)
    private val dispatcher = Executors.newSingleThreadExecutor { task ->
        Thread({
            android.os.Process.setThreadPriority(android.os.Process.THREAD_PRIORITY_LOWEST)
            task.run()
        }, "hanacreate-preload").apply {
            priority = Thread.MIN_PRIORITY
            isDaemon = true
        }
    }.let { it.asCoroutineDispatcher() }

    fun schedule(
        scope: CoroutineScope,
        application: Application,
        canContinue: () -> Boolean,
        prepareGpu: () -> Unit,
        prepareBrushes: () -> Unit,
    ) {
        if (!scheduled.compareAndSet(false, true)) return
        scope.launch {
            var completed = false
            try {
                delay(IDLE_DELAY_MS)
                if (!canContinue()) return@launch
                withContext(Dispatchers.IO) io@ {
                    val memory = ActivityManager.MemoryInfo()
                    application.getSystemService(ActivityManager::class.java).getMemoryInfo(memory)
                    if (!io.github.artcraftandroid.procraft.core.startupPreloadMemoryAdmitted(memory.availMem.toULong(), memory.threshold.toULong())) return@io
                    withContext(dispatcher) preload@ {
                        currentCoroutineContext().ensureActive()
                        if (!canContinue()) return@preload
                        prepareGpu()
                        currentCoroutineContext().ensureActive()
                        if (!canContinue()) return@preload
                        val current = ActivityManager.MemoryInfo()
                        application.getSystemService(ActivityManager::class.java).getMemoryInfo(current)
                        if (!io.github.artcraftandroid.procraft.core.startupPreloadMemoryAdmitted(current.availMem.toULong(), current.threshold.toULong())) return@preload
                        prepareBrushes()
                        completed = true
                    }
                }
            } finally {
                if (!completed) scheduled.set(false)
            }
        }
    }
}
