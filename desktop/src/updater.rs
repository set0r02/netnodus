use std::fs;
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct UpdateCheckResult {
    pub version: String,
    pub notes: String,
    pub download_url: String,
}

pub fn ws_to_http_base(ws_url: &str) -> String {
    let trimmed = ws_url.trim();
    let base = if let Some(rest) = trimmed.strip_prefix("wss://") {
        format!("https://{rest}")
    } else if let Some(rest) = trimmed.strip_prefix("ws://") {
        format!("http://{rest}")
    } else {
        trimmed.to_string()
    };
    base.trim_end_matches("/ws").trim_end_matches('/').to_string()
}

pub fn is_newer_version(remote: &str, current: &str) -> bool {
    let parse = |s: &str| -> Vec<u32> {
        s.trim()
            .trim_start_matches(['v', 'V'])
            .split('+')
            .next()
            .unwrap_or("")
            .split('.')
            .map(|p| p.parse::<u32>().unwrap_or(0))
            .collect()
    };
    let r = parse(remote);
    let c = parse(current);
    let len = r.len().max(c.len());
    for i in 0..len {
        let rv = *r.get(i).unwrap_or(&0);
        let cv = *c.get(i).unwrap_or(&0);
        if rv > cv {
            return true;
        }
        if rv < cv {
            return false;
        }
    }
    false
}

pub fn check_for_desktop_update(ws_url: &str, current_version: &str) -> Option<UpdateCheckResult> {
    let base = ws_to_http_base(ws_url);
    if base.is_empty() {
        return None;
    }
    let url = format!("{base}/api/version");
    let mut cmd = Command::new("curl.exe");
    cmd.args(["-sS", "-m", "6", &url]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let val: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let desktop = val.get("desktop")?;
    if desktop.get("has_file").and_then(|v| v.as_bool()) != Some(true) {
        return None;
    }
    let remote_ver = desktop.get("version")?.as_str()?.trim();
    if !is_newer_version(remote_ver, current_version) {
        return None;
    }
    let path = desktop
        .get("download_path")
        .and_then(|v| v.as_str())
        .unwrap_or("/updates/NetNodus-Desktop.exe");
    let notes = desktop
        .get("notes")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    Some(UpdateCheckResult {
        version: remote_ver.to_string(),
        notes,
        download_url: format!("{base}{path}"),
    })
}

pub fn download_and_restart(download_url: &str) -> Result<(), String> {
    let current_exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe_dir = current_exe
        .parent()
        .ok_or_else(|| "Cannot resolve exe directory".to_string())?;
    let new_exe = exe_dir.join("NetNodus-Desktop.new.exe");

    let mut dl = Command::new("curl.exe");
    dl.args(["-L", "-sS", "-f", "-m", "120", download_url, "-o"])
        .arg(&new_exe);
    #[cfg(windows)]
    dl.creation_flags(CREATE_NO_WINDOW);

    let status = dl.status().map_err(|e| e.to_string())?;
    if !status.success() {
        let _ = fs::remove_file(&new_exe);
        return Err("Не удалось скачать обновление с сервера".to_string());
    }

    let script_path = exe_dir.join("_netnodus_apply_update.cmd");
    let script = format!(
        "@echo off\r\ntimeout /t 1 /nobreak >nul\r\nmove /y \"{}\" \"{}\" >nul\r\nstart \"\" \"{}\"\r\ndel \"%~f0\"\r\n",
        new_exe.display(),
        current_exe.display(),
        current_exe.display()
    );
    fs::write(&script_path, script).map_err(|e| e.to_string())?;

    let mut launcher = Command::new("cmd.exe");
    launcher.args(["/C"]).arg(&script_path);
    #[cfg(windows)]
    launcher.creation_flags(CREATE_NO_WINDOW);
    launcher.spawn().map_err(|e| e.to_string())?;

    std::process::exit(0);
}
