// SPDX-License-Identifier: MIT
// Run with the unmodified LWJGL Java and Linux native JARs on the class path.
import java.nio.ByteBuffer;
import java.nio.IntBuffer;

import org.lwjgl.Version;
import org.lwjgl.glfw.GLFWErrorCallback;
import org.lwjgl.openal.AL;
import org.lwjgl.openal.ALC;
import org.lwjgl.opengl.GL;
import org.lwjgl.system.MemoryUtil;
import static org.lwjgl.glfw.GLFW.*;
import static org.lwjgl.openal.AL10.*;
import static org.lwjgl.openal.ALC10.*;
import static org.lwjgl.opengl.GL33C.*;
import static org.lwjgl.system.jemalloc.JEmalloc.*;

class LibraryCheck {
    private static int shader(int type, String source) {
        int shader = glCreateShader(type);
        glShaderSource(shader, source);
        glCompileShader(shader);
        if (glGetShaderi(shader, GL_COMPILE_STATUS) == GL_FALSE)
            throw new AssertionError(glGetShaderInfoLog(shader));
        return shader;
    }

    private static void render(long window) {
        int program = glCreateProgram();
        int array = glGenVertexArrays();
        try {
            int vertex = shader(GL_VERTEX_SHADER, """
                #version 330 core
                const vec2 p[3] = vec2[3](vec2(-.8,-.8), vec2(.8,-.8), vec2(0,.8));
                void main() { gl_Position = vec4(p[gl_VertexID], 0, 1); }
                """);
            int fragment = shader(GL_FRAGMENT_SHADER, """
                #version 330 core
                uniform float red;
                out vec4 color;
                void main() { color = vec4(red, 1-red, 0, 1); }
                """);
            glAttachShader(program, vertex);
            glAttachShader(program, fragment);
            glDeleteShader(vertex);
            glDeleteShader(fragment);
            glLinkProgram(program);
            if (glGetProgrami(program, GL_LINK_STATUS) == GL_FALSE)
                throw new AssertionError(glGetProgramInfoLog(program));
            glUseProgram(program);
            glBindVertexArray(array);
            int red = glGetUniformLocation(program, "red");
            var pixel = ByteBuffer.allocateDirect(4);
            glViewport(0, 0, 480, 270);
            glClearColor(0, 0, 1, 1);
            for (int i = 0; i < 2; ++i) {
                glClear(GL_COLOR_BUFFER_BIT);
                glUniform1f(red, i);
                glDrawArrays(GL_TRIANGLES, 0, 3);
                glReadPixels(240, 135, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, pixel);
                if ((pixel.get(0) & 255) != 255 * i || (pixel.get(1) & 255) != 255 * (1 - i)
                        || pixel.get(2) != 0) throw new AssertionError("GL triangle mismatch");
                glReadPixels(16, 16, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, pixel);
                if (glGetError() != GL_NO_ERROR || (pixel.get(2) & 255) != 255)
                    throw new AssertionError("GL background mismatch");
                glfwSwapBuffers(window);
                glfwPollEvents();
            }
        } finally {
            glUseProgram(0);
            glDeleteProgram(program);
            glDeleteVertexArrays(array);
        }
    }

    private static void graphics() {
        var errors = GLFWErrorCallback.createPrint(System.err).set();
        if (!glfwInit()) throw new AssertionError("GLFW initialization failed");
        try {
            glfwWindowHint(GLFW_CONTEXT_VERSION_MAJOR, 3);
            glfwWindowHint(GLFW_CONTEXT_VERSION_MINOR, 3);
            glfwWindowHint(GLFW_OPENGL_PROFILE, GLFW_OPENGL_CORE_PROFILE);
            long window = glfwCreateWindow(480, 270, "LXE LWJGL", 0, 0);
            if (window == 0) throw new AssertionError("GLFW window failed");
            try {
                glfwMakeContextCurrent(window);
                GL.createCapabilities();
                System.out.println("LWJGL renderer " + glGetString(GL_RENDERER));
                render(window);
            } finally {
                glfwDestroyWindow(window);
            }
        } finally {
            glfwTerminate();
            glfwSetErrorCallback(null);
            errors.free();
        }
        System.out.println("LXE_LWJGL_GL_OK");
    }

    private static void audio() throws Exception {
        long device = alcOpenDevice((ByteBuffer) null);
        if (device == 0) throw new AssertionError("OpenAL device unavailable");
        try {
            var caps = ALC.createCapabilities(device);
            long context = alcCreateContext(device, (IntBuffer) null);
            if (context == 0) throw new AssertionError("OpenAL context failed");
            try {
                if (!alcMakeContextCurrent(context)) throw new AssertionError("OpenAL activation failed");
                AL.createCapabilities(caps);
                System.out.println("LWJGL audio " + alcGetString(device, ALC_DEVICE_SPECIFIER));
                int buffer = alGenBuffers();
                int source = alGenSources();
                var samples = MemoryUtil.memAllocShort(48000);
                try {
                    for (int i = 0; i < samples.capacity(); ++i)
                        samples.put(i, (short) (7000 * Math.sin(i * 2 * Math.PI * 440 / 48000)));
                    alBufferData(buffer, AL_FORMAT_MONO16, samples, 48000);
                    alSourcei(source, AL_BUFFER, buffer);
                    alSourcePlay(source);
                    if (alGetError() != AL_NO_ERROR || alGetSourcei(source, AL_SOURCE_STATE) != AL_PLAYING)
                        throw new AssertionError("OpenAL playback failed");
                    long deadline = System.nanoTime() + 5_000_000_000L;
                    while (alGetSourcei(source, AL_SOURCE_STATE) == AL_PLAYING
                            && System.nanoTime() < deadline) Thread.sleep(50);
                    if (alGetSourcei(source, AL_SOURCE_STATE) != AL_STOPPED)
                        throw new AssertionError("OpenAL playback stalled");
                } finally {
                    MemoryUtil.memFree(samples);
                    alDeleteSources(source);
                    alDeleteBuffers(buffer);
                }
            } finally {
                alcMakeContextCurrent(0);
                alcDestroyContext(context);
            }
        } finally {
            alcCloseDevice(device);
        }
        System.out.println("LXE_LWJGL_AUDIO_OK");
    }

    public static void main(String[] args) throws Exception {
        System.out.println("LWJGL " + Version.getVersion());
        var buffer = je_malloc(4096);
        if (buffer == null) throw new AssertionError("jemalloc failed");
        try {
            buffer.putInt(0, 42);
            if (buffer.getInt(0) != 42) throw new AssertionError("memory changed");
        } finally {
            je_free(buffer);
        }
        System.out.println("LXE_LWJGL_MEMORY_OK");
        graphics();
        audio();
    }
}
