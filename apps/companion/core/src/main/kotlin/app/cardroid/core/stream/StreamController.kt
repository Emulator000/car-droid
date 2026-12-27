// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.stream

import app.cardroid.core.ui.Line
import app.cardroid.core.ui.Words
import app.cardroid.core.display.DisplaySpec
import app.cardroid.core.display.EncoderSpec
import app.cardroid.core.display.MainDisplay
import app.cardroid.core.display.PanelAction
import app.cardroid.core.display.needsNewDisplay
import app.cardroid.core.display.panelActions
import app.cardroid.core.display.shouldEncode
import app.cardroid.core.side.ControlCode
import app.cardroid.core.side.Mode
import app.cardroid.core.side.SessionEvent
import app.cardroid.core.side.ShownArea
import app.cardroid.core.side.SideMsg
import app.cardroid.core.side.StreamOffer

/** What the Android side of the app carries out, in order. */
sealed interface Command {
    /**
     * Create the encoder for [encoder] and the car shell (its displays combined into the
     * encoder's input), the shell in the part of the video the car shows ([area], null: all of it).
     */
    data class CreateDisplay(val display: DisplaySpec, val encoder: EncoderSpec, val area: ShownArea? = null) : Command

    /** Release the car display and its encoder. */
    data object ReleaseDisplay : Command

    /** Resume (true) or suspend (false) the encoder; nothing is sent while suspended. */
    data class Encode(val on: Boolean) : Command

    data object RequestKeyframe : Command

    /** A car touch for the car shell, which sends it to the display under it. */
    data class Touch(val touch: SideMsg.Touch) : Command

    /** Inject a key (Back) into the app in front on the car (the shell when none is). */
    data class InjectKey(val keycode: Int, val down: Boolean) : Command

    /** A media button of the car's (its steering wheel) for whatever plays on the phone, as a headset's. */
    data class MediaKey(val keycode: Int, val down: Boolean) : Command

    /** Carry out the phone's wake and panel actions, in order. */
    data class Panel(val actions: List<PanelAction>) : Command

    /** Show the car shell's launcher in the app area (the apps keep running). */
    data object StartLauncher : Command

    /**
     * The choice on the car (full screen, just started): Android Auto or Car Droid, Android Auto
     * by itself after [CHOOSER_TIMEOUT_MS].
     */
    data object ShowChooser : Command

    data class Send(val msg: SideMsg) : Command

    /** Tell the user (the service's notification). */
    /** A notice for the user (a notification, and the phone screen's problem line). */
    data class Notify(val words: Words) : Command

    /** Keep the token the key handed over (automatic pairing). */
    class StoreToken(val token: ByteArray) : Command {
        override fun equals(other: Any?) = other is StoreToken && token.contentEquals(other.token)
        override fun hashCode() = token.contentHashCode()
        override fun toString() = "StoreToken(${token.size} bytes)"
    }

    /** The stored token is stale (the key was reflashed): forget it and pair again. */
    data object ForgetToken : Command
}

private const val BACK = 4

/**
 * Android's media keys, as a car's steering wheel sends them: the headset button, play and pause,
 * stop, next, previous, rewind and fast forward.
 */
private val MEDIA_KEYS = setOf(79, 85, 86, 87, 88, 89, 90, 126, 127)

/** A mirror cut by a drop shorter than this resumes when the key welcomes the app back. */
const val RESUME_WITHIN_MS = 60_000L

/**
 * The car display and its apps wait this long for a key that went away (the car switched off for
 * a moment, the key restarting, a Wi-Fi drop), then end as when the user turns Car Droid off.
 */
const val KEEP_DISPLAY_WITHOUT_KEY_MS = 5 * 60_000L

/**
 * The choice comes again only after this long: a Wi-Fi blip or a helper restart within a car
 * session brings no second one.
 */
const val CHOOSER_GAP_MS = 120_000L

/** With no choice made, Android Auto comes back after this long. */
const val CHOOSER_TIMEOUT_MS = 10_000L

/** Why the car cannot show the phone's apps now: the helper is needed (opening the app starts it). */
val HELPER_NEEDED = Words(Line.HelperNeeded)


/** The buttons of the rail the app draws on the car display. */
enum class CarControl { AndroidAuto, Home, Back }

/**
 * Every decision of the car display service, without Android: the key's session events,
 * the helper's availability, the phone's display state and the user's buttons in, commands out.
 * The car display and its apps outlive the mirror and short Wi-Fi drops, so a film resumes
 * where it was, and end once the key has been away for [KEEP_DISPLAY_WITHOUT_KEY_MS]; the encoder
 * runs only while the car shows the mirror.
 */
class StreamController {
    private var privileged = false
    private var offer: StreamOffer? = null
    private var displayOffer: StreamOffer? = null
    private var mode: Mode? = null
    private var main = MainDisplay.ON
    private var encoding = false
    private var panel = listOf(PanelAction.LetSleep, PanelAction.PanelOn)

    /** During the mirror the phone is in the user's hands (lit, usual timeout) rather than dark. */
    private var phoneInUse = false

    /** The car display has its own power group (a virtual device): the phone is left alone. */
    private var ownGroup = false

    private val displayExists get() = displayOffer != null

    /** When a mirror was cut by a lost link, to resume it on a quick reconnect; null otherwise. */
    private var mirrorLostAtMs: Long? = null

    /** The key welcomed this app and the link is up. */
    private var welcomed = false

    /** When the key's link went, while it stays away; null otherwise. */
    private var keyLostAtMs: Long? = null

    /** Performance mode (opt-in): the car's full frame rate and bitrate. */
    private var performance = false

    /** Turns performance mode on or off; a car display that exists is rebuilt with the new encoder. */
    fun onPerformance(on: Boolean): List<Command> {
        if (on == performance) return emptyList()
        performance = on
        val out = mutableListOf<Command>()
        if (displayExists) {
            release(out)
            build(out)
            sync(out)
        }
        return out
    }

    /** Android Auto's map in the launcher (opt-in): the key keeps Android Auto drawing. */
    private var androidAutoMap = false

    fun onAndroidAutoMap(on: Boolean): List<Command> {
        androidAutoMap = on
        return listOf(Command.Send(SideMsg.Control(if (on) ControlCode.KeepAndroidAuto else ControlCode.ReleaseAndroidAuto)))
    }

    /**
     * The user's choice: Car Droid inside Android Auto even with a Car Droid key in the car. The
     * key path then builds no car display and sends any full screen back to Android Auto (the
     * key's own "Car Droid", a resume, the phone's button): nothing would stream to it.
     */
    private var insideAndroidAuto = false

    /** The key welcomed the app: its first status decides whether the car offers the choice. */
    private var chooserDue = false

    /** When the car last offered the choice. */
    private var chooserAtMs: Long? = null

    /** The car shell inside Android Auto lives: one car shell per process, so no display here. */
    private var autoShell = false

    fun onInsideAndroidAuto(on: Boolean): List<Command> {
        if (on == insideAndroidAuto) return emptyList()
        insideAndroidAuto = on
        val out = mutableListOf<Command>()
        if (on) {
            mirrorLostAtMs = null
            if (mode == Mode.Mirror) out += Command.Send(SideMsg.Control(ControlCode.StopMirror))
            if (displayExists) release(out)
        } else {
            build(out)
        }
        sync(out)
        return out
    }

    /**
     * The car shell inside Android Auto claims the one car shell of the process, or ends. A
     * display the key path kept for a key that left (for a quick return) goes to it: otherwise the
     * car app waits on it ("Starting…") when the key is unplugged and the phone is on a cable.
     * Once it ends, the key path's display may come again.
     */
    fun onAutoShell(live: Boolean): List<Command> {
        autoShell = live
        val out = mutableListOf<Command>()
        if (live) {
            mirrorLostAtMs = null
            if (mode == Mode.Mirror) out += Command.Send(SideMsg.Control(ControlCode.StopMirror))
            if (displayExists) release(out)
        } else {
            build(out)
        }
        sync(out)
        return out
    }

    /** The app restarted (an update) while the mirror ran a moment ago: resume it when welcomed. */
    fun resumeMirrorOnWelcome(nowMs: Long) {
        mirrorLostAtMs = nowMs
    }

    /** Whether the car shows the phone apps now (the app remembers it across restarts). */
    val mirroring: Boolean get() = mode == Mode.Mirror

    /** [nowMs]: a monotonic clock, for resuming a mirror cut by a short drop. */
    fun onSession(event: SessionEvent, nowMs: Long = 0): List<Command> {
        val out = mutableListOf<Command>()
        when (event) {
            is SessionEvent.Welcomed -> {
                if (androidAutoMap) out += Command.Send(SideMsg.Control(ControlCode.KeepAndroidAuto))
                welcomed = true
                keyLostAtMs = null
                chooserDue = true
                // A short drop (an update, the helper restarting, a Wi-Fi blip) sent the car
                // back to Android Auto: the phone apps come back as they were, once the helper
                // runs.
                resumeIfDue(nowMs, out)
                offer = event.offer
                val current = displayOffer
                if (current != null && needsNewDisplay(current, event.offer)) release(out)
                build(out)
            }
            is SessionEvent.StatusIn -> {
                // A phone in the user's hands when the mirror starts stays theirs.
                if (event.status.mode == Mode.Mirror && mode != Mode.Mirror) phoneInUse = main == MainDisplay.ON
                // Android Auto's map in the launcher: the keep is asked again whenever the mirror
                // starts. After a key restart the welcome's keep came before the key could act on
                // it (its car link still coming up), and Android Auto stopped drawing for good.
                if (event.status.mode == Mode.Mirror && mode != Mode.Mirror && androidAutoMap) {
                    out += Command.Send(SideMsg.Control(ControlCode.KeepAndroidAuto))
                }
                mode = event.status.mode
                // Nothing would stream to the key's full screen: inside Android Auto by choice or
                // by the shell living there, or with the helper down (the key would then give the
                // car no picture at all). Back to Android Auto at once.
                if (mode == Mode.Mirror && (insideAndroidAuto || autoShell || !privileged)) {
                    out += Command.Send(SideMsg.Control(ControlCode.StopMirror))
                    if (!privileged && !insideAndroidAuto && !autoShell) out += Command.Notify(HELPER_NEEDED)
                }
                offerChoice(event.status, nowMs, out)
            }
            is SessionEvent.ControlIn -> if (event.code == ControlCode.RequestKeyframe && encoding) out += Command.RequestKeyframe
            is SessionEvent.TouchIn -> if (mirroring()) out += Command.Touch(inShell(event.touch))
            // During the mirror the key hands the app every key of the car's: Back goes to the app
            // in front, the steering wheel's media buttons to the phone's player.
            is SessionEvent.KeyIn -> if (mirroring()) {
                when (event.key.keycode) {
                    BACK -> out += Command.InjectKey(BACK, event.key.down)
                    in MEDIA_KEYS -> out += Command.MediaKey(event.key.keycode, event.key.down)
                }
            }
            is SessionEvent.PairedWith -> out += Command.StoreToken(event.token)
            // For the debug page, which the service hands them to.
            is SessionEvent.KeyLogIn -> {}
            is SessionEvent.Rejected -> {
                if (event.reason == "bad token") out += Command.ForgetToken
                out += Command.Notify(Words(Line.KeyRefusedBecause, event.reason))
            }
            SessionEvent.Lost -> {
                if (mode == Mode.Mirror) mirrorLostAtMs = nowMs
                if (welcomed) keyLostAtMs = nowMs
                mode = null
                welcomed = false
            }
        }
        sync(out)
        return out
    }

    /**
     * The service's clock, [nowMs] the same as [onSession]'s: a car display kept for a key that
     * stayed away [KEEP_DISPLAY_WITHOUT_KEY_MS] ends with its apps, and only that key's next
     * welcome builds one again. Kept, it held a display group awake (the phone never dozed), and
     * apps moved to the car stayed on displays nobody sees.
     */
    fun onTick(nowMs: Long): List<Command> {
        val lostAt = keyLostAtMs ?: return emptyList()
        if (nowMs - lostAt < KEEP_DISPLAY_WITHOUT_KEY_MS) return emptyList()
        keyLostAtMs = null
        offer = null
        val out = mutableListOf<Command>()
        if (displayExists) release(out)
        sync(out)
        return out
    }

    /** [nowMs]: the same clock as [onSession]'s, for a resume that waited for the helper. */
    fun onPrivileged(available: Boolean, nowMs: Long = 0): List<Command> {
        privileged = available
        val out = mutableListOf<Command>()
        if (available) {
            resumeIfDue(nowMs, out)
            build(out)
            sync(out)
        } else {
            if (displayExists) release(out)
            mode = null
            sync(out)
            out += Command.Send(SideMsg.Bye)
            out += Command.Notify(Words(Line.HelperStopped))
        }
        return out
    }

    /**
     * The phone's own display changed. During the mirror each time the phone goes to sleep (its
     * power button, or its usual timeout while in use) it is woken again, switching between
     * "in the user's hands" (lit, the phone's usual timeout) and "dark" (the car keeps its
     * touches): nobody is ever locked out of their phone.
     */
    fun onMainDisplay(state: MainDisplay): List<Command> {
        main = state
        val out = mutableListOf<Command>()
        if (ownGroup) return out
        if (mode == Mode.Mirror && displayExists && state != MainDisplay.ON) {
            phoneInUse = !phoneInUse
            val actions = if (phoneInUse) {
                listOf(PanelAction.WakeUp, PanelAction.LetSleep, PanelAction.PanelOn)
            } else {
                listOf(PanelAction.WakeUp, PanelAction.KeepAwake, PanelAction.PanelOff)
            }
            out += Command.Panel(actions)
            panel = actions - PanelAction.WakeUp
            return out
        }
        sync(out)
        return out
    }

    /**
     * Where Android put the car display: in a power group of its own (a virtual device, as
     * Android Auto's display is) the phone can lock and sleep while the car keeps its display,
     * so the phone is never kept awake or darkened.
     */
    fun onDisplayGroup(own: Boolean): List<Command> {
        ownGroup = own
        return mutableListOf<Command>().also { sync(it) }
    }

    fun onUserStart(): List<Command> = when {
        insideAndroidAuto -> emptyList()
        !privileged -> listOf(Command.Notify(HELPER_NEEDED))
        else -> listOf(Command.Send(SideMsg.Control(ControlCode.StartMirror)))
    }

    /**
     * A mirror cut a moment ago comes back, once, when the key has welcomed the app and the
     * helper runs (without it nothing would stream); one cut too long ago is forgotten.
     */
    private fun resumeIfDue(nowMs: Long, out: MutableList<Command>) {
        val lostAt = mirrorLostAtMs ?: return
        if (nowMs - lostAt >= RESUME_WITHIN_MS || insideAndroidAuto || autoShell) {
            mirrorLostAtMs = null
            return
        }
        if (!welcomed || !privileged) return
        mirrorLostAtMs = null
        out += Command.Send(SideMsg.Control(ControlCode.StartMirror))
    }

    fun onUserStop(): List<Command> = listOf(Command.Send(SideMsg.Control(ControlCode.StopMirror)))

    /**
     * The key's first status after it welcomed the app: on a parked car showing Android Auto, the
     * car offers the choice (full screen with the two tiles), once per car session.
     */
    private fun offerChoice(status: SideMsg.Status, nowMs: Long, out: MutableList<Command>) {
        if (!chooserDue) return
        chooserDue = false
        val recent = chooserAtMs?.let { nowMs - it < CHOOSER_GAP_MS } ?: false
        if (status.mode != Mode.Normal || !status.mirrorAllowed || !privileged || insideAndroidAuto || autoShell || recent) return
        chooserAtMs = nowMs
        out += Command.Send(SideMsg.Control(ControlCode.StartMirror))
        out += Command.ShowChooser
    }

    /**
     * A button of the car shell's sidebar: back to Android Auto (the key switches), the
     * launcher, or Back in the app in front.
     */
    fun onCarControl(control: CarControl): List<Command> = when (control) {
        CarControl.AndroidAuto -> onUserStop()
        CarControl.Home -> if (displayExists) listOf(Command.StartLauncher) else emptyList()
        CarControl.Back -> if (displayExists) press(BACK) else emptyList()
    }

    private fun press(keycode: Int) = listOf(Command.InjectKey(keycode, true), Command.InjectKey(keycode, false))

    /** The service ends (the user stopped it, or the phone left the key's Wi-Fi). */
    fun onStopService(): List<Command> {
        val out = mutableListOf<Command>()
        if (displayExists) release(out)
        mode = null
        sync(out)
        out += Command.Send(SideMsg.Bye)
        return out
    }

    private fun mirroring() = displayExists && mode == Mode.Mirror

    /** A car touch, in the video's pixels, in the shell's: moved by the part the car shows. */
    private fun inShell(t: SideMsg.Touch): SideMsg.Touch {
        val a = displayOffer?.area ?: return t
        return t.copy(
            pointers = t.pointers.map {
                it.copy(x = (it.x - a.left).coerceIn(0, a.width - 1), y = (it.y - a.top).coerceIn(0, a.height - 1))
            },
        )
    }

    private fun build(out: MutableList<Command>) {
        val o = offer ?: return
        if (!privileged || displayExists || insideAndroidAuto || autoShell) return
        out += Command.CreateDisplay(DisplaySpec.from(o), EncoderSpec.from(o, performance), o.area)
        out += Command.StartLauncher
        displayOffer = o
        encoding = false
    }

    private fun release(out: MutableList<Command>) {
        out += Command.ReleaseDisplay
        displayOffer = null
        encoding = false
    }

    private fun sync(out: MutableList<Command>) {
        val encode = displayExists && shouldEncode(mode)
        if (encode != encoding) {
            encoding = encode
            out += Command.Encode(encode)
            if (encode) out += Command.RequestKeyframe
        }
        if (mode != Mode.Mirror) phoneInUse = false
        val actions = if (ownGroup) {
            listOf(PanelAction.LetSleep, PanelAction.PanelOn)
        } else if (mode == Mode.Mirror && displayExists && phoneInUse) {
            listOf(PanelAction.LetSleep, PanelAction.PanelOn)
        } else {
            panelActions(mode, main, displayExists)
        }
        // Our own wake-up is not a state to come back to: compare without it.
        val settled = actions - PanelAction.WakeUp
        if (settled != panel) {
            panel = settled
            out += Command.Panel(actions)
        }
    }
}
