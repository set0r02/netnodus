package wol

import "netnodus/server/internal/devices"

type Presence interface {
	IsOnline(deviceID string) bool
}

type TargetInfo struct {
	DeviceID   string
	MacAddress string
	Online     bool
}

// Coordinator resolves Wake-on-LAN metadata for registered PCs.
type Coordinator struct {
	devices  *devices.Manager
	presence Presence
}

func NewCoordinator(devs *devices.Manager, presence Presence) *Coordinator {
	return &Coordinator{devices: devs, presence: presence}
}

func (c *Coordinator) Lookup(targetID string) (*TargetInfo, error) {
	dev, err := c.devices.Get(targetID)
	if err != nil {
		return nil, err
	}
	return &TargetInfo{
		DeviceID:   dev.ID,
		MacAddress: dev.MacAddress,
		Online:     c.presence.IsOnline(dev.ID),
	}, nil
}
