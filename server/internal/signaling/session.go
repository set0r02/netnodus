package signaling

import (
	"crypto/rand"
	"encoding/hex"
	"errors"
	"sync"
	"time"
)

var (
	ErrSessionNotFound    = errors.New("session not found")
	ErrSessionNotAccepted = errors.New("session has not been accepted yet")
	ErrUnauthorized       = errors.New("unauthorized action for this session")
)

// Session represents an active or pending pairing between a viewer (caller) and a host PC.
type Session struct {
	ID        string
	CallerID  string
	HostID    string
	Accepted  bool
	CreatedAt time.Time
}

func (s *Session) PeerOf(deviceID string) string {
	switch deviceID {
	case s.CallerID:
		return s.HostID
	case s.HostID:
		return s.CallerID
	default:
		return ""
	}
}

// SessionRegistry tracks active signaling sessions in memory.
type SessionRegistry struct {
	mu       sync.RWMutex
	sessions map[string]*Session
}

func NewSessionRegistry() *SessionRegistry {
	return &SessionRegistry{sessions: make(map[string]*Session)}
}

func (r *SessionRegistry) Create(callerID, hostID string) *Session {
	b := make([]byte, 12)
	_, _ = rand.Read(b)
	sess := &Session{
		ID:        "sess_" + hex.EncodeToString(b),
		CallerID:  callerID,
		HostID:    hostID,
		Accepted:  false,
		CreatedAt: time.Now().UTC(),
	}
	r.mu.Lock()
	r.sessions[sess.ID] = sess
	r.mu.Unlock()
	cp := *sess
	return &cp
}

func (r *SessionRegistry) Respond(hostID, sessionID string, accepted bool) (*Session, error) {
	r.mu.Lock()
	defer r.mu.Unlock()

	sess, ok := r.sessions[sessionID]
	if !ok {
		return nil, ErrSessionNotFound
	}
	if sess.HostID != hostID {
		return nil, ErrUnauthorized
	}
	if accepted {
		sess.Accepted = true
	} else {
		delete(r.sessions, sessionID)
	}
	cp := *sess
	return &cp, nil
}

func (r *SessionRegistry) ResolvePeer(senderID, sessionID string) (string, error) {
	r.mu.RLock()
	defer r.mu.RUnlock()

	sess, ok := r.sessions[sessionID]
	if !ok {
		return "", ErrSessionNotFound
	}
	if !sess.Accepted {
		return "", ErrSessionNotAccepted
	}
	peerID := sess.PeerOf(senderID)
	if peerID == "" {
		return "", ErrUnauthorized
	}
	return peerID, nil
}

func (r *SessionRegistry) Close(actorID, sessionID string) (string, error) {
	r.mu.Lock()
	defer r.mu.Unlock()

	sess, ok := r.sessions[sessionID]
	if !ok {
		return "", ErrSessionNotFound
	}
	peerID := sess.PeerOf(actorID)
	if peerID == "" {
		return "", ErrUnauthorized
	}
	delete(r.sessions, sessionID)
	return peerID, nil
}

func (r *SessionRegistry) CloseAllFor(deviceID string) []*Session {
	r.mu.Lock()
	defer r.mu.Unlock()

	var removed []*Session
	for id, sess := range r.sessions {
		if sess.CallerID == deviceID || sess.HostID == deviceID {
			cp := *sess
			removed = append(removed, &cp)
			delete(r.sessions, id)
		}
	}
	return removed
}
