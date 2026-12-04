// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.shell

import app.cardroid.debug.AppLog
import android.graphics.SurfaceTexture
import android.opengl.EGL14
import android.opengl.EGLConfig
import android.opengl.EGLContext
import android.opengl.EGLDisplay
import android.opengl.EGLExt
import android.opengl.EGLSurface
import android.opengl.GLES11Ext
import android.opengl.GLES20
import android.os.Handler
import android.os.HandlerThread
import android.os.SystemClock
import android.view.Surface
import app.cardroid.core.shell.Box
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.FutureTask

/** One thing the compositor draws: a display's picture in [box], or a plain rounded shape. */
sealed interface Draw {
    val box: Box
    val radius: Float

    /** [crop]: the part of the picture shown (left, top, right, bottom in 0..1); all of it if null. */
    data class Picture(val source: Int, override val box: Box, override val radius: Float, val crop: List<Float>? = null) : Draw

    /** [argb] with straight alpha. */
    data class Shape(val argb: Long, override val box: Box, override val radius: Float) : Draw
}

/**
 * Draws the car shell's displays into an output surface with OpenGL ES (the key's encoder, or the
 * map surface Android Auto gives Car Droid as a navigation app): each display renders into a
 * texture of its own (a [SurfaceTexture]), and every frame draws them where the layout puts them,
 * with rounded corners, at most [maxFps] times a second, stamped with the monotonic clock the
 * encoder moves to the boot clock. The layout's coordinates are the [content] box's: it sits at
 * that place of an output [outW]x[outH], the rest cleared to the background. The output can
 * change ([setOutput]) or go (null): the displays keep running, their pictures consumed and not
 * drawn, so the apps outlive Android Auto hiding Car Droid. Everything runs on its own thread.
 */
class Compositor(
    output: Surface?,
    private var outW: Int,
    private var outH: Int,
    private var content: Box,
    private val maxFps: Int,
) {
    /** The key's encoder: an output exactly the layout's size. */
    constructor(output: Surface, width: Int, height: Int, maxFps: Int) :
        this(output, width, height, Box(0, 0, width, height), maxFps)

    private class Source(val tex: Int, val texture: SurfaceTexture, val surface: Surface) {
        var ready = false
        var fresh = false
    }

    private val thread = HandlerThread("cardroid-compositor").apply { start() }
    private val handler = Handler(thread.looper)
    private val sources = HashMap<Int, Source>()
    private var plan: List<Draw> = emptyList()
    private var running = false
    private var scheduled = false
    private var lastMs = 0L

    private lateinit var eglDisplay: EGLDisplay
    private lateinit var eglContext: EGLContext
    private lateinit var eglConfig: EGLConfig
    private lateinit var eglSurface: EGLSurface
    /** The output is a window (else a 1x1 pbuffer that keeps the context current). */
    private var drawing = false
    private var program = 0
    private val texMatrix = FloatArray(16)
    private val quad: java.nio.FloatBuffer = ByteBuffer.allocateDirect(8 * 4).order(ByteOrder.nativeOrder()).asFloatBuffer()
        .apply { put(floatArrayOf(0f, 0f, 1f, 0f, 0f, 1f, 1f, 1f)).position(0) }

    init {
        onThread { setUp(output) }
        // One frame at once, so the encoder emits its configuration before the mirror starts.
        onThread { drawFrame() }
    }

    /** A texture [w]x[h] for display [id] to draw into; its surface goes to the display. */
    fun newSource(id: Int, w: Int, h: Int): Surface = onThread {
        val ids = IntArray(1)
        GLES20.glGenTextures(1, ids, 0)
        GLES20.glBindTexture(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, ids[0])
        GLES20.glTexParameteri(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, GLES20.GL_TEXTURE_MIN_FILTER, GLES20.GL_LINEAR)
        GLES20.glTexParameteri(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, GLES20.GL_TEXTURE_MAG_FILTER, GLES20.GL_LINEAR)
        GLES20.glTexParameteri(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, GLES20.GL_TEXTURE_WRAP_S, GLES20.GL_CLAMP_TO_EDGE)
        GLES20.glTexParameteri(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, GLES20.GL_TEXTURE_WRAP_T, GLES20.GL_CLAMP_TO_EDGE)
        val texture = SurfaceTexture(ids[0]).apply { setDefaultBufferSize(w, h) }
        val source = Source(ids[0], texture, Surface(texture))
        texture.setOnFrameAvailableListener({
            if (plan.any { it is Draw.Picture && it.source == id }) {
                source.fresh = true
                schedule()
            } else {
                // A display kept on off screen (an app playing): its frame is taken, nothing is
                // drawn or sent to the car for it. Taken, it is there to draw later (a picture
                // drawn once, as the split's arrows, before it is on show).
                runCatching { texture.updateTexImage() }.onSuccess { source.ready = true }
            }
        }, handler)
        sources[id] = source
        source.surface
    }

    fun resizeSource(id: Int, w: Int, h: Int) = onThread { sources[id]?.texture?.setDefaultBufferSize(w, h); Unit }

    fun releaseSource(id: Int) = onThread {
        sources.remove(id)?.let {
            it.surface.release()
            it.texture.release()
            GLES20.glDeleteTextures(1, intArrayOf(it.tex), 0)
        }
        Unit
    }

    /** Draws into [surface] ([w]x[h]) from now on, or nowhere (null); the layout at [content] when given. */
    fun setOutput(surface: Surface?, w: Int, h: Int, content: Box? = null) = onThread {
        EGL14.eglMakeCurrent(eglDisplay, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_CONTEXT)
        EGL14.eglDestroySurface(eglDisplay, eglSurface)
        outW = w
        outH = h
        if (content != null) this.content = content
        makeSurface(surface)
        schedule()
    }

    /** What to draw from now on, bottom first. */
    fun show(draws: List<Draw>) = handler.post {
        plan = draws
        schedule()
    }

    /** Draw (the car shows the mirror) or stay idle. */
    fun run(on: Boolean) = handler.post {
        running = on
        if (on) schedule()
    }

    fun release() {
        onThread {
            for (s in sources.values) {
                s.surface.release()
                s.texture.release()
            }
            sources.clear()
            EGL14.eglMakeCurrent(eglDisplay, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_CONTEXT)
            EGL14.eglDestroySurface(eglDisplay, eglSurface)
            EGL14.eglDestroyContext(eglDisplay, eglContext)
            EGL14.eglTerminate(eglDisplay)
        }
        thread.quitSafely()
    }

    private fun schedule() {
        if (!running || scheduled) return
        scheduled = true
        val wait = (lastMs + 1000 / maxFps - SystemClock.uptimeMillis()).coerceAtLeast(0)
        handler.postDelayed({
            scheduled = false
            if (running) drawFrame()
        }, wait)
    }

    private fun drawFrame() {
        lastMs = SystemClock.uptimeMillis()
        for (s in sources.values) if (s.fresh) {
            s.fresh = false
            runCatching { s.texture.updateTexImage() }.onSuccess { s.ready = true }
        }
        if (!drawing) return
        GLES20.glViewport(0, 0, outW, outH)
        GLES20.glClearColor(BACKGROUND[0], BACKGROUND[1], BACKGROUND[2], 1f)
        GLES20.glClear(GLES20.GL_COLOR_BUFFER_BIT)
        GLES20.glUseProgram(program)
        for (d in plan) when (d) {
            is Draw.Picture -> {
                val s = sources[d.source]?.takeIf { it.ready } ?: continue
                s.texture.getTransformMatrix(texMatrix)
                GLES20.glActiveTexture(GLES20.GL_TEXTURE0)
                GLES20.glBindTexture(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, s.tex)
                quad(d.box, d.radius, solid = false, argb = 0, crop = d.crop)
            }
            is Draw.Shape -> quad(d.box, d.radius, solid = true, argb = d.argb, crop = null)
        }
        EGLExt.eglPresentationTimeANDROID(eglDisplay, eglSurface, System.nanoTime())
        EGL14.eglSwapBuffers(eglDisplay, eglSurface)
    }

    private fun quad(box: Box, radius: Float, solid: Boolean, argb: Long, crop: List<Float>?) {
        val c = crop ?: FULL
        GLES20.glUniform4f(loc("uCrop"), c[0], c[1], c[2], c[3])
        GLES20.glUniform4f(
            loc("uBox"),
            (content.left + box.left).toFloat(), (content.top + box.top).toFloat(), box.width.toFloat(), box.height.toFloat(),
        )
        GLES20.glUniform2f(loc("uScreen"), outW.toFloat(), outH.toFloat())
        GLES20.glUniform1f(loc("uRadius"), radius)
        GLES20.glUniform1f(loc("uSolid"), if (solid) 1f else 0f)
        GLES20.glUniform4f(
            loc("uColor"),
            ((argb shr 16) and 0xff) / 255f, ((argb shr 8) and 0xff) / 255f, (argb and 0xff) / 255f, ((argb shr 24) and 0xff) / 255f,
        )
        GLES20.glUniformMatrix4fv(loc("uTex"), 1, false, texMatrix, 0)
        GLES20.glUniform1i(loc("uSampler"), 0)
        val pos = GLES20.glGetAttribLocation(program, "aPos")
        GLES20.glEnableVertexAttribArray(pos)
        GLES20.glVertexAttribPointer(pos, 2, GLES20.GL_FLOAT, false, 0, quad)
        GLES20.glDrawArrays(GLES20.GL_TRIANGLE_STRIP, 0, 4)
    }

    private val locations = HashMap<String, Int>()

    private fun loc(name: String) = locations.getOrPut(name) { GLES20.glGetUniformLocation(program, name) }

    private fun setUp(output: Surface?) {
        eglDisplay = EGL14.eglGetDisplay(EGL14.EGL_DEFAULT_DISPLAY)
        val version = IntArray(2)
        check(EGL14.eglInitialize(eglDisplay, version, 0, version, 1)) { "eglInitialize" }
        val configs = arrayOfNulls<EGLConfig>(1)
        val count = IntArray(1)
        val attributes = intArrayOf(
            EGL14.EGL_RED_SIZE, 8, EGL14.EGL_GREEN_SIZE, 8, EGL14.EGL_BLUE_SIZE, 8, EGL14.EGL_ALPHA_SIZE, 8,
            EGL14.EGL_RENDERABLE_TYPE, EGL14.EGL_OPENGL_ES2_BIT, EGL_RECORDABLE_ANDROID, 1,
            EGL14.EGL_SURFACE_TYPE, EGL14.EGL_WINDOW_BIT or EGL14.EGL_PBUFFER_BIT, EGL14.EGL_NONE,
        )
        check(EGL14.eglChooseConfig(eglDisplay, attributes, 0, configs, 0, 1, count, 0) && count[0] > 0) { "eglChooseConfig" }
        eglConfig = configs[0]!!
        eglContext = EGL14.eglCreateContext(eglDisplay, eglConfig, EGL14.EGL_NO_CONTEXT, intArrayOf(EGL14.EGL_CONTEXT_CLIENT_VERSION, 2, EGL14.EGL_NONE), 0)
        makeSurface(output)
        program = link(VERTEX, FRAGMENT)
        GLES20.glEnable(GLES20.GL_BLEND)
        GLES20.glBlendFunc(GLES20.GL_SRC_ALPHA, GLES20.GL_ONE_MINUS_SRC_ALPHA)
        android.opengl.Matrix.setIdentityM(texMatrix, 0)
    }

    /**
     * The output refused the compositor: a surface another producer still holds (Android Auto's,
     * after a Car Droid process ended while drawing into it: "already connected"). Nothing is
     * drawn until another output comes.
     */
    @Volatile var outputRefused = false
        private set

    /** A window surface on [output], or a 1x1 pbuffer when there is none or it refuses; made current. */
    private fun makeSurface(output: Surface?) {
        val window = output?.let { EGL14.eglCreateWindowSurface(eglDisplay, eglConfig, it, intArrayOf(EGL14.EGL_NONE), 0) }
            ?.takeIf { it != EGL14.EGL_NO_SURFACE }
        outputRefused = output != null && window == null
        if (outputRefused) AppLog.w(TAG, "the output refused the compositor (held by another producer?)")
        drawing = window != null
        eglSurface = window
            ?: EGL14.eglCreatePbufferSurface(eglDisplay, eglConfig, intArrayOf(EGL14.EGL_WIDTH, 1, EGL14.EGL_HEIGHT, 1, EGL14.EGL_NONE), 0)
        check(EGL14.eglMakeCurrent(eglDisplay, eglSurface, eglSurface, eglContext)) { "eglMakeCurrent" }
    }

    private fun link(vertex: String, fragment: String): Int {
        fun shader(type: Int, code: String) = GLES20.glCreateShader(type).also {
            GLES20.glShaderSource(it, code)
            GLES20.glCompileShader(it)
            val ok = IntArray(1)
            GLES20.glGetShaderiv(it, GLES20.GL_COMPILE_STATUS, ok, 0)
            check(ok[0] != 0) { "shader: " + GLES20.glGetShaderInfoLog(it) }
        }
        val p = GLES20.glCreateProgram()
        GLES20.glAttachShader(p, shader(GLES20.GL_VERTEX_SHADER, vertex))
        GLES20.glAttachShader(p, shader(GLES20.GL_FRAGMENT_SHADER, fragment))
        GLES20.glLinkProgram(p)
        val ok = IntArray(1)
        GLES20.glGetProgramiv(p, GLES20.GL_LINK_STATUS, ok, 0)
        check(ok[0] != 0) { "program: " + GLES20.glGetProgramInfoLog(p) }
        return p
    }

    /** Runs [block] on the compositor's thread and waits for its result. */
    private fun <T> onThread(block: () -> T): T {
        if (Thread.currentThread() === thread) return block()
        val task = FutureTask(block)
        handler.post(task)
        return try {
            task.get()
        } catch (e: java.util.concurrent.ExecutionException) {
            AppLog.e(TAG, "compositor", e.cause)
            throw e.cause ?: e
        }
    }

    private companion object {
        const val TAG = "cardroid-compositor"
        val FULL = listOf(0f, 0f, 1f, 1f)
        const val EGL_RECORDABLE_ANDROID = 0x3142
        /** The shell's background (the Material 3 dark surface, #131314). */
        val BACKGROUND = floatArrayOf(0x13 / 255f, 0x13 / 255f, 0x14 / 255f)

        // No uniform is declared in both shaders: GLSL ES 1.00 wants a shared uniform at the
        // same precision in both, and the vertex shader's floats are highp while the fragment
        // shader's are mediump (SwiftShader refused to link, the car screen stayed black). The
        // box's half size crosses as a varying, which may differ.
        const val VERTEX = """
attribute vec2 aPos;
uniform vec4 uBox;
uniform vec2 uScreen;
uniform mat4 uTex;
uniform vec4 uCrop;
varying vec2 vTex;
varying vec2 vPx;
varying vec2 vHalf;
void main() {
    vec2 px = uBox.xy + aPos * uBox.zw;
    vPx = aPos * uBox.zw;
    vHalf = uBox.zw * 0.5;
    gl_Position = vec4(px.x / uScreen.x * 2.0 - 1.0, 1.0 - px.y / uScreen.y * 2.0, 0.0, 1.0);
    vec2 c = vec2(mix(uCrop.x, uCrop.z, aPos.x), 1.0 - mix(uCrop.y, uCrop.w, aPos.y));
    vTex = (uTex * vec4(c, 0.0, 1.0)).xy;
}
"""

        const val FRAGMENT = """
#extension GL_OES_EGL_image_external : require
precision mediump float;
uniform samplerExternalOES uSampler;
uniform float uRadius;
uniform float uSolid;
uniform vec4 uColor;
varying vec2 vTex;
varying vec2 vPx;
varying vec2 vHalf;
void main() {
    vec2 q = abs(vPx - vHalf) - (vHalf - vec2(uRadius));
    float d = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - uRadius;
    float a = clamp(0.5 - d, 0.0, 1.0);
    vec4 c = uSolid > 0.5 ? uColor : vec4(texture2D(uSampler, vTex).rgb, 1.0);
    gl_FragColor = vec4(c.rgb, c.a * a);
}
"""
    }
}
