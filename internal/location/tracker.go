package location

import (
	"errors"
	"time"

	"netnodus/server/internal/devices"
)

var ErrNoLocation = errors.New("no location recorded for device")

type Presence interface {
	IsOnline(deviceID string) bool
}

type Snapshot struct {
	DeviceID string
	Online   bool
	Location devices.Location
}

// Tracker manages device geolocation updates and "Find My Device" lookups.
type Tracker struct {
	devices  *devices.Manager
	presence Presence
}

func NewTracker(devs *devices.Manager, presence Presence) *Tracker {
	return &Tracker{devices: devs, presence: presence}
}

func (t *Tracker) Update(deviceID string, lat, lng, accuracy float64, battery int) error {
	dev, err := t.devices.Get(deviceID)
	if err != nil {
		return err
	}
	now := time.Now().UTC()
	dev.LastLocation = &devices.Location{
		Lat:       lat,
		Lng:       lng,
		Accuracy:  accuracy,
		Battery:   battery,
		UpdatedAt: now,
	}
	dev.LastSeenAt = now
	return t.devices.Save(dev)
}

func (t *Tracker) Lookup(targetID string) (*Snapshot, error) {
	dev, err := t.devices.Get(targetID)
	if err != nil {
		return nil, err
	}
	if dev.LastLocation == nil {
		return nil, ErrNoLocation
	}
	return &Snapshot{
		DeviceID: dev.ID,
		Online:   t.presence.IsOnline(dev.ID),
		Location: *dev.LastLocation,
	}, nil
}
