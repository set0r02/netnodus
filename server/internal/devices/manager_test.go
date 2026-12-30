package devices_test

import (
	"path/filepath"
	"testing"

	"netnodus/server/internal/devices"
)

func TestManagerImmutableHardwareIDAndPersist(t *testing.T) {
	dataFile := filepath.Join(t.TempDir(), "devices.json")
	store, err := devices.NewFileStore(dataFile)
	if err != nil {
		t.Fatalf("NewFileStore: %v", err)
	}
	mgr := devices.NewManager(store)

	hwID := "sha256_pc_hardware_fingerprint_01"
	dev, err := mgr.Register("", "", hwID, "Gaming PC", "windows", "aa:bb:cc:dd:ee:ff")
	if err != nil {
		t.Fatalf("Register: %v", err)
	}
	if len(dev.ID) != 9 || dev.Secret == "" || dev.MacAddress != "AA:BB:CC:DD:EE:FF" {
		t.Fatalf("unexpected device: %+v", dev)
	}

	// Reinstalling app (no device_id, no secret, same hardware_id) MUST return the exact same immutable 9-digit ID.
	reinstalled, err := mgr.Register("", "", hwID, "Gaming PC Reinstalled", "windows", "")
	if err != nil {
		t.Fatalf("reinstall register by hardware_id failed: %v", err)
	}
	if reinstalled.ID != dev.ID {
		t.Fatalf("expected immutable ID %s, got %s", dev.ID, reinstalled.ID)
	}

	// Attempting to spoof a different device_id for the same hardware_id must fail.
	if _, err := mgr.Register("999999999", dev.Secret, hwID, "Spoof", "windows", ""); err != devices.ErrInvalidSecret {
		t.Fatalf("expected ErrInvalidSecret when spoofing ID, got %v", err)
	}

	// Wrong secret must fail.
	if _, err := mgr.Register(dev.ID, "wrong", hwID, "Evil", "linux", ""); err != devices.ErrInvalidSecret {
		t.Fatalf("expected ErrInvalidSecret, got %v", err)
	}

	// Reload from disk and verify hardware_id persistence.
	reloaded, err := devices.NewFileStore(dataFile)
	if err != nil {
		t.Fatalf("reload: %v", err)
	}
	got, err := reloaded.FindByHardwareID(hwID)
	if err != nil || got.ID != dev.ID || got.MacAddress != "AA:BB:CC:DD:EE:FF" {
		t.Fatalf("persisted mismatch: got=%+v err=%v", got, err)
	}
}
