package main

import "fmt"

func main() {
	values := []float64{3, 4, 8}
	for number, value := range values {
		fmt.Printf("Value %d: %g\n", number+1, value)
	}
	fmt.Printf("Average: %g\n", average(values))
}
