package signaling

import (
	"log"
	"net"
	"sync"
	"time"

	"github.com/gorilla/websocket"

	"netnodus/server/internal/protocol"
)

const (
	writeWait          = 20 * time.Second
	pongWait           = 90 * time.Second
	pingPeriod         = 25 * time.Second
	maxMessageSize     = 8 * 1024 * 1024 // 8 MB
	priorityBufferSize = 64
	frameBufferSize    = 1 // Latest-frame-only: zero video bufferbloat!
)

type client struct {
	conn         *websocket.Conn
	prioritySend chan []byte // Input (clicks, mouse, keys) & control messages — ALWAYS sent first
	frameSend    chan []byte // Video frames — latest-frame-only, evicts stale frames
	done         chan struct{}
	deviceID     string
	name         string
	platform     string
	macAddress   string
	remoteIP     string
	connectedAt  time.Time
	closeMu      sync.Mutex
	closed       bool
}

func newClient(conn *websocket.Conn, remoteIP string) *client {
	if tcp, ok := conn.NetConn().(*net.TCPConn); ok {
		_ = tcp.SetNoDelay(true)
	}
	return &client{
		conn:         conn,
		prioritySend: make(chan []byte, priorityBufferSize),
		frameSend:    make(chan []byte, frameBufferSize),
		done:         make(chan struct{}),
		remoteIP:     remoteIP,
		connectedAt:  time.Now().UTC(),
	}
}

func (c *client) sendMsg(msgType string, payload any) {
	data, err := protocol.Encode(msgType, payload)
	if err != nil {
		log.Printf("encode %s error: %v", msgType, err)
		return
	}
	c.enqueuePriority(data)
}

// sendDroppable queues a video frame in a 1-slot buffer, evicting any older unsent frame
// so viewers always receive the freshest frame with minimal latency and zero click delay.
func (c *client) sendDroppable(msgType string, payload any) {
	data, err := protocol.Encode(msgType, payload)
	if err != nil {
		return
	}
	c.enqueueFrame(data)
}

func (c *client) sendError(code, msg string) {
	c.sendMsg(protocol.TypeError, protocol.ErrorMessage{Code: code, Message: msg})
}

func (c *client) enqueuePriority(data []byte) {
	c.closeMu.Lock()
	defer c.closeMu.Unlock()
	if c.closed {
		return
	}
	select {
	case c.prioritySend <- data:
	default:
		select {
		case <-c.prioritySend:
		default:
		}
		select {
		case c.prioritySend <- data:
		default:
		}
	}
}

func (c *client) enqueueFrame(data []byte) {
	c.closeMu.Lock()
	defer c.closeMu.Unlock()
	if c.closed {
		return
	}
	// Replace any older unsent frame with this fresher one.
	select {
	case <-c.frameSend:
	default:
	}
	select {
	case c.frameSend <- data:
	default:
	}
}

func (c *client) closeSend() {
	c.closeMu.Lock()
	defer c.closeMu.Unlock()
	if !c.closed {
		c.closed = true
		close(c.done)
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
		return c.conn.SetReadDeadline(time.Now().Add(pongWait))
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

	writeText := func(msg []byte) bool {
		_ = c.conn.SetWriteDeadline(time.Now().Add(writeWait))
		return c.conn.WriteMessage(websocket.TextMessage, msg) == nil
	}

	for {
		// Always drain high-priority input/control messages BEFORE sending any video frame.
		select {
		case <-c.done:
			_ = c.conn.SetWriteDeadline(time.Now().Add(writeWait))
			_ = c.conn.WriteMessage(websocket.CloseMessage, []byte{})
			return
		case msg := <-c.prioritySend:
			if !writeText(msg) {
				return
			}
			continue
		default:
		}

		select {
		case <-c.done:
			_ = c.conn.SetWriteDeadline(time.Now().Add(writeWait))
			_ = c.conn.WriteMessage(websocket.CloseMessage, []byte{})
			return
		case msg := <-c.prioritySend:
			if !writeText(msg) {
				return
			}
		case frame := <-c.frameSend:
			if !writeText(frame) {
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
