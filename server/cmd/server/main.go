package main

import (
	"context"
	"fmt"
	"log"
	"net"
	"net/http"
	"os"
	"os/signal"
	"strings"
	"syscall"
	"time"

	"netnodus/server/internal/config"
	"netnodus/server/internal/dashboard"
	"netnodus/server/internal/devices"
	"netnodus/server/internal/health"
	"netnodus/server/internal/signaling"
	"netnodus/server/internal/updates"
)

func main() {
	cfg := config.Load()
	startedAt := time.Now().UTC()
	lanIPs := detectLocalIPv4s()

	deviceStore, err := devices.NewFileStore(cfg.DataFile)
	if err != nil {
		log.Fatalf("failed to initialize device store: %v", err)
	}
	deviceManager := devices.NewManager(deviceStore)
	hub := signaling.NewHub(deviceManager)
	upd := updates.NewManager("data/updates", cfg.AdminUser, cfg.AdminPass)

	dashInfo := dashboard.ServerInfo{
		StartedAt:  startedAt,
		ListenAddr: cfg.ListenAddr,
		LanIPs:     lanIPs,
	}

	mux := http.NewServeMux()
	mux.HandleFunc("/", func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/" {
			http.NotFound(w, r)
			return
		}
		http.Redirect(w, r, "/admin", http.StatusFound)
	})
	mux.HandleFunc("/admin", upd.RequireAdmin(dashboard.UIHandler()))
	mux.HandleFunc("/api/dashboard", upd.RequireAdmin(dashboard.APIHandler(dashInfo, hub, deviceManager)))
	mux.HandleFunc("/api/version", upd.HandleVersion)
	mux.HandleFunc("/updates/NetNodus.apk", upd.HandleDownloadAPK)
	mux.HandleFunc("/updates/NetNodus-Desktop.exe", upd.HandleDownloadDesktop)
	mux.HandleFunc("/api/admin/upload-release", upd.RequireAdmin(upd.HandleUploadRelease))
	mux.HandleFunc("/api/admin/redirect-server", upd.RequireAdmin(upd.HandleSetRedirect))
	mux.HandleFunc("/health", health.Handler(hub, deviceManager))
	mux.HandleFunc("/ws", hub.ServeWS)

	srv := &http.Server{
		Addr:              cfg.ListenAddr,
		Handler:           mux,
		ReadHeaderTimeout: 10 * time.Second,
	}

	printStartupBanner(cfg.ListenAddr, cfg.DataFile, lanIPs)

	go func() {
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

func printStartupBanner(listenAddr, dataFile string, lanIPs []string) {
	port := listenAddr
	if idx := strings.LastIndex(listenAddr, ":"); idx >= 0 {
		port = listenAddr[idx+1:]
	}

	fmt.Println("======================================================")
	fmt.Println("  NetNodus Signaling Server Online!")
	fmt.Printf("  Web UI Panel: http://127.0.0.1:%s/\n", port)
	fmt.Printf("  Registry    : %s\n", dataFile)
	fmt.Printf("  PC (local)  : ws://127.0.0.1:%s/ws\n", port)

	if len(lanIPs) == 0 {
		fmt.Printf("  Phone (WiFi): ws://<your-pc-ip>:%s/ws\n", port)
	} else {
		for i, ip := range lanIPs {
			label := "LAN / WiFi  "
			if i == 0 {
				label = "Phone (WiFi)"
			}
			fmt.Printf("  %s: ws://%s:%s/ws\n", label, ip, port)
		}
		fmt.Printf("  Web UI (LAN): http://%s:%s/\n", lanIPs[0], port)
	}
	fmt.Println("======================================================")
}

func detectLocalIPv4s() []string {
	ifaces, err := net.Interfaces()
	if err != nil {
		return nil
	}

	var preferred []string
	var others []string

	for _, iface := range ifaces {
		if iface.Flags&net.FlagUp == 0 || iface.Flags&net.FlagLoopback != 0 {
			continue
		}
		nameLower := strings.ToLower(iface.Name)
		if strings.Contains(nameLower, "vethernet") ||
			strings.Contains(nameLower, "wintun") ||
			strings.Contains(nameLower, "nordlynx") ||
			strings.Contains(nameLower, "virtual") ||
			strings.Contains(nameLower, "vmware") ||
			strings.Contains(nameLower, "docker") {
			continue
		}

		addrs, err := iface.Addrs()
		if err != nil {
			continue
		}
		for _, addr := range addrs {
			ipNet, ok := addr.(*net.IPNet)
			if !ok {
				continue
			}
			ip4 := ipNet.IP.To4()
			if ip4 == nil || ip4.IsLoopback() || ip4.IsLinkLocalUnicast() {
				continue
			}
			s := ip4.String()
			if strings.HasPrefix(s, "192.168.") && !strings.HasPrefix(s, "192.168.56.") {
				preferred = append(preferred, s)
			} else {
				others = append(others, s)
			}
		}
	}

	return append(preferred, others...)
}
