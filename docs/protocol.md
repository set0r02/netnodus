# Протокол NetNodus (v1)

Все клиенты (ПК на Rust и телефон на Flutter) подключаются к серверу по WebSocket (`ws://<host>:8080/ws` или `wss://...`) и обмениваются JSON-сообщениями в единой обёртке (envelope).

## Базовый формат сообщения

```json
{
  "type": "register",
  "payload": {}
}
```

---

## 1. Регистрация устройства и получение 9-значного ID

### Клиент → Сервер (`register`)
При первом запуске `device_id` и `device_secret` не передаются — сервер сгенерирует их сам. При повторных запусках клиент передаёт сохранённые `device_id` и `device_secret`, чтобы сохранить свой постоянный 9-значный код.

```json
{
  "type": "register",
  "payload": {
    "device_id": "482915307",
    "device_secret": "hex-secret-token",
    "device_name": "Home PC",
    "platform": "windows",
    "mac_address": "AA:BB:CC:DD:EE:FF"
  }
}
```

### Сервер → Клиент (`registered`)
```json
{
  "type": "registered",
  "payload": {
    "device_id": "482915307",
    "device_secret": "hex-secret-token",
    "server_time": "2026-12-30T22:05:00Z"
  }
}
```

---

## 2. Подключение по 9-значному коду (ПК → ПК или Телефон → ПК)

### Инициатор → Сервер (`connect_request`)
```json
{
  "type": "connect_request",
  "payload": {
    "target_id": "918273645",
    "password": ""
  }
}
```

### Сервер → Хост (`incoming_connection`)
```json
{
  "type": "incoming_connection",
  "payload": {
    "session_id": "sess_abc123",
    "from_id": "482915307",
    "from_name": "My Phone",
    "from_platform": "android",
    "password": ""
  }
}
```

### Хост → Сервер (`connect_response`) → Сервер → Инициатор (`connect_response`)
```json
{
  "type": "connect_response",
  "payload": {
    "session_id": "sess_abc123",
    "accepted": true,
    "reason": ""
  }
}
```

---

## 3. WebRTC-сигналинг (после `accepted: true`)

Обе стороны обмениваются `offer`, `answer` и `ice_candidate` через сервер, пока не установят прямое P2P-соединение.

```json
{
  "type": "signal",
  "payload": {
    "session_id": "sess_abc123",
    "signal_type": "offer",
    "data": { "sdp": "..." }
  }
}
```

### Завершение сессии (`disconnect`)
```json
{
  "type": "disconnect",
  "payload": {
    "session_id": "sess_abc123",
    "reason": "user_closed"
  }
}
```

---

## 4. Геолокация (поиск устройства)

### Телефон → Сервер (`location_update`)
```json
{
  "type": "location_update",
  "payload": {
    "lat": 55.7558,
    "lng": 37.6173,
    "accuracy": 12.5,
    "battery": 78
  }
}
```

### ПК → Сервер (`location_request`)
```json
{
  "type": "location_request",
  "payload": {
    "target_id": "112233445"
  }
}
```

### Сервер → ПК (`location_response`)
```json
{
  "type": "location_response",
  "payload": {
    "target_id": "112233445",
    "online": true,
    "lat": 55.7558,
    "lng": 37.6173,
    "accuracy": 12.5,
    "battery": 78,
    "updated_at": "2026-12-30T22:05:00Z"
  }
}
```

---

## 5. Wake-on-LAN (`wol_request` / `wol_info`)

### Телефон → Сервер (`wol_request`)
Запрашивает данные для пробуждения выключенного ПК по его `target_id`.
```json
{
  "type": "wol_request",
  "payload": {
    "target_id": "482915307"
  }
}
```

### Сервер → Телефон (`wol_info`)
Возвращает сохранённый MAC-адрес целевого ПК (для отправки Magic Packet в локальной сети; позже сюда добавится ретрансляция через домашний шлюз).
```json
{
  "type": "wol_info",
  "payload": {
    "target_id": "482915307",
    "mac_address": "AA:BB:CC:DD:EE:FF",
    "online": false
  }
}
```

---

## 6. Heartbeat и ошибки

- `ping` → `pong`
- `error`:
```json
{
  "type": "error",
  "payload": {
    "code": "device_offline",
    "message": "Target device is currently offline"
  }
}
```
