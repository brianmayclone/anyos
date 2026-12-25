package app;

import java.util.List;

public class Main {
    public static void main(String[] args) {
        List<Double> values = List.of(3.0, 4.0, 8.0);
        for (int i = 0; i < values.size(); i++) {
            System.out.println("Value " + (i + 1) + ": " + values.get(i));
        }
        System.out.println("Average: " + Average.of(values));
    }
}
