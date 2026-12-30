package signaling

import (
	"encoding/json"
	"errors"
	"log"
	"net/http"
	"sync"
	"time"

	"github.com/gorilla/websocket"

	"netnodus/server/internal/devices"
	"netnodus/server/internal/location"
	"netnodus/server/internal/protocol"
	"netnodus/server/internal/wol"
)

var upgrader = websocket.Upgrader{
	ReadBufferSize:  4096,
	WriteBufferSize: 4096,
	CheckOrigin:     func(r *http.Request) bool { return true },
}

// Hub manages active WebSocket connections and routes signaling, location, and WoL messages.
type Hub struct {
	mu       sync.RWMutex
	clients  map[string]*client
	sessions *SessionRegistry

	devices  *devices.Manager
	location *location.Tracker
	wol      *wol.Coordinator
}

func NewHub(devs *devices.Manager) *Hub {
	h := &Hub{
		clients:  make(map[string]*client),
		sessions: NewSessionRegistry(),
		devices:  devs,
	}
	h.location = location.NewTracker(devs, h)
	h.wol = wol.NewCoordinator(devs, h)
	return h
}

func (h *Hub) IsOnline(deviceID string) bool {
	h.mu.RLock()
	defer h.mu.RUnlock()
	_, ok := h.clients[devices.NormalizeID(deviceID)]
	return ok
}

func (h *Hub) OnlineCount() int {
	h.mu.RLock()
	defer h.mu.RUnlock()
	return len(h.clients)
}

func (h *Hub) ServeWS(w http.ResponseWriter, r *http.Request) {
	conn, err := upgrader.Upgrade(w, r, nil)
	if err != nil {
		log.Printf("ws upgrade error: %v", err)
		return
	}
	c := newClient(conn)
	go c.writePump()
	go c.readPump(h.handleMessage, h.handleDisconnect)
}

func (h *Hub) sendTo(deviceID, msgType string, payload any) bool {
	h.mu.RLock()
	target, ok := h.clients[devices.NormalizeID(deviceID)]
	h.mu.RUnlock()
	if !ok {
		return false
	}
	target.sendMsg(msgType, payload)
	return true
}

func (h *Hub) sendDroppableTo(deviceID, msgType string, payload any) bool {
	h.mu.RLock()
	target, ok := h.clients[devices.NormalizeID(deviceID)]
	h.mu.RUnlock()
	if !ok {
		return false
	}
	target.sendDroppable(msgType, payload)
	return true
}

func (h *Hub) handleDisconnect(c *client) {
	if c.deviceID == "" {
		return
	}
	h.mu.Lock()
	removed := false
	if current, ok := h.clients[c.deviceID]; ok && current == c {
		delete(h.clients, c.deviceID)
		removed = true
	}
	h.mu.Unlock()

	if !removed {
		return
	}
	h.devices.MarkSeen(c.deviceID)
	log.Printf("device offline: %s (%s)", c.deviceID, c.name)

	for _, sess := range h.sessions.CloseAllFor(c.deviceID) {
		if peerID := sess.PeerOf(c.deviceID); peerID != "" {
			h.sendTo(peerID, protocol.TypeDisconnect, protocol.Disconnect{
				SessionID: sess.ID,
				Reason:    "peer_disconnected",
			})
		}
	}
}

func (h *Hub) handleMessage(c *client, raw []byte) {
	var env protocol.Envelope
	if err := json.Unmarshal(raw, &env); err != nil {
		c.sendError(protocol.ErrInvalidMessage, "malformed JSON envelope")
		return
	}

	switch env.Type {
	case protocol.TypePing:
		c.sendMsg(protocol.TypePong, nil)
		return
	case protocol.TypeRegister:
		h.onRegister(c, env.Payload)
		return
	}

	if c.deviceID == "" {
		c.sendError(protocol.ErrNotRegistered, "register device before sending other messages")
		return
	}

	switch env.Type {
	case protocol.TypeDeviceStatusRequest:
		h.onDeviceStatusRequest(c, env.Payload)
	case protocol.TypeConnectRequest:
		h.onConnectRequest(c, env.Payload)
	case protocol.TypeConnectResponse:
		h.onConnectResponse(c, env.Payload)
	case protocol.TypeSignal:
		h.onSignal(c, env.Payload)
	case protocol.TypeDisconnect:
		h.onDisconnect(c, env.Payload)
	case protocol.TypeLocationUpdate:
		h.onLocationUpdate(c, env.Payload)
	case protocol.TypeLocationRequest:
		h.onLocationRequest(c, env.Payload)
	case protocol.TypeWolRequest:
		h.onWolRequest(c, env.Payload)
	case protocol.TypeRingRequest:
		h.onRingRequest(c, env.Payload)
	default:
		c.sendError(protocol.ErrInvalidMessage, "unknown message type: "+env.Type)
	}
}

func (h *Hub) onRegister(c *client, payload json.RawMessage) {
	var req protocol.RegisterRequest
	if err := json.Unmarshal(payload, &req); err != nil {
		c.sendError(protocol.ErrInvalidMessage, "invalid register payload")
		return
	}

	dev, err := h.devices.Register(req.DeviceID, req.DeviceSecret, req.HardwareID, req.DeviceName, req.Platform, req.MacAddress)
	if err != nil {
		switch {
		case errors.Is(err, devices.ErrInvalidSecret):
			c.sendError(protocol.ErrUnauthorized, err.Error())
		case errors.Is(err, devices.ErrNotFound):
			c.sendError(protocol.ErrDeviceNotFound, err.Error())
		default:
			c.sendError(protocol.ErrInvalidMessage, err.Error())
		}
		return
	}

	h.mu.Lock()
	if old, exists := h.clients[dev.ID]; exists && old != c {
		old.deviceID = ""
		old.closeSend()
	}
	c.deviceID = dev.ID
	c.name = dev.Name
	c.platform = dev.Platform
	h.clients[dev.ID] = c
	h.mu.Unlock()

	log.Printf("device online: %s (%s / %s)", dev.ID, dev.Name, dev.Platform)
	c.sendMsg(protocol.TypeRegistered, protocol.RegisteredResponse{
		DeviceID:     dev.ID,
		DeviceSecret: dev.Secret,
		ServerTime:   time.Now().UTC(),
	})
}

func (h *Hub) onDeviceStatusRequest(c *client, payload json.RawMessage) {
	var req protocol.DeviceStatusRequest
	if err := json.Unmarshal(payload, &req); err != nil {
		c.sendError(protocol.ErrInvalidMessage, "invalid device_status_request payload")
		return
	}
	dev, err := h.devices.Get(req.TargetID)
	if err != nil {
		c.sendError(protocol.ErrDeviceNotFound, err.Error())
		return
	}
	c.sendMsg(protocol.TypeDeviceStatus, protocol.DeviceStatusResponse{
		TargetID:   dev.ID,
		Online:     h.IsOnline(dev.ID),
		DeviceName: dev.Name,
		Platform:   dev.Platform,
		MacAddress: dev.MacAddress,
		LastSeenAt: dev.LastSeenAt,
	})
}

func (h *Hub) onConnectRequest(c *client, payload json.RawMessage) {
	var req protocol.ConnectRequest
	if err := json.Unmarshal(payload, &req); err != nil {
		c.sendError(protocol.ErrInvalidMessage, "invalid connect_request payload")
		return
	}

	targetID := devices.NormalizeID(req.TargetID)
	if targetID == "" || targetID == c.deviceID {
		c.sendError(protocol.ErrInvalidTarget, "cannot connect to empty or own device id")
		return
	}
	if !h.IsOnline(targetID) {
		if !h.devices.Exists(targetID) {
			c.sendError(protocol.ErrDeviceNotFound, "target device does not exist")
		} else {
			c.sendError(protocol.ErrDeviceOffline, "target device is offline")
		}
		return
	}

	sess := h.sessions.Create(c.deviceID, targetID)
	h.sendTo(targetID, protocol.TypeIncomingConnection, protocol.IncomingConnection{
		SessionID:    sess.ID,
		FromID:       c.deviceID,
		FromName:     c.name,
		FromPlatform: c.platform,
		Password:     req.Password,
	})
}

func (h *Hub) onConnectResponse(c *client, payload json.RawMessage) {
	var resp protocol.ConnectResponse
	if err := json.Unmarshal(payload, &resp); err != nil {
		c.sendError(protocol.ErrInvalidMessage, "invalid connect_response payload")
		return
	}

	sess, err := h.sessions.Respond(c.deviceID, resp.SessionID, resp.Accepted)
	if err != nil {
		if errors.Is(err, ErrSessionNotFound) {
			c.sendError(protocol.ErrSessionNotFound, err.Error())
		} else {
			c.sendError(protocol.ErrUnauthorized, err.Error())
		}
		return
	}
	h.sendTo(sess.CallerID, protocol.TypeConnectResponse, resp)
}

func (h *Hub) onSignal(c *client, payload json.RawMessage) {
	var sig protocol.Signal
	if err := json.Unmarshal(payload, &sig); err != nil {
		c.sendError(protocol.ErrInvalidMessage, "invalid signal payload")
		return
	}

	peerID, err := h.sessions.ResolvePeer(c.deviceID, sig.SessionID)
	if err != nil {
		if errors.Is(err, ErrSessionNotFound) {
			c.sendError(protocol.ErrSessionNotFound, err.Error())
		} else {
			c.sendError(protocol.ErrUnauthorized, err.Error())
		}
		return
	}
	var sent bool
	if sig.SignalType == "frame" {
		sent = h.sendDroppableTo(peerID, protocol.TypeSignal, sig)
	} else {
		sent = h.sendTo(peerID, protocol.TypeSignal, sig)
	}
	if !sent {
		c.sendError(protocol.ErrDeviceOffline, "peer is no longer online")
	}
}

func (h *Hub) onDisconnect(c *client, payload json.RawMessage) {
	var disc protocol.Disconnect
	if err := json.Unmarshal(payload, &disc); err != nil {
		c.sendError(protocol.ErrInvalidMessage, "invalid disconnect payload")
		return
	}
	peerID, err := h.sessions.Close(c.deviceID, disc.SessionID)
	if err != nil {
		if !errors.Is(err, ErrSessionNotFound) {
			c.sendError(protocol.ErrUnauthorized, err.Error())
		}
		return
	}
	h.sendTo(peerID, protocol.TypeDisconnect, disc)
}

func (h *Hub) onLocationUpdate(c *client, payload json.RawMessage) {
	var upd protocol.LocationUpdate
	if err := json.Unmarshal(payload, &upd); err != nil {
		c.sendError(protocol.ErrInvalidMessage, "invalid location_update payload")
		return
	}
	if err := h.location.Update(c.deviceID, upd.Lat, upd.Lng, upd.Accuracy, upd.Battery); err != nil {
		c.sendError(protocol.ErrInvalidMessage, err.Error())
	}
}

func (h *Hub) onLocationRequest(c *client, payload json.RawMessage) {
	var req protocol.LocationRequest
	if err := json.Unmarshal(payload, &req); err != nil {
		c.sendError(protocol.ErrInvalidMessage, "invalid location_request payload")
		return
	}
	snap, err := h.location.Lookup(req.TargetID)
	if err != nil {
		switch {
		case errors.Is(err, devices.ErrNotFound):
			c.sendError(protocol.ErrDeviceNotFound, err.Error())
		case errors.Is(err, location.ErrNoLocation):
			c.sendError(protocol.ErrNoLocation, err.Error())
		default:
			c.sendError(protocol.ErrInvalidMessage, err.Error())
		}
		return
	}
	c.sendMsg(protocol.TypeLocationResponse, protocol.LocationResponse{
		TargetID:  snap.DeviceID,
		Online:    snap.Online,
		Lat:       snap.Location.Lat,
		Lng:       snap.Location.Lng,
		Accuracy:  snap.Location.Accuracy,
		Battery:   snap.Location.Battery,
		UpdatedAt: snap.Location.UpdatedAt,
	})
}

func (h *Hub) onWolRequest(c *client, payload json.RawMessage) {
	var req protocol.WolRequest
	if err := json.Unmarshal(payload, &req); err != nil {
		c.sendError(protocol.ErrInvalidMessage, "invalid wol_request payload")
		return
	}
	info, err := h.wol.Lookup(req.TargetID)
	if err != nil {
		c.sendError(protocol.ErrDeviceNotFound, err.Error())
		return
	}
	c.sendMsg(protocol.TypeWolInfo, protocol.WolInfo{
		TargetID:   info.DeviceID,
		MacAddress: info.MacAddress,
		Online:     info.Online,
	})
}

func (h *Hub) onRingRequest(c *client, payload json.RawMessage) {
	var req protocol.RingRequest
	if err := json.Unmarshal(payload, &req); err != nil {
		c.sendError(protocol.ErrInvalidMessage, "invalid ring_request payload")
		return
	}
	targetID := devices.NormalizeID(req.TargetID)
	if targetID == "" {
		c.sendError(protocol.ErrInvalidTarget, "empty target_id")
		return
	}
	dur := req.DurationMs
	if dur <= 0 || dur > 5000 {
		dur = 100
	}
	if !h.sendTo(targetID, protocol.TypeRingPhone, protocol.RingPhone{
		FromID:     c.deviceID,
		DurationMs: dur,
	}) {
		c.sendError(protocol.ErrDeviceOffline, "target phone is currently offline")
	}
}
