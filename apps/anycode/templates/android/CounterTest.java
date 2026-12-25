package app.example;

import static org.junit.Assert.assertEquals;

import org.junit.Test;

public class CounterTest {
    @Test
    public void countsFromOne() {
        Counter counter = new Counter();
        assertEquals(1, counter.next());
        assertEquals(2, counter.next());
    }
}
