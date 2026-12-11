use serde::Serialize;
use std::time::Duration;

#[derive(Serialize)]
pub struct LocalOllamaStatus {
    pub connected: bool,
    pub version: Option<String>,
    pub models: Vec<String>,
    pub message: String,
}

// 限定读取本机默认端口；不发送聊天、配置、图片或凭据。
#[tauri::command]
pub async fn check_local_ollama() -> Result<LocalOllamaStatus, String> {
    let unavailable = || LocalOllamaStatus { connected: false, version: None, models: vec![], message: "未检测到本机默认地址的 Ollama 服务。请先启动后重新检查。".into() };
    let client = local_client().map_err(|_| "无法准备本机服务检查")?;
    let version = match read_json(&client, "http://127.0.0.1:11434/api/version").await {
        Ok(value) => match value.get("version").and_then(|value| value.as_str()) {
            Some(value) if !value.is_empty() && value.len() <= 100 && !value.chars().any(char::is_control) => value.to_owned(),
            _ => return Ok(unavailable()),
        },
        Err(_) => return Ok(unavailable()),
    };
    let value = read_json(&client, "http://127.0.0.1:11434/api/tags").await.map_err(|_| "本机服务已响应，但模型目录读取失败，请检查 Ollama 后重试。")?;
    let entries = value.get("models").and_then(|value| value.as_array()).ok_or("本机服务已响应，但模型目录格式无法识别。")?;
    let mut models = Vec::new();
    for entry in entries.iter().take(500) {
        if let Some(name) = entry.get("name").and_then(|value| value.as_str()) {
            if !name.is_empty() && name.len() <= 256 && !name.chars().any(char::is_control) && !models.iter().any(|old| old == name) { models.push(name.to_owned()); }
        }
    }
    let message = if models.is_empty() { "服务已响应，但尚未读取到已安装模型。" } else { "服务已响应，已读取本机模型目录。" };
    Ok(LocalOllamaStatus { connected: true, version: Some(version), models, message: message.into() })
}

fn local_client() -> Result<reqwest::Client, reqwest::Error> {
    reqwest::Client::builder().connect_timeout(Duration::from_secs(2)).timeout(Duration::from_secs(4)).no_proxy().redirect(reqwest::redirect::Policy::none()).build()
}

async fn read_json(client: &reqwest::Client, url: &str) -> Result<serde_json::Value, ()> {
    let mut response = client.get(url).send().await.map_err(|_| ())?;
    if !response.status().is_success() { return Err(()); }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| ())? {
        if bytes.len().saturating_add(chunk.len()) > 1_048_576 { return Err(()); }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| ())
}

#[tauri::command]
pub async fn start_local_ollama() -> Result<String, String> {
    if check_local_ollama().await.is_ok_and(|status| status.connected) { return Ok("本机服务已响应，无需重复启动。".into()); }
    tauri::async_runtime::spawn_blocking(start_installed).await.map_err(|_| "启动操作没有完成，请手动打开 Ollama 后重试。")?
}

#[cfg(windows)]
fn start_installed() -> Result<String, String> {
    use std::{net::{SocketAddr, TcpStream}, os::windows::process::CommandExt, path::PathBuf, process::{Command, Stdio}};
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    const VERIFY: &str = "$s=Get-AuthenticodeSignature -LiteralPath $env:DANHUANG_OLLAMA_CANDIDATE; if($s.Status -eq 'Valid' -and $null -ne $s.SignerCertificate -and $s.SignerCertificate.Subject -like 'CN=Ollama Inc.,*'){exit 0};exit 1";
    let local = SocketAddr::from(([127, 0, 0, 1], 11434));
    if TcpStream::connect_timeout(&local, Duration::from_millis(500)).is_ok() { return Err("本机默认端口已有程序使用，但模型目录未能读取；请检查现有服务。".into()); }
    let mut candidates = Vec::new();
    if let Some(custom) = std::env::var_os("DANHUANG_OLLAMA_EXE") {
        let custom_path = PathBuf::from(custom);
        if !custom_path.as_os_str().is_empty() {
            candidates.push(custom_path);
        }
    }
    if let Some(path) = std::env::var_os("LOCALAPPDATA") { candidates.push(PathBuf::from(path).join("Programs").join("Ollama").join("ollama.exe")); }
    if let Some(path) = std::env::var_os("ProgramFiles") { candidates.push(PathBuf::from(path).join("Ollama").join("ollama.exe")); }
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join("ollama.exe");
            if candidate.is_file() && !candidates.contains(&candidate) {
                candidates.push(candidate);
            }
        }
    }
    let system_root = std::env::var_os("SystemRoot").map(PathBuf::from).ok_or("无法定位系统签名检查工具，请手动启动 Ollama。")?;
    let powershell = system_root.join("System32").join("WindowsPowerShell").join("v1.0").join("powershell.exe");
    for candidate in candidates {
        if !candidate.is_file() { continue; }
        let verified = Command::new(&powershell).args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", VERIFY])
            .env("DANHUANG_OLLAMA_CANDIDATE", &candidate).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW).status().map(|result| result.success()).unwrap_or(false);
        if !verified { continue; }
        Command::new(&candidate).arg("serve").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW).spawn()
            .map_err(|_| "本机 Ollama 启动请求未完成，请手动启动后重试。")?;
        return Ok("已发送后台启动请求；请稍后点击“检查本机服务”。".into());
    }
    Err("未找到通过签名验证的 Ollama 程序，请先安装或手动启动 Ollama。".into())
}

#[cfg(not(windows))]
fn start_installed() -> Result<String, String> { Err("请先手动启动本机 Ollama，再检查连接。".into()) }

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::{Read, Write}, net::TcpListener, thread};

    #[test]
    fn local_probe_does_not_follow_redirects() {
        let destination = TcpListener::bind("127.0.0.1:0").unwrap();
        destination.set_nonblocking(true).unwrap();
        let source = TcpListener::bind("127.0.0.1:0").unwrap();
        let source_address = source.local_addr().unwrap();
        let target_address = destination.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = source.accept().unwrap();
            let mut request = [0u8; 1024];
            let _ = stream.read(&mut request);
            write!(stream, "HTTP/1.1 302 Found\r\nLocation: http://{target_address}/api/version\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        });
        let result = tauri::async_runtime::block_on(async { read_json(&local_client().unwrap(), &format!("http://{source_address}/api/version")).await });
        server.join().unwrap();
        assert!(result.is_err());
        assert_eq!(destination.accept().unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
    }
}
