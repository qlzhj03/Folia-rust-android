package com.qlzhj03.folia.spatial

import android.content.Context

import android.opengl.GLES30

internal object DailySpatialShaders {
    fun shader(context: Context?, kind: Int, path: String?, defines: String? = ""): Int {
        val source = load(context, path, defines)
        val shader = GLES30.glCreateShader(kind)
        GLES30.glShaderSource(shader, source)
        GLES30.glCompileShader(shader)
        val ok = IntArray(1)
        GLES30.glGetShaderiv(shader, GLES30.GL_COMPILE_STATUS, ok, 0)
        if (ok[0] == 0) {
            val log = GLES30.glGetShaderInfoLog(shader)
            GLES30.glDeleteShader(shader)
            throw IllegalStateException(log)
        }
        return shader
    }

    fun linkProgram(context: Context?, vertex: String?, fragment: String?, fragmentDefines: String? = ""): Int {
        val v = shader(context, GLES30.GL_VERTEX_SHADER, vertex)
        val f = shader(context, GLES30.GL_FRAGMENT_SHADER, fragment, fragmentDefines)
        val program = GLES30.glCreateProgram()
        GLES30.glAttachShader(program, v)
        GLES30.glAttachShader(program, f)
        GLES30.glLinkProgram(program)
        GLES30.glDeleteShader(v)
        GLES30.glDeleteShader(f)
        val ok = IntArray(1)
        GLES30.glGetProgramiv(program, GLES30.GL_LINK_STATUS, ok, 0)
        if (ok[0] == 0) {
            val log = GLES30.glGetProgramInfoLog(program)
            GLES30.glDeleteProgram(program)
            throw IllegalStateException(log)
        }
        return program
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
