package com.qlzhj03.folia.spatial

import android.content.Context

import android.opengl.GLES30

internal object DailySpatialShaders {
    private const val PARALLEL_EXTENSION = "GL_KHR_parallel_shader_compile"
    private const val COMPLETION_STATUS_KHR = 0x91B1
    private const val LINK_POLL_BUDGET_NANOS = 12_000_000L
    private const val TAG = "DailySpatialShaders"

    data class ProgramSpec(val vertex: String, val fragment: String, val fragmentDefines: String = "")

    private fun compileShader(context: Context?, kind: Int, path: String?, defines: String?, parallel: Boolean, status: IntArray): Int {
        val source = load(context, path, defines)
        val shader = GLES30.glCreateShader(kind)
        GLES30.glShaderSource(shader, source)
        GLES30.glCompileShader(shader)
        if (!parallel) {
            GLES30.glGetShaderiv(shader, GLES30.GL_COMPILE_STATUS, status, 0)
            if (status[0] == 0) {
                val log = GLES30.glGetShaderInfoLog(shader)
                GLES30.glDeleteShader(shader)
                throw IllegalStateException(log)
            }
        }
        return shader
    }

    fun shader(context: Context?, kind: Int, path: String?, defines: String? = ""): Int {
        return compileShader(context, kind, path, defines, false, IntArray(1))
    }

    fun linkProgram(context: Context?, vertex: String?, fragment: String?, fragmentDefines: String? = ""): Int {
        return linkPrograms(context, listOf(ProgramSpec(vertex!!, fragment!!, fragmentDefines ?: "")))[0]
    }

    fun linkPrograms(context: Context?, programs: List<ProgramSpec>): IntArray {
        if (programs.isEmpty()) return IntArray(0)
        val parallel = GLES30.glGetString(GLES30.GL_EXTENSIONS)?.contains(PARALLEL_EXTENSION) == true
        val status = IntArray(1)
        val vertex = IntArray(programs.size)
        val fragment = IntArray(programs.size)
        val linked = IntArray(programs.size)
        try {
            for (i in programs.indices) {
                vertex[i] = compileShader(context, GLES30.GL_VERTEX_SHADER, programs[i].vertex, "", parallel, status)
                fragment[i] = compileShader(context, GLES30.GL_FRAGMENT_SHADER, programs[i].fragment, programs[i].fragmentDefines, parallel, status)
            }
            for (i in programs.indices) {
                val program = GLES30.glCreateProgram()
                linked[i] = program
                GLES30.glAttachShader(program, vertex[i])
                GLES30.glAttachShader(program, fragment[i])
                GLES30.glLinkProgram(program)
            }
            if (parallel) {
                // Polling is bounded: a driver that never reports completion must not stall the
                // GL worker (and the first frame) forever. The status queries below block until
                // the driver finishes, which is the synchronous link fallback.
                val deadline = System.nanoTime() + LINK_POLL_BUDGET_NANOS
                while (true) {
                    var pending = false
                    for (program in linked) {
                        GLES30.glGetProgramiv(program, COMPLETION_STATUS_KHR, status, 0)
                        if (status[0] == 0) {
                            pending = true
                            break
                        }
                    }
                    if (!pending) break
                    if (System.nanoTime() >= deadline) {
                        android.util.Log.w(TAG, "parallel shader link is still pending; linking synchronously")
                        break
                    }
                    try {
                        Thread.sleep(1)
                    } catch (interrupted: InterruptedException) {
                        Thread.currentThread().interrupt()
                        throw IllegalStateException("Shader link interrupted", interrupted)
                    }
                }
            }
            for (i in programs.indices) {
                var failure: String? = null
                if (parallel) {
                    GLES30.glGetShaderiv(vertex[i], GLES30.GL_COMPILE_STATUS, status, 0)
                    if (status[0] == 0) failure = GLES30.glGetShaderInfoLog(vertex[i])
                    if (failure == null) {
                        GLES30.glGetShaderiv(fragment[i], GLES30.GL_COMPILE_STATUS, status, 0)
                        if (status[0] == 0) failure = GLES30.glGetShaderInfoLog(fragment[i])
                    }
                }
                if (failure == null) {
                    GLES30.glGetProgramiv(linked[i], GLES30.GL_LINK_STATUS, status, 0)
                    if (status[0] == 0) failure = GLES30.glGetProgramInfoLog(linked[i])
                }
                if (failure != null) throw IllegalStateException(failure)
            }
            return linked
        } catch (failure: Throwable) {
            for (program in linked) if (program != 0) GLES30.glDeleteProgram(program)
            throw failure
        } finally {
            for (shader in vertex) if (shader != 0) GLES30.glDeleteShader(shader)
            for (shader in fragment) if (shader != 0) GLES30.glDeleteShader(shader)
        }
    }

    fun texture(width: Int, height: Int, depth: Boolean, floating: Boolean): Int {
        val id = IntArray(1)
        GLES30.glGenTextures(1, id, 0)
        GLES30.glBindTexture(GLES30.GL_TEXTURE_2D, id[0])
        val format = if (depth) {
            GLES30.GL_DEPTH_COMPONENT24
        } else if (floating) {
            GLES30.GL_RGBA16F
        } else {
            GLES30.GL_RGBA8
        }
        GLES30.glTexStorage2D(GLES30.GL_TEXTURE_2D, 1, format, width, height)
        val filter = if (depth) GLES30.GL_NEAREST else GLES30.GL_LINEAR
        GLES30.glTexParameteri(GLES30.GL_TEXTURE_2D, GLES30.GL_TEXTURE_MIN_FILTER, filter)
        GLES30.glTexParameteri(GLES30.GL_TEXTURE_2D, GLES30.GL_TEXTURE_MAG_FILTER, filter)
        GLES30.glTexParameteri(GLES30.GL_TEXTURE_2D, GLES30.GL_TEXTURE_WRAP_S, GLES30.GL_CLAMP_TO_EDGE)
        GLES30.glTexParameteri(GLES30.GL_TEXTURE_2D, GLES30.GL_TEXTURE_WRAP_T, GLES30.GL_CLAMP_TO_EDGE)
        return id[0]
    }

    fun load(context: Context?,path: String?,defines: String?): String {
        requireNotNull(context);requireNotNull(path)
        var source=context.assets.open(path).bufferedReader().use { it.readText() }
        if(source.contains("// RHINE_SHARED_LIGHT")) {
            val light=context.assets.open("shaders/daily_rhine_light.glsl").bufferedReader().use { it.readText() }
            source=source.replace("// RHINE_SHARED_LIGHT",light)
        }
        if (source.contains("// COVER_LYRICS_CHIP")) {
            val chip = context.assets.open("shaders/daily_lyrics_chip.glsl").bufferedReader().use { it.readText() }
            source = source.replace("// COVER_LYRICS_CHIP", chip)
        }
        if(!defines.isNullOrEmpty()) {
            val line=source.indexOf('\n')+1
            source=source.substring(0,line)+defines+source.substring(line)
        }
        return source
    }
}
