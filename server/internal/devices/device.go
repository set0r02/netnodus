package devices

import (
	"errors"
	"strings"
	"time"
)

var (
	ErrNotFound      = errors.New("device not found")
	ErrInvalidSecret = errors.New("invalid device secret")
)

// Location holds the last known coordinates of a device.
type Location struct {
	Lat       float64   `json:"lat"`
	Lng       float64   `json:"lng"`
	Accuracy  float64   `json:"accuracy,omitempty"`
	Battery   int       `json:"battery,omitempty"`
	UpdatedAt time.Time `json:"updated_at"`
}

// Device represents a registered PC or mobile client in NetNodus.
type Device struct {
	ID           string    `json:"id"`
	Secret       string    `json:"secret"`
	HardwareID   string    `json:"hardware_id,omitempty"`
	Name         string    `json:"name"`
	Platform     string    `json:"platform"`
	MacAddress   string    `json:"mac_address,omitempty"`
	LastLocation *Location `json:"last_location,omitempty"`
	CreatedAt    time.Time `json:"created_at"`
	LastSeenAt   time.Time `json:"last_seen_at"`
}

// NormalizeID strips spaces and dashes so "482 915 307" matches "482915307".
func NormalizeID(id string) string {
	r := strings.NewReplacer(" ", "", "-", "")
	return r.Replace(strings.TrimSpace(id))
}

// NormalizeMAC formats a MAC address in uppercase.
func NormalizeMAC(mac string) string {
	return strings.ToUpper(strings.TrimSpace(mac))
}
