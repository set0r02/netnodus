package dashboard

import (
	"encoding/json"
	"net/http"
	"time"

	"netnodus/server/internal/devices"
	"netnodus/server/internal/signaling"
)

type ServerInfo struct {
	StartedAt  time.Time
	ListenAddr string
	LanIPs     []string
}

type apiResponse struct {
	Status            string                       `json:"status"`
	StartedAt         time.Time                    `json:"started_at"`
	UptimeSeconds     int64                        `json:"uptime_seconds"`
	ListenAddr        string                       `json:"listen_addr"`
	LanIPs            []string                     `json:"lan_ips"`
	RegisteredDevices int                          `json:"registered_devices"`
	OnlineDevices     []signaling.OnlineDeviceInfo `json:"online_devices"`
	Connections       []signaling.ConnectionRecord `json:"connections"`
}

// APIHandler serves live JSON telemetry for the server dashboard.
func APIHandler(info ServerInfo, hub *signaling.Hub, devs *devices.Manager) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode(apiResponse{
			Status:            "ok",
			StartedAt:         info.StartedAt,
			UptimeSeconds:     int64(time.Since(info.StartedAt).Seconds()),
			ListenAddr:        info.ListenAddr,
			LanIPs:            info.LanIPs,
			RegisteredDevices: devs.Count(),
			OnlineDevices:     hub.OnlineDevices(),
			Connections:       hub.ConnectionHistory(),
		})
	}
}

// UIHandler serves the unified dark Web UI admin dashboard at "/admin".
func UIHandler() http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/" && r.URL.Path != "/admin" {
			http.NotFound(w, r)
			return
		}
		w.Header().Set("Content-Type", "text/html; charset=utf-8")
		_, _ = w.Write([]byte(dashboardHTML))
	}
}

const dashboardHTML = `<!DOCTYPE html>
<html lang="ru">
<head>
<meta charset="UTF-8">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<title>NetNodus Server — Панель управления</title>
<style>
  :root {
    --bg: #0f1117; --card: #161a23; --input: #11141c; --border: #272d3b;
    --accent: #10b981; --text: #f1f5f9; --muted: #94a3b8; --danger: #ef4444; --warn: #f59e0b;
  }
  * { box-sizing: border-box; margin: 0; padding: 0; }
  body { font-family: 'Segoe UI', system-ui, -apple-system, sans-serif; background: var(--bg); color: var(--text); padding: 24px; }
  .wrap { max-width: 1180px; margin: 0 auto; }
  header { display: flex; align-items: center; justify-content: space-between; margin-bottom: 22px; padding: 16px 22px; background: var(--card); border: 1px solid var(--border); border-radius: 14px; }
  .brand { display: flex; align-items: center; gap: 12px; font-size: 20px; font-weight: 700; }
  .pill { font-size: 12px; font-weight: 600; padding: 4px 12px; border-radius: 20px; background: rgba(16,185,129,0.14); color: var(--accent); border: 1px solid rgba(16,185,129,0.4); }
  .grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(210px, 1fr)); gap: 14px; margin-bottom: 22px; }
  .stat { background: var(--card); border: 1px solid var(--border); border-radius: 14px; padding: 18px 20px; }
  .stat-label { font-size: 12px; color: var(--muted); margin-bottom: 6px; }
  .stat-val { font-size: 26px; font-weight: 700; font-family: Consolas, monospace; }
  .stat-val.green { color: var(--accent); }
  .card { background: var(--card); border: 1px solid var(--border); border-radius: 14px; padding: 20px; margin-bottom: 18px; overflow-x: auto; }
  .card h2 { font-size: 16px; margin-bottom: 14px; font-weight: 700; }
  .urls { display: flex; flex-wrap: wrap; gap: 10px; }
  .url-chip { background: var(--input); border: 1px solid var(--border); border-radius: 10px; padding: 8px 14px; font-family: Consolas, monospace; font-size: 13px; color: var(--accent); }
  table { width: 100%; border-collapse: collapse; font-size: 13px; }
  th { text-align: left; color: var(--muted); font-weight: 600; padding: 10px 12px; border-bottom: 1px solid var(--border); }
  td { padding: 10px 12px; border-bottom: 1px solid rgba(39,45,59,0.5); vertical-align: middle; }
  .mono { font-family: Consolas, monospace; }
  .badge { display: inline-block; padding: 3px 9px; border-radius: 8px; font-size: 11px; font-weight: 600; }
  .b-active { background: rgba(16,185,129,0.16); color: var(--accent); }
  .b-pending { background: rgba(245,158,11,0.16); color: var(--warn); }
  .b-ended { background: rgba(148,163,184,0.14); color: var(--muted); }
  .b-rejected { background: rgba(239,68,68,0.16); color: var(--danger); }
  .empty { color: var(--muted); padding: 18px 0; text-align: center; font-size: 13px; }
  .row { display: flex; gap: 10px; flex-wrap: wrap; align-items: center; }
  input { flex: 1; min-width: 160px; background: #10151e; border: 1px solid var(--border); color: var(--text); border-radius: 10px; padding: 10px 13px; font-size: 13.5px; outline: none; }
  input:focus { border-color: var(--accent); }
  button { border: none; border-radius: 10px; padding: 10px 16px; font-size: 13px; font-weight: 700; cursor: pointer; }
  .btn-primary { background: var(--accent); color: #09130f; }
  .btn-ghost { background: #1e2633; color: var(--text); border: 1px solid var(--border); }
  .msg { margin-top: 8px; font-size: 12.5px; min-height: 16px; color: var(--accent); }
  .card-head { display: flex; justify-content: space-between; align-items: center; gap: 8px; flex-wrap: wrap; margin-bottom: 12px; }
</style>
</head>
<body>
<div class="wrap">
  <header>
    <div class="brand">
      <span>NetNodus Admin</span>
      <span class="pill" id="srv-status">● Онлайн</span>
    </div>
    <div class="mono" style="font-size:13px;color:var(--muted)" id="uptime">Uptime: 0s</div>
  </header>

  <div class="grid">
    <div class="stat"><div class="stat-label">Онлайн устройств</div><div class="stat-val green" id="cnt-online">0</div></div>
    <div class="stat"><div class="stat-label">Всего зарегистрировано</div><div class="stat-val" id="cnt-reg">0</div></div>
    <div class="stat"><div class="stat-label">Активных сессий</div><div class="stat-val green" id="cnt-active">0</div></div>
    <div class="stat"><div class="stat-label">Порт сервера</div><div class="stat-val" id="port">:8080</div></div>
  </div>

  <div class="card">
    <h2>Адреса для подключения устройств</h2>
    <div class="urls" id="urls"></div>
  </div>

  <div class="card">
    <h2>Онлайн устройства</h2>
    <table>
      <thead><tr><th>ID</th><th>Имя</th><th>Платформа</th><th>IP-адрес</th><th>MAC-адрес</th><th>Подключён</th></tr></thead>
      <tbody id="tbl-online"></tbody>
    </table>
  </div>

  <div class="card">
    <h2>Журнал подключений (Телефон → ПК и ПК ↔ ПК)</h2>
    <table>
      <thead><tr><th>Время</th><th>Кто подключился (ID / IP / Платформа)</th><th>К кому подключился (ID / IP / MAC)</th><th>Статус</th></tr></thead>
      <tbody id="tbl-conns"></tbody>
    </table>
  </div>

  <div class="card">
    <div class="card-head">
      <h2 style="margin:0;">Обновление Android (NetNodus.apk)</h2>
      <span id="andBadge" class="pill">Не загружено</span>
    </div>
    <div class="row">
      <input id="andVer" placeholder="Версия, например 0.2.2" style="max-width:190px;"/>
      <input id="andNotes" placeholder="Описание изменений"/>
      <input id="andFile" type="file" accept=".apk" style="max-width:240px;"/>
      <button class="btn-primary" onclick="uploadRel('android')">Опубликовать APK</button>
    </div>
    <div id="andMsg" class="msg"></div>
  </div>

  <div class="card">
    <div class="card-head">
      <h2 style="margin:0;">Обновление Windows ПК (NetNodus-Desktop.exe)</h2>
      <span id="deskBadge" class="pill">Не загружено</span>
    </div>
    <div class="row">
      <input id="deskVer" placeholder="Версия, например 0.2.2" style="max-width:190px;"/>
      <input id="deskNotes" placeholder="Описание изменений"/>
      <input id="deskFile" type="file" accept=".exe" style="max-width:240px;"/>
      <button class="btn-primary" onclick="uploadRel('desktop')">Опубликовать EXE</button>
    </div>
    <div id="deskMsg" class="msg"></div>
  </div>

  <div class="card">
    <div class="card-head">
      <h2 style="margin:0;">Перенос на другой сервер (перенаправление)</h2>
      <span id="redBadge" class="pill">Текущий сервер активен</span>
    </div>
    <div class="row">
      <input id="redUrl" placeholder="wss://new-domain.com/ws или 1.2.3.4:8080"/>
      <button class="btn-primary" onclick="saveRedirect()">Перенаправить</button>
      <button class="btn-ghost" onclick="clearRedirect()">Сбросить</button>
    </div>
    <div id="redMsg" class="msg"></div>
  </div>
</div>
<script>
function fmtId(id){ return id && id.length===9 ? id.slice(0,3)+' '+id.slice(3,6)+' '+id.slice(6) : (id||'-'); }
function fmtTime(iso){ if(!iso) return '-'; return new Date(iso).toLocaleString('ru-RU'); }
function fmtUp(s){ const h=Math.floor(s/3600), m=Math.floor((s%3600)/60), sec=s%60; return 'Uptime: '+h+'ч '+m+'м '+sec+'с'; }

async function refresh(){
  try {
    const r = await fetch('/api/dashboard');
    const d = await r.json();
    document.getElementById('uptime').textContent = fmtUp(d.uptime_seconds||0);
    document.getElementById('cnt-online').textContent = (d.online_devices||[]).length;
    document.getElementById('cnt-reg').textContent = d.registered_devices||0;
    document.getElementById('port').textContent = d.listen_addr||':8080';
    const activeCnt = (d.connections||[]).filter(c=>c.status==='active').length;
    document.getElementById('cnt-active').textContent = activeCnt;

    const p = (d.listen_addr||':8080').split(':').pop();
    const urls = ['ws://127.0.0.1:'+p+'/ws'].concat((d.lan_ips||[]).map(ip=>'ws://'+ip+':'+p+'/ws'));
    document.getElementById('urls').innerHTML = urls.map(u=>'<div class="url-chip">'+u+'</div>').join('');

    const onBody = document.getElementById('tbl-online');
    if(!d.online_devices || d.online_devices.length===0){
      onBody.innerHTML = '<tr><td colspan="6" class="empty">Нет подключённых устройств</td></tr>';
    } else {
      onBody.innerHTML = d.online_devices.map(dev =>
        '<tr><td class="mono" style="color:var(--accent);font-weight:700">'+fmtId(dev.id)+'</td>'
        +'<td>'+dev.name+'</td><td>'+dev.platform+'</td>'
        +'<td class="mono">'+dev.ip+'</td>'
        +'<td class="mono">'+(dev.mac_address||'—')+'</td>'
        +'<td>'+fmtTime(dev.connected_at)+'</td></tr>'
      ).join('');
    }

    const cBody = document.getElementById('tbl-conns');
    if(!d.connections || d.connections.length===0){
      cBody.innerHTML = '<tr><td colspan="4" class="empty">Подключений пока не было</td></tr>';
    } else {
      cBody.innerHTML = d.connections.map(c =>
        '<tr><td>'+fmtTime(c.started_at)+'</td>'
        +'<td><b>'+fmtId(c.from_id)+'</b> ('+c.from_name+' / '+c.from_platform+')<br><span class="mono" style="color:var(--muted)">IP: '+c.from_ip+(c.from_mac?' • MAC: '+c.from_mac:'')+'</span></td>'
        +'<td><b>'+fmtId(c.to_id)+'</b> ('+c.to_name+' / '+c.to_platform+')<br><span class="mono" style="color:var(--muted)">IP: '+c.to_ip+(c.to_mac?' • MAC: '+c.to_mac:'')+'</span></td>'
        +'<td><span class="badge b-'+c.status+'">'+c.status+'</span></td></tr>'
      ).join('');
    }
  } catch(e) {
    document.getElementById('srv-status').textContent = '● Нет связи';
  }
}
refresh();
setInterval(refresh, 2000);

async function refreshReleases() {
  try {
    const res = await fetch('/api/version');
    const d = await res.json();
    const fmt = a => a && a.has_file && a.version ? ('v' + a.version + ' • ' + (a.file_size / (1024*1024)).toFixed(1) + ' МБ') : 'Не загружено';
    document.getElementById('andBadge').textContent = fmt(d.android);
    document.getElementById('deskBadge').textContent = fmt(d.desktop);
    if (d.redirect_server_url) {
      document.getElementById('redBadge').textContent = '→ ' + d.redirect_server_url;
      if (!document.getElementById('redUrl').value) document.getElementById('redUrl').value = d.redirect_server_url;
    } else {
      document.getElementById('redBadge').textContent = 'Текущий сервер активен';
    }
  } catch (_) {}
}

async function uploadRel(platform) {
  const p = platform === 'android' ? 'and' : 'desk';
  const ver = document.getElementById(p + 'Ver').value.trim();
  const notes = document.getElementById(p + 'Notes').value.trim();
  const fi = document.getElementById(p + 'File');
  const msg = document.getElementById(p + 'Msg');
  if (!ver || !fi.files.length) { msg.style.color = '#ef4444'; msg.textContent = 'Укажите версию и выберите файл'; return; }
  msg.style.color = '#38bdf8'; msg.textContent = 'Загрузка...';
  const fd = new FormData();
  fd.append('platform', platform);
  fd.append('version', ver);
  fd.append('notes', notes);
  fd.append('file', fi.files[0]);
  const res = await fetch('/api/admin/upload-release', { method: 'POST', body: fd });
  const d = await res.json();
  msg.style.color = res.ok ? '#10b981' : '#ef4444';
  msg.textContent = res.ok ? ('Опубликовано v' + ver + '!') : (d.error || 'Ошибка');
  if (res.ok) { fi.value = ''; refreshReleases(); }
}

async function saveRedirect() {
  const url = document.getElementById('redUrl').value.trim();
  const msg = document.getElementById('redMsg');
  const res = await fetch('/api/admin/redirect-server', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ redirect_server_url: url })
  });
  msg.style.color = res.ok ? '#10b981' : '#ef4444';
  msg.textContent = res.ok ? (url ? ('Перенаправление сохранено: ' + url) : 'Сброшено') : 'Ошибка';
  refreshReleases();
}
async function clearRedirect() { document.getElementById('redUrl').value = ''; await saveRedirect(); }
refreshReleases();
</script>
</body>
</html>`
