package main

import "testing"

func TestAverage(t *testing.T) {
	if got := average([]float64{3, 4, 8}); got != 5 {
		t.Errorf("average is %g, not 5", got)
	}
}

func TestNothing(t *testing.T) {
	if got := average(nil); got != 0 {
		t.Errorf("average is %g, not 0", got)
	}
}
