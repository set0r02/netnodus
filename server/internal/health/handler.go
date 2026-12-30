package health

import (
	"encoding/json"
	"net/http"
	"time"
)

type StatusProvider interface {
	OnlineCount() int
}

type RegistryCounter interface {
	Count() int
}

// Handler returns an HTTP handler for GET /health.
func Handler(online StatusProvider, registered RegistryCounter) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode(map[string]any{
			"status":             "ok",
			"online_devices":     online.OnlineCount(),
			"registered_devices": registered.Count(),
			"server_time":        time.Now().UTC(),
		})
	}
}
