package io.github.artcraftandroid.procraft.canvas

/**
 * What is still to come in of [files] once the first [done] of the models among them (at [models])
 * have: the other models, and the files picked with them (material files, images), which each
 * may need. All of them again, the first model came in for ever.
 */
internal fun <T> modelsLeft(files: List<T>, models: List<Int>, done: Int): List<T> {
    val gone = models.take(done).toSet()
    return files.filterIndexed { i, _ -> i !in gone }
}
