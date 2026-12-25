package app;

import java.util.List;

public class Average {
    /** Returns the average of the values, or 0 if there are none. */
    public static double of(List<Double> values) {
        if (values.isEmpty()) {
            return 0;
        }
        double sum = 0;
        for (double value : values) {
            sum += value;
        }
        return sum / values.size();
    }
}
