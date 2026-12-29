package android.util;

public class Log {
    public static int w(String tag, String message) { return 0; }
    public static int w(String tag, String message, Throwable error) {
        error.printStackTrace();
        return 0;
    }
}
