package signaling_test

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"

	"github.com/gorilla/websocket"

	"netnodus/server/internal/devices"
	"netnodus/server/internal/protocol"
	"netnodus/server/internal/signaling"
)

func newTestServer(t *testing.T) *httptest.Server {
	t.Helper()
	store, err := devices.NewFileStore("")
	if err != nil {
		t.Fatalf("NewFileStore: %v", err)
	}
	hub := signaling.NewHub(devices.NewManager(store))
	mux := http.NewServeMux()
	mux.HandleFunc("/ws", hub.ServeWS)
	srv := httptest.NewServer(mux)
	t.Cleanup(srv.Close)
	return srv
}

func dialWS(t *testing.T, srv *httptest.Server) *websocket.Conn {
	t.Helper()
	wsURL := "ws" + strings.TrimPrefix(srv.URL, "http") + "/ws"
	conn, _, err := websocket.DefaultDialer.Dial(wsURL, nil)
	if err != nil {
		t.Fatalf("dial %s: %v", wsURL, err)
	}
	t.Cleanup(func() { _ = conn.Close() })
	return conn
}

func sendMsg(t *testing.T, conn *websocket.Conn, msgType string, payload any) {
	t.Helper()
	data, err := protocol.Encode(msgType, payload)
	if err != nil {
		t.Fatalf("Encode: %v", err)
	}
	if err := conn.WriteMessage(websocket.TextMessage, data); err != nil {
		t.Fatalf("WriteMessage: %v", err)
	}
}

func readMsg(t *testing.T, conn *websocket.Conn) protocol.Envelope {
	t.Helper()
	_ = conn.SetReadDeadline(time.Now().Add(3 * time.Second))
	_, raw, err := conn.ReadMessage()
	if err != nil {
		t.Fatalf("ReadMessage: %v", err)
	}
	var env protocol.Envelope
	if err := json.Unmarshal(raw, &env); err != nil {
		t.Fatalf("Unmarshal: %v", err)
	}
	return env
}

func register(t *testing.T, conn *websocket.Conn, name, platform, mac string) protocol.RegisteredResponse {
	t.Helper()
	sendMsg(t, conn, protocol.TypeRegister, protocol.RegisterRequest{
		DeviceName: name,
		Platform:   platform,
		MacAddress: mac,
	})
	env := readMsg(t, conn)
	if env.Type != protocol.TypeRegistered {
		t.Fatalf("expected registered, got %s (%s)", env.Type, string(env.Payload))
	}
	var out protocol.RegisteredResponse
	_ = json.Unmarshal(env.Payload, &out)
	return out
}

func TestConnectSignalAndDisconnect(t *testing.T) {
	srv := newTestServer(t)
	hostConn := dialWS(t, srv)
	callerConn := dialWS(t, srv)

	host := register(t, hostConn, "Friend PC", "windows", "11:22:33:44:55:66")
	caller := register(t, callerConn, "My Phone", "android", "")

	spaced := host.DeviceID[:3] + " " + host.DeviceID[3:6] + " " + host.DeviceID[6:]
	sendMsg(t, callerConn, protocol.TypeConnectRequest, protocol.ConnectRequest{TargetID: spaced})

	incEnv := readMsg(t, hostConn)
	if incEnv.Type != protocol.TypeIncomingConnection {
		t.Fatalf("expected incoming_connection, got %s", incEnv.Type)
	}
	var inc protocol.IncomingConnection
	_ = json.Unmarshal(incEnv.Payload, &inc)
	if inc.FromID != caller.DeviceID || inc.SessionID == "" {
		t.Fatalf("unexpected incoming_connection: %+v", inc)
	}

	sendMsg(t, hostConn, protocol.TypeConnectResponse, protocol.ConnectResponse{
		SessionID: inc.SessionID,
		Accepted:  true,
	})
	if env := readMsg(t, callerConn); env.Type != protocol.TypeConnectResponse {
		t.Fatalf("expected connect_response, got %s", env.Type)
	}

	sendMsg(t, callerConn, protocol.TypeSignal, protocol.Signal{
		SessionID:  inc.SessionID,
		SignalType: "offer",
		Data:       json.RawMessage(`{"sdp":"test-offer"}`),
	})
	if env := readMsg(t, hostConn); env.Type != protocol.TypeSignal {
		t.Fatalf("expected signal, got %s", env.Type)
	}

	sendMsg(t, callerConn, protocol.TypeDisconnect, protocol.Disconnect{
		SessionID: inc.SessionID,
		Reason:    "user_closed",
	})
	if env := readMsg(t, hostConn); env.Type != protocol.TypeDisconnect {
		t.Fatalf("expected disconnect, got %s", env.Type)
	}
}

func TestLocationAndWol(t *testing.T) {
	srv := newTestServer(t)
	pcConn := dialWS(t, srv)
	phoneConn := dialWS(t, srv)

	pc := register(t, pcConn, "Home PC", "windows", "AA:BB:CC:11:22:33")
	phone := register(t, phoneConn, "Pixel", "android", "")

	sendMsg(t, phoneConn, protocol.TypeLocationUpdate, protocol.LocationUpdate{
		Lat:      55.7558,
		Lng:      37.6173,
		Accuracy: 9.0,
		Battery:  81,
	})
	time.Sleep(50 * time.Millisecond)

	sendMsg(t, pcConn, protocol.TypeLocationRequest, protocol.LocationRequest{TargetID: phone.DeviceID})
	locEnv := readMsg(t, pcConn)
	if locEnv.Type != protocol.TypeLocationResponse {
		t.Fatalf("expected location_response, got %s (%s)", locEnv.Type, string(locEnv.Payload))
	}
	var loc protocol.LocationResponse
	_ = json.Unmarshal(locEnv.Payload, &loc)
	if !loc.Online || loc.Lat != 55.7558 || loc.Battery != 81 {
		t.Fatalf("unexpected location: %+v", loc)
	}

	sendMsg(t, phoneConn, protocol.TypeWolRequest, protocol.WolRequest{TargetID: pc.DeviceID})
	wolEnv := readMsg(t, phoneConn)
	if wolEnv.Type != protocol.TypeWolInfo {
		t.Fatalf("expected wol_info, got %s", wolEnv.Type)
	}
	var w protocol.WolInfo
	_ = json.Unmarshal(wolEnv.Payload, &w)
	if w.MacAddress != "AA:BB:CC:11:22:33" || !w.Online {
		t.Fatalf("unexpected wol_info: %+v", w)
	}

	// Check device_status while PC is online.
	sendMsg(t, phoneConn, protocol.TypeDeviceStatusRequest, protocol.DeviceStatusRequest{TargetID: pc.DeviceID})
	stEnv := readMsg(t, phoneConn)
	if stEnv.Type != protocol.TypeDeviceStatus {
		t.Fatalf("expected device_status, got %s", stEnv.Type)
	}
	var st protocol.DeviceStatusResponse
	_ = json.Unmarshal(stEnv.Payload, &st)
	if !st.Online || st.TargetID != pc.DeviceID || st.MacAddress != "AA:BB:CC:11:22:33" {
		t.Fatalf("unexpected online device_status: %+v", st)
	}

	// Close PC connection and verify device_status reports offline.
	_ = pcConn.Close()
	time.Sleep(50 * time.Millisecond)

	sendMsg(t, phoneConn, protocol.TypeDeviceStatusRequest, protocol.DeviceStatusRequest{TargetID: pc.DeviceID})
	stOffEnv := readMsg(t, phoneConn)
	var stOff protocol.DeviceStatusResponse
	_ = json.Unmarshal(stOffEnv.Payload, &stOff)
	if stOff.Online {
		t.Fatalf("expected PC to be offline after disconnect, got %+v", stOff)
	}
}
