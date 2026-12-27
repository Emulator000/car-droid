// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.side

/** Ping period once authenticated: the key answers every ping, so silence means it is gone. */
const val PING_EVERY_MS = 1_000L

/** Nothing from the key for this long: the connection is lost (the agent's own limit). */
const val SILENCE_LIMIT_MS = 5_000L

/** A key that has not welcomed the app this long after it connected is left and retried. */
const val WELCOME_LIMIT_MS = 10_000L

/**
 * A `Welcome` waits this long for the key's [SideMsg.VideoArea]: a key that does not answer
 * [SideMsg.AreaRequest] (an older one) has the car show the whole video.
 */
const val AREA_WAIT_MS = 400L

/** What the session tells the app. */
sealed interface SessionEvent {
    data class Welcomed(val offer: StreamOffer) : SessionEvent
    data class Rejected(val reason: String) : SessionEvent
    data class TouchIn(val touch: SideMsg.Touch) : SessionEvent
    data class KeyIn(val key: SideMsg.Key) : SessionEvent
    data class StatusIn(val status: SideMsg.Status) : SessionEvent
    data class ControlIn(val code: ControlCode) : SessionEvent

    /** Lines of the key's log, while the debug page asks for them ([ControlCode.KeyLogOn]). */
    data class KeyLogIn(val text: String) : SessionEvent

    /** The key gave its token (automatic pairing on its Wi-Fi): store it for next time. */
    class PairedWith(val token: ByteArray) : SessionEvent {
        override fun equals(other: Any?) = other is PairedWith && token.contentEquals(other.token)
        override fun hashCode() = token.contentHashCode()
        override fun toString() = "PairedWith(${token.size}-byte token)"
    }

    /** The key said goodbye or went silent; reconnect after [backoffMs]. */
    data object Lost : SessionEvent
}

/**
 * The companion's side of side channel v1, without I/O: the app feeds it the key's messages
 * and the time, and writes what it returns. Hello, the HMAC answer to the challenge, the
 * offer, then the car's input and the key's status and controls; a ping every second once
 * authenticated. Without a [token] it asks the key for one (`PairRequest`), which a key with
 * `auto_pair` hands to a phone on its own Wi-Fi. With its answer it asks which part of the video
 * the car shows (`AreaRequest`): each offer waits for the key's `VideoArea`, at most
 * [AREA_WAIT_MS], and what the key sends meanwhile follows it in its order.
 */
class SideSession(private var token: ByteArray?, private val clientName: String) {
    data class Output(val send: List<SideMsg> = emptyList(), val events: List<SessionEvent> = emptyList())

    private enum class State { Idle, AwaitChallenge, AwaitPaired, AwaitWelcome, Ready, Closed }

    private var state = State.Idle
    private var lastHeardMs = 0L
    private var startedMs = 0L
    private var lastPingMs = 0L
    private var pings = 0L
    private var nonce = ByteArray(0)

    /** An offer waiting for the key's [SideMsg.VideoArea], since [heldAtMs]; what came meanwhile. */
    private var held: StreamOffer? = null
    private var heldAtMs = 0L
    private val heldEvents = mutableListOf<SessionEvent>()

    fun start(nowMs: Long): List<SideMsg> {
        state = State.AwaitChallenge
        lastHeardMs = nowMs
        startedMs = nowMs
        return listOf(SideMsg.Hello(SIDE_VERSION, clientName))
    }

    fun onMessage(msg: SideMsg, nowMs: Long): Output {
        if (state == State.Idle || state == State.Closed) return Output()
        lastHeardMs = nowMs
        if (msg is SideMsg.Reject) return close(SessionEvent.Rejected(msg.reason))
        if (msg is SideMsg.Bye) return close(SessionEvent.Lost)
        if (msg is SideMsg.Pong) return Output()
        if (msg is SideMsg.Ping) return Output(send = listOf(SideMsg.Pong(msg.n)))
        return when (state) {
            State.AwaitChallenge -> when (msg) {
                is SideMsg.Challenge -> {
                    lastPingMs = nowMs
                    nonce = msg.nonce
                    val t = token
                    if (t == null) {
                        state = State.AwaitPaired
                        Output(send = listOf(SideMsg.PairRequest))
                    } else {
                        state = State.AwaitWelcome
                        Output(send = listOf(SideMsg.Auth(authMac(t, msg.nonce)), SideMsg.AreaRequest))
                    }
                }
                else -> close(SessionEvent.Rejected("unexpected ${msg::class.simpleName} before the challenge"))
            }
            State.AwaitPaired -> when (msg) {
                is SideMsg.Paired -> {
                    token = msg.token
                    state = State.AwaitWelcome
                    Output(
                        send = listOf(SideMsg.Auth(authMac(msg.token, nonce)), SideMsg.AreaRequest),
                        events = listOf(SessionEvent.PairedWith(msg.token)),
                    )
                }
                else -> close(SessionEvent.Rejected("unexpected ${msg::class.simpleName} while pairing"))
            }
            State.AwaitWelcome -> when (msg) {
                is SideMsg.Welcome -> {
                    state = State.Ready
                    hold(msg.offer, nowMs)
                }
                else -> close(SessionEvent.Rejected("unexpected ${msg::class.simpleName} before the offer"))
            }
            else -> when (msg) {
                // The car changed (another size): the app rebuilds its display.
                is SideMsg.Welcome -> hold(msg.offer, nowMs)
                is SideMsg.VideoArea -> held?.let { release(it.copy(area = ShownArea(msg.left, msg.top, msg.right, msg.bottom))) } ?: Output()
                is SideMsg.Touch -> event(SessionEvent.TouchIn(msg))
                is SideMsg.Key -> event(SessionEvent.KeyIn(msg))
                is SideMsg.Status -> event(SessionEvent.StatusIn(msg))
                is SideMsg.Control -> event(SessionEvent.ControlIn(msg.code))
                is SideMsg.KeyLog -> event(SessionEvent.KeyLogIn(msg.text))
                // Messages only a companion sends are ignored.
                else -> Output()
            }
        }
    }

    /** An offer: told once the key says which part of the video the car shows, or soon without. */
    private fun hold(offer: StreamOffer, nowMs: Long): Output {
        val before = held?.let { release(it).events }.orEmpty()
        held = offer
        heldAtMs = nowMs
        return Output(events = before)
    }

    /** The offer told, then what waited behind it. */
    private fun release(offer: StreamOffer): Output {
        val events = listOf(SessionEvent.Welcomed(offer)) + heldEvents
        held = null
        heldEvents.clear()
        return Output(events = events)
    }

    /** [e] now, or behind an offer still waiting. */
    private fun event(e: SessionEvent): Output {
        if (held == null) return Output(events = listOf(e))
        heldEvents += e
        return Output()
    }

    fun onTick(nowMs: Long): Output {
        if (state == State.Idle || state == State.Closed) return Output()
        if (nowMs - lastHeardMs >= SILENCE_LIMIT_MS) return close(SessionEvent.Lost)
        held?.takeIf { nowMs - heldAtMs >= AREA_WAIT_MS }?.let { return release(it) }
        if (state != State.Ready && nowMs - startedMs >= WELCOME_LIMIT_MS) return close(SessionEvent.Lost)
        if (state != State.AwaitChallenge && nowMs - lastPingMs >= PING_EVERY_MS) {
            lastPingMs = nowMs
            return Output(send = listOf(SideMsg.Ping(++pings)))
        }
        return Output()
    }

    /** Ends the session; send what it returns, then close the connection. */
    fun stop(): List<SideMsg> {
        val wasOpen = state != State.Idle && state != State.Closed
        state = State.Closed
        return if (wasOpen) listOf(SideMsg.Bye) else emptyList()
    }

    private fun close(event: SessionEvent): Output {
        state = State.Closed
        held = null
        heldEvents.clear()
        return Output(events = listOf(event))
    }
}
