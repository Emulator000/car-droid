// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core

import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

class VectorsTest {
    @Test
    fun vectors_file_is_on_the_classpath() {
        val text = Vectors.text()
        assertTrue(text.lines().any { it.startsWith("hello ") })
    }
}
