// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core

/**
 * The side-channel vectors the agent's own encoder wrote (`side-vectors.txt`, regenerated with
 * `cargo run -p cardroid-keyagent --example side_vectors`).
 */
object Vectors {
    fun text(): String =
        requireNotNull(Vectors::class.java.getResource("/side-vectors.txt")) { "side-vectors.txt missing" }
            .readText()

    /** Every vector by name, as bytes. */
    val all: Map<String, ByteArray> by lazy {
        text().lines().filter { it.isNotBlank() }.associate { line ->
            val (name, hex) = line.split(' ', limit = 2)
            name to hex.chunked(2).map { it.toInt(16).toByte() }.toByteArray()
        }
    }

    operator fun get(name: String): ByteArray = requireNotNull(all[name]) { "no vector $name" }
}
