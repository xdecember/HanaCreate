package io.github.artcraftandroid.procraft.canvas

import org.junit.Assert.assertEquals
import org.junit.Test

class ModelsLeftTest {
    /** The import as it goes: each model that opens is closed for the next, which starts again with what is left. */
    private fun opened(files: List<String>): List<Pair<String, List<String>>> {
        val opened = mutableListOf<Pair<String, List<String>>>()
        var coming = files
        while (true) {
            val models = coming.indices.filter { coming[it].endsWith(".obj") }
            val first = models.firstOrNull() ?: return opened
            opened += coming[first] to coming.filterNot { it.endsWith(".obj") }
            assertEquals("each model comes in once: $opened", opened.map { it.first }.distinct(), opened.map { it.first })
            if (models.size == 1) return opened
            coming = modelsLeft(coming, models, 1)
        }
    }

    @Test
    fun every_model_comes_in_once_with_the_files_picked_along() {
        val along = listOf("wood.mtl", "bark.png")
        assertEquals(
            listOf("a.obj" to along, "b.obj" to along, "c.obj" to along),
            opened(listOf("a.obj", "wood.mtl", "b.obj", "bark.png", "c.obj")),
        )
    }

    @Test
    fun models_done_go_and_the_rest_stay_in_order() {
        assertEquals(listOf("m", "c"), modelsLeft(listOf("a", "m", "b", "c"), listOf(0, 2, 3), 2))
        assertEquals(listOf("a", "b"), modelsLeft(listOf("a", "b"), listOf(0, 1), 0))
    }
}
