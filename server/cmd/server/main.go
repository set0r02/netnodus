package main

import (
	"context"
	"log"
	"net/http"
	"os"
	"os/signal"
	"syscall"
	"time"

	"netnodus/server/internal/config"
	"netnodus/server/internal/devices"
	"netnodus/server/internal/health"
	"netnodus/server/internal/signaling"
)

func main() {
	cfg := config.Load()

	deviceStore, err := devices.NewFileStore(cfg.DataFile)
	if err != nil {
		log.Fatalf("failed to initialize device store: %v", err)
	}
	deviceManager := devices.NewManager(deviceStore)
	hub := signaling.NewHub(deviceManager)

	mux := http.NewServeMux()
	mux.HandleFunc("/health", health.Handler(hub, deviceManager))
	mux.HandleFunc("/ws", hub.ServeWS)

	srv := &http.Server{
		Addr:              cfg.ListenAddr,
		Handler:           mux,
		ReadHeaderTimeout: 10 * time.Second,
	}

	go func() {
		log.Printf("NetNodus signaling server listening on %s (store: %s)", cfg.ListenAddr, cfg.DataFile)
		if err := srv.ListenAndServe(); err != nil && err != http.ErrServerClosed {
			log.Fatalf("server error: %v", err)
		}
	}()

	stop := make(chan os.Signal, 1)
	signal.Notify(stop, syscall.SIGINT, syscall.SIGTERM)
	<-stop

	log.Println("shutting down NetNodus server...")
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	if err := srv.Shutdown(ctx); err != nil {
		log.Printf("graceful shutdown error: %v", err)
	}
}
