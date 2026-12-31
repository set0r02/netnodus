package devices

import (
	"crypto/rand"
	"crypto/sha256"
	"crypto/subtle"
	"encoding/binary"
	"encoding/hex"
	"errors"
	"fmt"
	"math/big"
	"strings"
	"time"
)

// Manager handles device registration, immutable hardware-bound 9-digit IDs, and secret validation.
type Manager struct {
	store Store
}

func NewManager(store Store) *Manager {
	return &Manager{store: store}
}

// Register binds a hardware_id permanently to one immutable 9-digit device ID.
// If the same PC reinstalls the app and sends its hardware_id, it receives its exact same 9-digit ID.
func (m *Manager) Register(deviceID, secret, hardwareID, name, platform, mac string) (*Device, error) {
	now := time.Now().UTC()
	cleanID := NormalizeID(deviceID)
	cleanHW := strings.TrimSpace(hardwareID)

	// 1. If hardware_id is provided and already bound to a device, always return that immutable ID.
	if cleanHW != "" {
		if existing, err := m.store.FindByHardwareID(cleanHW); err == nil {
			if cleanID != "" && cleanID != existing.ID {
				return nil, ErrInvalidSecret
			}
			if secret != "" && subtle.ConstantTimeCompare([]byte(existing.Secret), []byte(secret)) != 1 {
				return nil, ErrInvalidSecret
			}
			applyDeviceMetadata(existing, name, platform, mac, now)
			if err := m.store.Save(existing); err != nil {
				return nil, err
			}
			return existing, nil
		}
	}

	// 2. Otherwise authenticate by existing device_id + secret.
	// If the server store was reset (device_id not found) and hardware_id is provided,
	// gracefully re-register this PC instead of failing.
	if cleanID != "" {
		existing, err := m.store.Get(cleanID)
		if err == nil {
			if subtle.ConstantTimeCompare([]byte(existing.Secret), []byte(secret)) != 1 {
				return nil, ErrInvalidSecret
			}
			if existing.HardwareID == "" && cleanHW != "" {
				existing.HardwareID = cleanHW
			}
			applyDeviceMetadata(existing, name, platform, mac, now)
			if err := m.store.Save(existing); err != nil {
				return nil, err
			}
			return existing, nil
		}
		if !errors.Is(err, ErrNotFound) || cleanHW == "" {
			return nil, err
		}
		// Fresh server store with known hardware_id: fall through to register cleanly.
	}

	// 3. Brand new device: derive deterministic 9-digit ID from hardware_id when available
	// so NetNodus and FindNodus always assign the exact same ID to the same device.
	var newID string
	var err error
	if cleanHW != "" {
		cand := DeriveIDFromHardware(cleanHW)
		if !m.store.Exists(cand) {
			newID = cand
		}
	}
	if newID == "" {
		newID, err = m.generateUniqueID()
		if err != nil {
			return nil, err
		}
	}
	newSecret, err := randomHex(32)
	if err != nil {
		return nil, err
	}

	dev := &Device{
		ID:         newID,
		Secret:     newSecret,
		HardwareID: cleanHW,
		Name:       name,
		Platform:   platform,
		MacAddress: NormalizeMAC(mac),
		CreatedAt:  now,
		LastSeenAt: now,
	}
	if err := m.store.Save(dev); err != nil {
		return nil, err
	}
	return dev, nil
}

func applyDeviceMetadata(dev *Device, name, platform, mac string, now time.Time) {
	if name != "" {
		dev.Name = name
	}
	if platform != "" {
		dev.Platform = platform
	}
	if mac != "" {
		dev.MacAddress = NormalizeMAC(mac)
	}
	dev.LastSeenAt = now
}

func (m *Manager) Get(id string) (*Device, error) {
	return m.store.Get(id)
}

func (m *Manager) Exists(id string) bool {
	return m.store.Exists(id)
}

func (m *Manager) Save(dev *Device) error {
	return m.store.Save(dev)
}

func (m *Manager) MarkSeen(id string) {
	dev, err := m.store.Get(id)
	if err != nil {
		return
	}
	dev.LastSeenAt = time.Now().UTC()
	_ = m.store.Save(dev)
}

func (m *Manager) Count() int {
	return m.store.Count()
}

// DeriveIDFromHardware computes a deterministic 9-digit ID from hardware_id
// shared across NetNodus and FindNodus servers.
func DeriveIDFromHardware(hardwareID string) string {
	sum := sha256.Sum256([]byte("nodus-id-v1:" + strings.TrimSpace(hardwareID)))
	val := binary.BigEndian.Uint64(sum[:8])
	return fmt.Sprintf("%09d", (val%900_000_000)+100_000_000)
}

func (m *Manager) generateUniqueID() (string, error) {
	max := big.NewInt(900_000_000)
	for range 100 {
		n, err := rand.Int(rand.Reader, max)
		if err != nil {
			return "", err
		}
		candidate := fmt.Sprintf("%09d", n.Int64()+100_000_000)
		if !m.store.Exists(candidate) {
			return candidate, nil
		}
	}
	return "", errors.New("failed to generate unique 9-digit device id")
}

func randomHex(numBytes int) (string, error) {
	b := make([]byte, numBytes)
	if _, err := rand.Read(b); err != nil {
		return "", err
	}
	return hex.EncodeToString(b), nil
}
