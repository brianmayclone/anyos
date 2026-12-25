package app.example;

/** Counts from one. It knows nothing of Android, so tests need no device. */
public class Counter {
    private int value;

    public int next() {
        value += 1;
        return value;
    }
}
