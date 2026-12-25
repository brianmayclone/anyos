package app;

import static org.junit.jupiter.api.Assertions.assertEquals;

import java.util.List;
import org.junit.jupiter.api.Test;

class AverageTest {
    @Test
    void averageOfSomeValues() {
        assertEquals(5, Average.of(List.of(3.0, 4.0, 8.0)));
    }

    @Test
    void averageOfNothing() {
        assertEquals(0, Average.of(List.of()));
    }
}
