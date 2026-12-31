package updates

import (
	"crypto/subtle"
	"encoding/json"
	"io"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"time"
)

type ArtifactInfo struct {
	Version      string    `json:"version"`
	Notes        string    `json:"notes,omitempty"`
	FileSize     int64     `json:"file_size,omitempty"`
	HasFile      bool      `json:"has_file"`
	DownloadPath string    `json:"download_path,omitempty"`
	UpdatedAt    time.Time `json:"updated_at,omitempty"`
}

type ReleasesState struct {
	Android           ArtifactInfo `json:"android"`
	Desktop           ArtifactInfo `json:"desktop"`
	RedirectServerURL string       `json:"redirect_server_url,omitempty"`
}

type Manager struct {
	mu          sync.RWMutex
	dir         string
	metaPath    string
	apkPath     string
	desktopPath string
	adminUser   string
	adminPass   string
	state       ReleasesState
}

func NewManager(dir, adminUser, adminPass string) *Manager {
	m := &Manager{
		dir:         dir,
		metaPath:    filepath.Join(dir, "releases.json"),
		apkPath:     filepath.Join(dir, "NetNodus.apk"),
		desktopPath: filepath.Join(dir, "NetNodus-Desktop.exe"),
		adminUser:   adminUser,
		adminPass:   adminPass,
	}
	m.load()
	return m
}

func (m *Manager) RequireAdmin(next http.HandlerFunc) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		user, pass, ok := r.BasicAuth()
		uOk := subtle.ConstantTimeCompare([]byte(user), []byte(m.adminUser)) == 1
		pOk := subtle.ConstantTimeCompare([]byte(pass), []byte(m.adminPass)) == 1
		if !ok || !uOk || !pOk {
			w.Header().Set("WWW-Authenticate", `Basic realm="NetNodus Admin"`)
			w.WriteHeader(http.StatusUnauthorized)
			_, _ = w.Write([]byte("Требуется авторизация администратора"))
			return
		}
		next(w, r)
	}
}

func (m *Manager) load() {
	m.mu.Lock()
	defer m.mu.Unlock()
	if b, err := os.ReadFile(m.metaPath); err == nil {
		_ = json.Unmarshal(b, &m.state)
	}
	if st, err := os.Stat(m.apkPath); err == nil && !st.IsDir() {
		m.state.Android.HasFile = true
		m.state.Android.FileSize = st.Size()
		m.state.Android.DownloadPath = "/updates/NetNodus.apk"
	} else {
		m.state.Android.HasFile = false
	}
	if st, err := os.Stat(m.desktopPath); err == nil && !st.IsDir() {
		m.state.Desktop.HasFile = true
		m.state.Desktop.FileSize = st.Size()
		m.state.Desktop.DownloadPath = "/updates/NetNodus-Desktop.exe"
	} else {
		m.state.Desktop.HasFile = false
	}
}

func (m *Manager) HandleVersion(w http.ResponseWriter, r *http.Request) {
	w.Header().Set("Content-Type", "application/json")
	m.mu.RLock()
	st := m.state
	m.mu.RUnlock()
	_ = json.NewEncoder(w).Encode(st)
}

func (m *Manager) HandleDownloadAPK(w http.ResponseWriter, r *http.Request) {
	m.mu.RLock()
	has := m.state.Android.HasFile
	p := m.apkPath
	m.mu.RUnlock()
	if !has {
		http.Error(w, "NetNodus.apk не загружен", http.StatusNotFound)
		return
	}
	w.Header().Set("Content-Type", "application/vnd.android.package-archive")
	w.Header().Set("Content-Disposition", `attachment; filename="NetNodus.apk"`)
	http.ServeFile(w, r, p)
}

func (m *Manager) HandleDownloadDesktop(w http.ResponseWriter, r *http.Request) {
	m.mu.RLock()
	has := m.state.Desktop.HasFile
	p := m.desktopPath
	m.mu.RUnlock()
	if !has {
		http.Error(w, "NetNodus-Desktop.exe не загружен", http.StatusNotFound)
		return
	}
	w.Header().Set("Content-Type", "application/octet-stream")
	w.Header().Set("Content-Disposition", `attachment; filename="NetNodus-Desktop.exe"`)
	http.ServeFile(w, r, p)
}

func (m *Manager) HandleUploadRelease(w http.ResponseWriter, r *http.Request) {
	w.Header().Set("Content-Type", "application/json")
	if r.Method != http.MethodPost {
		w.WriteHeader(http.StatusMethodNotAllowed)
		_ = json.NewEncoder(w).Encode(map[string]string{"error": "Используйте POST"})
		return
	}

	r.Body = http.MaxBytesReader(w, r.Body, 160<<20)
	if err := r.ParseMultipartForm(32 << 20); err != nil {
		w.WriteHeader(http.StatusBadRequest)
		_ = json.NewEncoder(w).Encode(map[string]string{"error": "Ошибка чтения файла: " + err.Error()})
		return
	}

	platform := strings.ToLower(strings.TrimSpace(r.FormValue("platform")))
	version := strings.TrimSpace(r.FormValue("version"))
	notes := strings.TrimSpace(r.FormValue("notes"))
	if version == "" {
		w.WriteHeader(http.StatusBadRequest)
		_ = json.NewEncoder(w).Encode(map[string]string{"error": "Укажите номер версии (например, 0.2.0)"})
		return
	}

	var targetPath, downloadPath string
	switch platform {
	case "android":
		targetPath = m.apkPath
		downloadPath = "/updates/NetNodus.apk"
	case "desktop":
		targetPath = m.desktopPath
		downloadPath = "/updates/NetNodus-Desktop.exe"
	default:
		w.WriteHeader(http.StatusBadRequest)
		_ = json.NewEncoder(w).Encode(map[string]string{"error": "platform должен быть android или desktop"})
		return
	}

	file, _, err := r.FormFile("file")
	if err != nil {
		w.WriteHeader(http.StatusBadRequest)
		_ = json.NewEncoder(w).Encode(map[string]string{"error": "Выберите файл для загрузки"})
		return
	}
	defer file.Close()

	if err := os.MkdirAll(m.dir, 0o755); err != nil {
		w.WriteHeader(http.StatusInternalServerError)
		_ = json.NewEncoder(w).Encode(map[string]string{"error": "Ошибка создания папки updates"})
		return
	}

	tmpPath := targetPath + ".tmp"
	dst, err := os.Create(tmpPath)
	if err != nil {
		w.WriteHeader(http.StatusInternalServerError)
		_ = json.NewEncoder(w).Encode(map[string]string{"error": "Ошибка записи файла"})
		return
	}
	written, copyErr := io.Copy(dst, file)
	_ = dst.Close()
	if copyErr != nil || written == 0 {
		_ = os.Remove(tmpPath)
		w.WriteHeader(http.StatusInternalServerError)
		_ = json.NewEncoder(w).Encode(map[string]string{"error": "Не удалось сохранить файл"})
		return
	}

	m.mu.Lock()
	_ = os.Remove(targetPath)
	if err := os.Rename(tmpPath, targetPath); err != nil {
		m.mu.Unlock()
		_ = os.Remove(tmpPath)
		w.WriteHeader(http.StatusInternalServerError)
		_ = json.NewEncoder(w).Encode(map[string]string{"error": "Ошибка замены файла"})
		return
	}

	art := ArtifactInfo{
		Version:      version,
		Notes:        notes,
		FileSize:     written,
		HasFile:      true,
		DownloadPath: downloadPath,
		UpdatedAt:    time.Now().UTC(),
	}
	if platform == "android" {
		m.state.Android = art
	} else {
		m.state.Desktop = art
	}
	if b, err := json.MarshalIndent(m.state, "", "  "); err == nil {
		_ = os.WriteFile(m.metaPath, b, 0o644)
	}
	st := m.state
	m.mu.Unlock()

	_ = json.NewEncoder(w).Encode(st)
}

func (m *Manager) HandleSetRedirect(w http.ResponseWriter, r *http.Request) {
	w.Header().Set("Content-Type", "application/json")
	if r.Method != http.MethodPost {
		w.WriteHeader(http.StatusMethodNotAllowed)
		_ = json.NewEncoder(w).Encode(map[string]string{"error": "Используйте POST"})
		return
	}
	var body struct {
		RedirectServerURL string `json:"redirect_server_url"`
	}
	if err := json.NewDecoder(r.Body).Decode(&body); err != nil {
		w.WriteHeader(http.StatusBadRequest)
		_ = json.NewEncoder(w).Encode(map[string]string{"error": "Неверный JSON"})
		return
	}
	_ = os.MkdirAll(m.dir, 0o755)
	m.mu.Lock()
	m.state.RedirectServerURL = strings.TrimSpace(body.RedirectServerURL)
	if b, err := json.MarshalIndent(m.state, "", "  "); err == nil {
		_ = os.WriteFile(m.metaPath, b, 0o644)
	}
	st := m.state
	m.mu.Unlock()
	_ = json.NewEncoder(w).Encode(st)
}

func (m *Manager) AdminUI(w http.ResponseWriter, r *http.Request) {
	w.Header().Set("Content-Type", "text/html; charset=utf-8")
	_, _ = w.Write([]byte(adminHTML))
}

const adminHTML = `<!DOCTYPE html>
<html lang="ru">
<head>
<meta charset="UTF-8">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<title>NetNodus Admin — Обновления и миграция</title>
<style>
  :root {
    --bg: #0f131a; --card: #161b24; --input: #10151e; --border: #253042;
    --accent: #10b981; --accent2: #38bdf8; --text: #f1f5f9; --muted: #94a3b8;
  }
  * { box-sizing: border-box; margin: 0; padding: 0; }
  body { font-family: 'Segoe UI', system-ui, sans-serif; background: var(--bg); color: var(--text); min-height: 100vh; padding: 24px 18px; }
  .wrap { max-width: 900px; margin: 0 auto; }
  header { display: flex; align-items: center; justify-content: space-between; padding: 16px 22px; background: var(--card); border: 1px solid var(--border); border-radius: 18px; margin-bottom: 18px; }
  .logo { font-size: 20px; font-weight: 800; color: var(--accent); }
  .card { background: var(--card); border: 1px solid var(--border); border-radius: 18px; padding: 20px 22px; margin-bottom: 16px; }
  .head { display: flex; justify-content: space-between; align-items: center; flex-wrap: wrap; gap: 8px; margin-bottom: 14px; }
  .badge { padding: 5px 12px; border-radius: 999px; background: rgba(16,185,129,0.14); color: var(--accent); font-size: 12.5px; font-weight: 600; }
  .row { display: flex; gap: 10px; flex-wrap: wrap; }
  input { flex: 1; min-width: 170px; background: var(--input); border: 1px solid var(--border); color: var(--text); border-radius: 12px; padding: 11px 14px; font-size: 14px; outline: none; }
  input:focus { border-color: var(--accent); }
  button { border: none; border-radius: 12px; padding: 11px 18px; font-size: 13.5px; font-weight: 700; cursor: pointer; }
  .btn-primary { background: var(--accent); color: #09130f; }
  .btn-ghost { background: #1e2633; color: var(--text); border: 1px solid var(--border); }
  .msg { margin-top: 10px; font-size: 13px; min-height: 18px; color: var(--accent); }
  a { color: var(--accent2); text-decoration: none; font-size: 13.5px; font-weight: 600; }
</style>
</head>
<body>
<div class="wrap">
  <header>
    <div class="logo">NetNodus Admin</div>
    <a href="/">← Панель мониторинга</a>
  </header>

  <div class="card">
    <div class="head">
      <strong>Обновление Android (NetNodus.apk)</strong>
      <span id="andBadge" class="badge">Не загружено</span>
    </div>
    <div class="row">
      <input id="andVer" placeholder="Версия, например 0.2.0" style="max-width:200px;"/>
      <input id="andNotes" placeholder="Описание изменений"/>
      <input id="andFile" type="file" accept=".apk" style="max-width:250px;"/>
      <button class="btn-primary" onclick="upload('android')">Опубликовать APK</button>
    </div>
    <div id="andMsg" class="msg"></div>
  </div>

  <div class="card">
    <div class="head">
      <strong>Обновление Windows ПК (NetNodus-Desktop.exe)</strong>
      <span id="deskBadge" class="badge">Не загружено</span>
    </div>
    <div class="row">
      <input id="deskVer" placeholder="Версия, например 0.2.0" style="max-width:200px;"/>
      <input id="deskNotes" placeholder="Описание изменений"/>
      <input id="deskFile" type="file" accept=".exe" style="max-width:250px;"/>
      <button class="btn-primary" onclick="upload('desktop')">Опубликовать EXE</button>
    </div>
    <div id="deskMsg" class="msg"></div>
  </div>

  <div class="card">
    <div class="head">
      <strong>Перенос на другой сервер (перенаправление)</strong>
      <span id="redBadge" class="badge">Текущий сервер активен</span>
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
async function refresh() {
  try {
    const res = await fetch('/api/version');
    const d = await res.json();
    const fmt = a => a && a.has_file && a.version ? ('v' + a.version + ' • ' + (a.file_size / (1024*1024)).toFixed(1) + ' МБ') : 'Не загружено';
    document.getElementById('andBadge').textContent = fmt(d.android);
    document.getElementById('deskBadge').textContent = fmt(d.desktop);
    if (d.redirect_server_url) {
      document.getElementById('redBadge').textContent = '→ ' + d.redirect_server_url;
      document.getElementById('redUrl').value = d.redirect_server_url;
    } else {
      document.getElementById('redBadge').textContent = 'Текущий сервер активен';
    }
  } catch (_) {}
}

async function upload(platform) {
  const p = platform === 'android' ? 'and' : 'desk';
  const ver = document.getElementById(p + 'Ver').value.trim();
  const notes = document.getElementById(p + 'Notes').value.trim();
  const fi = document.getElementById(p + 'File');
  const msg = document.getElementById(p + 'Msg');
  if (!ver || !fi.files.length) { msg.style.color = '#f87171'; msg.textContent = 'Укажите версию и выберите файл'; return; }
  msg.style.color = '#38bdf8'; msg.textContent = 'Загрузка...';
  const fd = new FormData();
  fd.append('platform', platform);
  fd.append('version', ver);
  fd.append('notes', notes);
  fd.append('file', fi.files[0]);
  const res = await fetch('/api/admin/upload-release', { method: 'POST', body: fd });
  const d = await res.json();
  msg.style.color = res.ok ? '#10b981' : '#f87171';
  msg.textContent = res.ok ? ('Опубликовано v' + ver + '!') : (d.error || 'Ошибка');
  if (res.ok) { fi.value = ''; refresh(); }
}

async function saveRedirect() {
  const url = document.getElementById('redUrl').value.trim();
  const msg = document.getElementById('redMsg');
  const res = await fetch('/api/admin/redirect-server', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ redirect_server_url: url })
  });
  msg.style.color = res.ok ? '#10b981' : '#f87171';
  msg.textContent = res.ok ? (url ? ('Перенаправление сохранено: ' + url) : 'Сброшено') : 'Ошибка';
  refresh();
}
async function clearRedirect() { document.getElementById('redUrl').value = ''; await saveRedirect(); }
refresh();
</script>
</body>
</html>`
