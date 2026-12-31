package dashboard

import (
	"encoding/json"
	"net/http"

	"netnodus/server/internal/devices"
	"netnodus/server/internal/location"
	"netnodus/server/internal/protocol"
	"netnodus/server/internal/signaling"
)

// FindLocationAPI handles GET /api/find?id=123456789 for the FindNodus web map.
func FindLocationAPI(devs *devices.Manager, hub *signaling.Hub) http.HandlerFunc {
	tracker := location.NewTracker(devs, hub)
	return func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		id := devices.NormalizeID(r.URL.Query().Get("id"))
		if len(id) != 9 {
			w.WriteHeader(http.StatusBadRequest)
			_ = json.NewEncoder(w).Encode(map[string]string{"error": "Введите 9-значный ID устройства"})
			return
		}
		snap, err := tracker.Lookup(id)
		if err != nil {
			w.WriteHeader(http.StatusNotFound)
			if err == location.ErrNoLocation {
				_ = json.NewEncoder(w).Encode(map[string]string{"error": "Устройство ещё не передало координаты"})
			} else {
				_ = json.NewEncoder(w).Encode(map[string]string{"error": "Устройство не найдено"})
			}
			return
		}
		_ = json.NewEncoder(w).Encode(map[string]any{
			"target_id":  snap.DeviceID,
			"online":     snap.Online,
			"lat":        snap.Location.Lat,
			"lng":        snap.Location.Lng,
			"accuracy":   snap.Location.Accuracy,
			"battery":    snap.Location.Battery,
			"updated_at": snap.Location.UpdatedAt,
		})
	}
}

// FindRingAPI handles POST /api/find/ring?id=123456789 to send a 0.1s beep from the browser.
func FindRingAPI(hub *signaling.Hub) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		id := devices.NormalizeID(r.URL.Query().Get("id"))
		if len(id) != 9 {
			w.WriteHeader(http.StatusBadRequest)
			_ = json.NewEncoder(w).Encode(map[string]string{"error": "Введите 9-значный ID устройства"})
			return
		}
		if !hub.SendRing(id, "web-find", 100) {
			w.WriteHeader(http.StatusConflict)
			_ = json.NewEncoder(w).Encode(map[string]string{"error": "Телефон сейчас не в сети"})
			return
		}
		_ = json.NewEncoder(w).Encode(map[string]any{
			"status":      "ok",
			"duration_ms": 100,
			"type":        protocol.TypeRingPhone,
		})
	}
}

// FindUIHandler serves the soft lavender-rose interactive FindNodus web map at "/find".
func FindUIHandler() http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "text/html; charset=utf-8")
		_, _ = w.Write([]byte(findHTML))
	}
}

const findHTML = `<!DOCTYPE html>
<html lang="ru">
<head>
<meta charset="UTF-8">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<title>FindNodus — Поиск устройства</title>
<link rel="stylesheet" href="https://unpkg.com/leaflet@1.9.4/dist/leaflet.css"/>
<style>
  :root {
    --bg: #14121b; --card: #1d1a27; --input: #171420; --border: #2e2940;
    --lavender: #b794f4; --rose: #f4a5c4; --text: #f5f2fa; --muted: #a69bb8;
  }
  * { box-sizing: border-box; margin: 0; padding: 0; }
  body { font-family: 'Segoe UI', system-ui, sans-serif; background: var(--bg); color: var(--text); min-height: 100vh; padding: 24px; }
  .wrap { max-width: 960px; margin: 0 auto; }
  header { display: flex; align-items: center; justify-content: space-between; padding: 16px 22px; background: var(--card); border: 1px solid var(--border); border-radius: 18px; margin-bottom: 18px; }
  .logo { font-size: 21px; font-weight: 800; background: linear-gradient(90deg, var(--lavender), var(--rose)); -webkit-background-clip: text; -webkit-text-fill-color: transparent; }
  .card { background: var(--card); border: 1px solid var(--border); border-radius: 18px; padding: 20px; margin-bottom: 18px; }
  .row { display: flex; gap: 10px; flex-wrap: wrap; }
  input { flex: 1; min-width: 200px; background: var(--input); border: 1px solid var(--border); color: var(--text); border-radius: 12px; padding: 12px 16px; font-size: 18px; font-family: Consolas, monospace; text-align: center; outline: none; }
  input:focus { border-color: var(--lavender); }
  button { border: none; border-radius: 12px; padding: 12px 20px; font-size: 14px; font-weight: 700; cursor: pointer; transition: 0.15s; }
  .btn-primary { background: linear-gradient(135deg, var(--lavender), var(--rose)); color: #14121b; }
  .btn-primary:hover { filter: brightness(1.08); }
  .btn-sec { background: #262135; color: var(--text); border: 1px solid var(--border); }
  .btn-sec:hover { border-color: var(--lavender); }
  #meta { margin-top: 14px; font-size: 14px; color: var(--muted); display: flex; gap: 16px; flex-wrap: wrap; align-items: center; }
  .pill { padding: 4px 12px; border-radius: 20px; background: rgba(183,148,244,0.16); color: var(--lavender); font-weight: 600; font-size: 13px; }
  #map { height: 460px; border-radius: 16px; border: 1px solid var(--border); overflow: hidden; }
  #msg { margin-top: 10px; font-size: 13px; color: var(--rose); min-height: 18px; }
</style>
</head>
<body>
<div class="wrap">
  <header>
    <div class="logo">FindNodus</div>
    <span style="font-size:13px;color:var(--muted)">Поиск устройств в реальном времени</span>
  </header>

  <div class="card">
    <div class="row">
      <input id="devId" placeholder="564 514 728" autocomplete="off"/>
      <button class="btn-primary" onclick="findDevice()">Найти на карте</button>
      <button class="btn-sec" onclick="ringDevice()">Сигнал (0.1 сек)</button>
    </div>
    <div id="msg"></div>
    <div id="meta"></div>
  </div>

  <div id="map"></div>
</div>
<script src="https://unpkg.com/leaflet@1.9.4/dist/leaflet.js"></script>
<script>
const map = L.map('map').setView([53.9, 27.56], 6);
L.tileLayer('https://tile.openstreetmap.org/{z}/{x}/{y}.png', {
  maxZoom: 19,
  attribution: '&copy; OpenStreetMap contributors'
}).addTo(map);
let marker = null, circle = null;

async function findDevice() {
  const id = document.getElementById('devId').value.replace(/[\s-]/g, '');
  const msg = document.getElementById('msg');
  const meta = document.getElementById('meta');
  msg.textContent = '';
  const res = await fetch('/api/find?id=' + encodeURIComponent(id));
  const d = await res.json();
  if (!res.ok) { msg.textContent = d.error || 'Ошибка поиска'; return; }

  const pos = [d.lat, d.lng];
  const osmUrl = 'https://www.openstreetmap.org/?mlat=' + d.lat.toFixed(6) + '&mlon=' + d.lng.toFixed(6) + '#map=18/' + d.lat.toFixed(6) + '/' + d.lng.toFixed(6);
  const batText = (typeof d.battery === 'number' && d.battery >= 0) ? (d.battery + '%') : '—';
  const accText = (typeof d.accuracy === 'number' && d.accuracy > 0) ? ('±' + Math.round(d.accuracy) + ' м') : '—';

  if (marker) map.removeLayer(marker);
  if (circle) map.removeLayer(circle);
  marker = L.marker(pos).addTo(map)
    .bindPopup('<b>FindNodus</b><br>Заряд: ' + batText + '<br>Точность: ' + accText + '<br><a href="' + osmUrl + '" target="_blank">Открыть в OpenStreetMap</a>')
    .openPopup();
  circle = L.circle(pos, { radius: d.accuracy || 18, color: '#b794f4', fillColor: '#f4a5c4', fillOpacity: 0.22 }).addTo(map);
  map.setView(pos, 18);

  meta.innerHTML =
    '<span class="pill">' + (d.online ? '● В сети' : '● Оффлайн') + '</span>' +
    '<span>Заряд: <b>' + batText + '</b></span>' +
    '<span>Точность: <b>' + accText + '</b></span>' +
    '<span>Координаты: <b>' + d.lat.toFixed(6) + ', ' + d.lng.toFixed(6) + '</b></span>' +
    '<a href="' + osmUrl + '" target="_blank" style="color:var(--lavender);font-weight:700;text-decoration:none;border-bottom:1px dashed var(--lavender)">Открыть в OpenStreetMap ↗</a>';
}

async function ringDevice() {
  const id = document.getElementById('devId').value.replace(/[\s-]/g, '');
  const msg = document.getElementById('msg');
  const res = await fetch('/api/find/ring?id=' + encodeURIComponent(id), { method: 'POST' });
  const d = await res.json();
  msg.textContent = res.ok ? 'Звуковой сигнал (0.1 сек) отправлен!' : (d.error || 'Не удалось отправить сигнал');
}
</script>
</body>
</html>`
