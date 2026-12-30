package signaling

import (
	"sync"
	"time"
)

// OnlineDeviceInfo describes a currently connected device for the server UI dashboard.
type OnlineDeviceInfo struct {
	ID         string    `json:"id"`
	Name       string    `json:"name"`
	Platform   string    `json:"platform"`
	IP         string    `json:"ip"`
	MacAddress string    `json:"mac_address"`
	Connected  time.Time `json:"connected_at"`
}

// ConnectionRecord logs every PC<->PC or Phone->PC connection with full metadata.
type ConnectionRecord struct {
	SessionID    string    `json:"session_id"`
	FromID       string    `json:"from_id"`
	FromName     string    `json:"from_name"`
	FromPlatform string    `json:"from_platform"`
	FromIP       string    `json:"from_ip"`
	FromMAC      string    `json:"from_mac,omitempty"`
	ToID         string    `json:"to_id"`
	ToName       string    `json:"to_name"`
	ToPlatform   string    `json:"to_platform"`
	ToIP         string    `json:"to_ip"`
	ToMAC        string    `json:"to_mac,omitempty"`
	Status       string    `json:"status"` // "pending" | "active" | "rejected" | "ended"
	StartedAt    time.Time `json:"started_at"`
	UpdatedAt    time.Time `json:"updated_at"`
}

// AuditLog stores recent connection records in memory (newest first, capped at maxEntries).
type AuditLog struct {
	mu         sync.RWMutex
	entries    []ConnectionRecord
	maxEntries int
}

func NewAuditLog(maxEntries int) *AuditLog {
	return &AuditLog{maxEntries: maxEntries}
}

func (a *AuditLog) Add(rec ConnectionRecord) {
	a.mu.Lock()
	defer a.mu.Unlock()
	a.entries = append([]ConnectionRecord{rec}, a.entries...)
	if len(a.entries) > a.maxEntries {
		a.entries = a.entries[:a.maxEntries]
	}
}

func (a *AuditLog) UpdateStatus(sessionID, status string) {
	a.mu.Lock()
	defer a.mu.Unlock()
	now := time.Now().UTC()
	for i := range a.entries {
		if a.entries[i].SessionID == sessionID {
			a.entries[i].Status = status
			a.entries[i].UpdatedAt = now
			return
		}
	}
}

func (a *AuditLog) List() []ConnectionRecord {
	a.mu.RLock()
	defer a.mu.RUnlock()
	out := make([]ConnectionRecord, len(a.entries))
	copy(out, a.entries)
	return out
}
