package signaling

import (
	"log"
	"sync"
	"time"

	"github.com/gorilla/websocket"

	"netnodus/server/internal/protocol"
)

const (
	writeWait      = 20 * time.Second
	pongWait       = 90 * time.Second
	pingPeriod     = 25 * time.Second
	maxMessageSize = 8 * 1024 * 1024 // 8 MB for native high-resolution frames
	sendBufferSize = 128
)

type client struct {
	conn        *websocket.Conn
	send        chan []byte
	deviceID    string
	name        string
	platform    string
	macAddress  string
	remoteIP    string
	connectedAt time.Time
	closeMu     sync.Mutex
	closed      bool
}

func newClient(conn *websocket.Conn, remoteIP string) *client {
	return &client{
		conn:        conn,
		send:        make(chan []byte, sendBufferSize),
		remoteIP:    remoteIP,
		connectedAt: time.Now().UTC(),
	}
}

func (c *client) sendMsg(msgType string, payload any) {
	data, err := protocol.Encode(msgType, payload)
	if err != nil {
		log.Printf("encode %s error: %v", msgType, err)
		return
	}
	c.enqueue(data, false)
}

// sendDroppable is used for high-frequency video frames: if the client's send buffer
// is full due to a brief Wi-Fi hiccup, drop the stale frame instead of disconnecting the client!
func (c *client) sendDroppable(msgType string, payload any) {
	data, err := protocol.Encode(msgType, payload)
	if err != nil {
		return
	}
	c.enqueue(data, true)
}

func (c *client) sendError(code, msg string) {
	c.sendMsg(protocol.TypeError, protocol.ErrorMessage{Code: code, Message: msg})
}

func (c *client) enqueue(data []byte, droppable bool) {
	c.closeMu.Lock()
	defer c.closeMu.Unlock()
	if c.closed {
		return
	}
	select {
	case c.send <- data:
	default:
		if droppable {
			// Drop stale frame silently — keep the WebSocket connection alive!
			return
		}
		// For control messages, evict one old queued item and push the control message.
		select {
		case <-c.send:
		default:
		}
		select {
		case c.send <- data:
		default:
		}
	}
}

func (c *client) closeSend() {
	c.closeMu.Lock()
	defer c.closeMu.Unlock()
	if !c.closed {
		c.closed = true
		close(c.send)
	}
}

func (c *client) readPump(onMessage func(*client, []byte), onClose func(*client)) {
	defer func() {
		onClose(c)
		c.closeSend()
		_ = c.conn.Close()
	}()

	c.conn.SetReadLimit(maxMessageSize)
	_ = c.conn.SetReadDeadline(time.Now().Add(pongWait))
	c.conn.SetPongHandler(func(string) error {
		_ = c.conn.SetReadDeadline(time.Now().Add(pongWait))
		return nil
	})

	for {
		_, raw, err := c.conn.ReadMessage()
		if err != nil {
			if websocket.IsUnexpectedCloseError(err, websocket.CloseGoingAway, websocket.CloseNormalClosure) {
				log.Printf("ws read error (device=%s): %v", c.deviceID, err)
			}
			return
		}
		_ = c.conn.SetReadDeadline(time.Now().Add(pongWait))
		onMessage(c, raw)
	}
}

func (c *client) writePump() {
	ticker := time.NewTicker(pingPeriod)
	defer func() {
		ticker.Stop()
		_ = c.conn.Close()
	}()

	for {
		select {
		case msg, ok := <-c.send:
			_ = c.conn.SetWriteDeadline(time.Now().Add(writeWait))
			if !ok {
				_ = c.conn.WriteMessage(websocket.CloseMessage, []byte{})
				return
			}
			if err := c.conn.WriteMessage(websocket.TextMessage, msg); err != nil {
				return
			}
		case <-ticker.C:
			_ = c.conn.SetWriteDeadline(time.Now().Add(writeWait))
			if err := c.conn.WriteMessage(websocket.PingMessage, nil); err != nil {
				return
			}
		}
	}
}
