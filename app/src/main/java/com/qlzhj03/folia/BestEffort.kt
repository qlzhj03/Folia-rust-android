// Fire-and-forget calls whose failure is deliberately ignored.
package com.qlzhj03.folia

/**
 * Runs [block] and discards any failure, with the same reach as `runCatching` without leaving an unused `Result`.
 * Call it only where the effect is optional and a failure must not disturb the caller.
 */
internal inline fun bestEffort(block: () -> Unit) {
    try {
        block()
    } catch (_: Throwable) {
        // Deliberately ignored: the caller treats this work as best-effort.
    }
}
