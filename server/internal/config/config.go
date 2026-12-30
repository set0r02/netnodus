package config

import "os"

// Config holds runtime configuration for the NetNodus signaling server.
type Config struct {
	ListenAddr string
	DataFile   string
}

// Load reads server configuration from environment variables with sensible defaults.
func Load() Config {
	return Config{
		ListenAddr: envOrDefault("NETNODUS_ADDR", ":8080"),
		DataFile:   envOrDefault("NETNODUS_DATA_FILE", "data/devices.json"),
	}
}

func envOrDefault(key, fallback string) string {
	if v := os.Getenv(key); v != "" {
		return v
	}
	return fallback
}
