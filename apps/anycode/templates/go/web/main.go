package main

import (
	"embed"
	"encoding/json"
	"fmt"
	"log"
	"net/http"
	"strings"
)

//go:embed pages
var pages embed.FS

// service answers the requests of the browser.
func service() http.Handler {
	routes := http.NewServeMux()
	routes.HandleFunc("GET /{$}", home)
	routes.HandleFunc("GET /api/greeting", greeting)
	return routes
}

func home(w http.ResponseWriter, r *http.Request) {
	http.ServeFileFS(w, r, pages, "pages/home.html")
}

func greeting(w http.ResponseWriter, r *http.Request) {
	name := strings.TrimSpace(r.URL.Query().Get("name"))
	if name == "" {
		name = "World"
	}
	w.Header().Set("Content-Type", "application/json")
	json.NewEncoder(w).Encode(map[string]string{"text": "Hello, " + name + "!"})
}

func main() {
	address := "127.0.0.1:8080"
	fmt.Println("Open http://" + address)
	log.Fatal(http.ListenAndServe(address, service()))
}
