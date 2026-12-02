// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.stream

import app.cardroid.core.ui.Status
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update

/** The car display's status ([Status], core), kept current by the service and the screen. */
object CarStatusBoard {
    private val flow = MutableStateFlow(Status())
    val state: StateFlow<Status> = flow

    fun update(change: (Status) -> Status) = flow.update(change)
}
