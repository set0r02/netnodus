package devices

import (
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"sync"
)

// Store defines persistence operations for registered devices.
type Store interface {
	Get(id string) (*Device, error)
	FindByHardwareID(hardwareID string) (*Device, error)
	Exists(id string) bool
	Save(dev *Device) error
	Count() int
}

// FileStore persists devices to a JSON file (or stays in-memory if path is empty).
type FileStore struct {
	mu      sync.RWMutex
	devices map[string]*Device
	path    string
}

func NewFileStore(path string) (*FileStore, error) {
	s := &FileStore{
		devices: make(map[string]*Device),
		path:    path,
	}
	if path != "" {
		if err := s.load(); err != nil {
			return nil, err
		}
	}
	return s, nil
}

func (s *FileStore) Get(id string) (*Device, error) {
	s.mu.RLock()
	defer s.mu.RUnlock()

	dev, ok := s.devices[NormalizeID(id)]
	if !ok {
		return nil, ErrNotFound
	}
	return clone(dev), nil
}

func (s *FileStore) FindByHardwareID(hardwareID string) (*Device, error) {
	if hardwareID == "" {
		return nil, ErrNotFound
	}
	s.mu.RLock()
	defer s.mu.RUnlock()

	for _, dev := range s.devices {
		if dev.HardwareID != "" && dev.HardwareID == hardwareID {
			return clone(dev), nil
		}
	}
	return nil, ErrNotFound
}

func (s *FileStore) Exists(id string) bool {
	s.mu.RLock()
	defer s.mu.RUnlock()
	_, ok := s.devices[NormalizeID(id)]
	return ok
}

func (s *FileStore) Save(dev *Device) error {
	s.mu.Lock()
	defer s.mu.Unlock()

	s.devices[dev.ID] = clone(dev)
	return s.flushLocked()
}

func (s *FileStore) Count() int {
	s.mu.RLock()
	defer s.mu.RUnlock()
	return len(s.devices)
}

func (s *FileStore) load() error {
	raw, err := os.ReadFile(s.path)
	if err != nil {
		if errors.Is(err, os.ErrNotExist) {
			return nil
		}
		return err
	}
	if len(raw) == 0 {
		return nil
	}
	var loaded map[string]*Device
	if err := json.Unmarshal(raw, &loaded); err != nil {
		return fmt.Errorf("parse %s: %w", s.path, err)
	}
	if loaded != nil {
		s.devices = loaded
	}
	return nil
}

func (s *FileStore) flushLocked() error {
	if s.path == "" {
		return nil
	}
	if err := os.MkdirAll(filepath.Dir(s.path), 0o755); err != nil {
		return err
	}
	data, err := json.MarshalIndent(s.devices, "", "  ")
	if err != nil {
		return err
	}
	tmp := s.path + ".tmp"
	if err := os.WriteFile(tmp, data, 0o600); err != nil {
		return err
	}
	return os.Rename(tmp, s.path)
}

func clone(d *Device) *Device {
	cp := *d
	if d.LastLocation != nil {
		loc := *d.LastLocation
		cp.LastLocation = &loc
	}
	return &cp
}
