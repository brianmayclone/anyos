// SPDX-License-Identifier: MIT
// Run with java /opt/virtualmachine.java on a Debian default-jre installation.
import java.nio.ByteBuffer;
import java.util.concurrent.FutureTask;

class VirtualMachineTest {
    private static native int graphics();
    private static int load(int[] array) { return array[0]; }

    public static void main(String[] args) throws Exception {
        var task = new FutureTask<Integer>(() -> {
            ByteBuffer buffer = ByteBuffer.allocateDirect(4096);
            int[] field = {37};
            for (int i = 0; i < 100_000; ++i) {
                buffer.putInt(0, load(field));
            }
            // Exercise the runtime's implicit null check after JIT warm-up.
            try {
                load(null);
                throw new AssertionError("missing null check");
            } catch (NullPointerException expected) {
                return buffer.getInt(0);
            }
        });
        new Thread(task).start();
        if (task.get() != 37) throw new AssertionError("direct buffer changed");
        System.out.println("LXE_JAVA_OK");
        if (args.length > 0) {
            System.load("/opt/libgraphics.so");
            int status = graphics();
            if (status != 0) throw new AssertionError("GLFW error " + status);
            System.out.println("LXE_JAVA_GL_OK");
        }
    }
}
