package protocol

import (
	"encoding/json"
	"time"
)

const (
	TypeRegister            = "register"
	TypeRegistered          = "registered"
	TypePing                = "ping"
	TypePong                = "pong"
	TypeDeviceStatusRequest = "device_status_request"
	TypeDeviceStatus        = "device_status"
	TypeConnectRequest      = "connect_request"
	TypeIncomingConnection  = "incoming_connection"
	TypeConnectResponse     = "connect_response"
	TypeSignal              = "signal"
	TypeDisconnect          = "disconnect"
	TypeLocationUpdate      = "location_update"
	TypeLocationRequest     = "location_request"
	TypeLocationResponse    = "location_response"
	TypeWolRequest          = "wol_request"
	TypeWolInfo             = "wol_info"
	TypeRingRequest         = "ring_request"
	TypeRingPhone           = "ring_phone"
	TypeFlashRequest        = "flash_request"
	TypeFlashPhone          = "flash_phone"
	TypePowerRequest        = "power_request"
	TypePowerCommand        = "power_command"
	TypeError               = "error"
)

const (
	ErrInvalidMessage  = "invalid_message"
	ErrUnauthorized    = "unauthorized"
	ErrNotRegistered   = "not_registered"
	ErrDeviceNotFound  = "device_not_found"
	ErrDeviceOffline   = "device_offline"
	ErrSessionNotFound = "session_not_found"
	ErrInvalidTarget   = "invalid_target"
	ErrNoLocation      = "no_location"
)

type Envelope struct {
	Type    string          `json:"type"`
	Payload json.RawMessage `json:"payload,omitempty"`
}

func Encode(msgType string, payload any) ([]byte, error) {
	var raw json.RawMessage
	if payload != nil {
		b, err := json.Marshal(payload)
		if err != nil {
			return nil, err
		}
		raw = b
	}
	return json.Marshal(Envelope{Type: msgType, Payload: raw})
}

type RegisterRequest struct {
	DeviceID     string `json:"device_id,omitempty"`
	DeviceSecret string `json:"device_secret,omitempty"`
	HardwareID   string `json:"hardware_id,omitempty"`
	DeviceName   string `json:"device_name"`
	Platform     string `json:"platform"`
	MacAddress   string `json:"mac_address,omitempty"`
}

type RegisteredResponse struct {
	DeviceID     string    `json:"device_id"`
	DeviceSecret string    `json:"device_secret"`
	ServerTime   time.Time `json:"server_time"`
}

type DeviceStatusRequest struct {
	TargetID string `json:"target_id"`
}

type DeviceStatusResponse struct {
	TargetID   string    `json:"target_id"`
	Online     bool      `json:"online"`
	DeviceName string    `json:"device_name"`
	Platform   string    `json:"platform"`
	MacAddress string    `json:"mac_address,omitempty"`
	LastSeenAt time.Time `json:"last_seen_at"`
}

type ConnectRequest struct {
	TargetID string `json:"target_id"`
	Password string `json:"password,omitempty"`
}

type IncomingConnection struct {
	SessionID    string `json:"session_id"`
	FromID       string `json:"from_id"`
	FromName     string `json:"from_name"`
	FromPlatform string `json:"from_platform"`
	Password     string `json:"password,omitempty"`
}

type ConnectResponse struct {
	SessionID string `json:"session_id"`
	Accepted  bool   `json:"accepted"`
	Reason    string `json:"reason,omitempty"`
}

type Signal struct {
	SessionID  string          `json:"session_id"`
	SignalType string          `json:"signal_type"` // "offer" | "answer" | "ice_candidate" | "frame" | "input" | "power"
	Data       json.RawMessage `json:"data"`
}

type Disconnect struct {
	SessionID string `json:"session_id"`
	Reason    string `json:"reason,omitempty"`
}

type LocationUpdate struct {
	Lat        float64 `json:"lat"`
	Lng        float64 `json:"lng"`
	Lon        float64 `json:"lon,omitempty"`
	Accuracy   float64 `json:"accuracy,omitempty"`
	AccuracyM  float64 `json:"accuracy_m,omitempty"`
	Battery    int     `json:"battery,omitempty"`
	BatteryPct int     `json:"battery_pct,omitempty"`
}

type LocationRequest struct {
	TargetID string `json:"target_id"`
}

type LocationResponse struct {
	TargetID  string    `json:"target_id"`
	Online    bool      `json:"online"`
	Lat       float64   `json:"lat"`
	Lng       float64   `json:"lng"`
	Accuracy  float64   `json:"accuracy,omitempty"`
	Battery   int       `json:"battery,omitempty"`
	UpdatedAt time.Time `json:"updated_at"`
}

type WolRequest struct {
	TargetID string `json:"target_id"`
}

type WolInfo struct {
	TargetID   string `json:"target_id"`
	MacAddress string `json:"mac_address"`
	Online     bool   `json:"online"`
}

type RingRequest struct {
	TargetID   string `json:"target_id"`
	DurationMs int    `json:"duration_ms,omitempty"`
}

type RingPhone struct {
	FromID     string `json:"from_id"`
	DurationMs int    `json:"duration_ms"`
}

type FlashRequest struct {
	TargetID   string `json:"target_id"`
	DurationMs int    `json:"duration_ms,omitempty"`
}

type FlashPhone struct {
	FromID     string `json:"from_id"`
	DurationMs int    `json:"duration_ms"`
}

type PowerRequest struct {
	TargetID string `json:"target_id"`
	Action   string `json:"action"` // "shutdown" | "restart" | "sleep"
}

type PowerCommandMsg struct {
	FromID       string `json:"from_id"`
	FromPlatform string `json:"from_platform"`
	Action       string `json:"action"`
}

type ErrorMessage struct {
	Code    string `json:"code"`
	Message string `json:"message"`
}
