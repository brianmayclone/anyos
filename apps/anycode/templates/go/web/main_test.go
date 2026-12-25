package main

import (
	"net/http/httptest"
	"strings"
	"testing"
)

func answer(path string) *httptest.ResponseRecorder {
	recorder := httptest.NewRecorder()
	service().ServeHTTP(recorder, httptest.NewRequest("GET", path, nil))
	return recorder
}

func TestGreeting(t *testing.T) {
	got := strings.TrimSpace(answer("/api/greeting?name=Ada").Body.String())
	if want := `{"text":"Hello, Ada!"}`; got != want {
		t.Errorf("the answer is %s, not %s", got, want)
	}
}

func TestHome(t *testing.T) {
	if code := answer("/").Code; code != 200 {
		t.Errorf("the status is %d, not 200", code)
	}
}
