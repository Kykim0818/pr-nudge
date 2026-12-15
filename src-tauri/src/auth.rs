//! GitHub 인증. gh CLI 로그인이 있으면 그것을 쓰고, 없으면 앱에서 직접 로그인한 토큰을 쓴다.
//! 앱 로그인 토큰은 OS 자격 증명 저장소(Windows 자격 증명 관리자, macOS 키체인)에 둔다.

use serde_json::Value;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// GitHub OAuth 앱의 Client ID. 기기 코드 방식에서는 비밀이 아니라서 소스에 둔다.
/// 비어 있으면 앱 로그인을 쓸 수 없고 gh CLI 로그인만 동작한다.
pub const CLIENT_ID: &str = "Ov23li15RbmOpd1nRCz9";

/// 비공개 저장소의 PR(repo)과 소속 팀(read:org)을 읽는 데 필요한 범위.
const SCOPE: &str = "repo read:org";
const SERVICE: &str = "pr-nudge";
const ACCOUNT: &str = "github.com";

pub const NEED_LOGIN: &str = "GitHub 로그인이 필요합니다.";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    Gh,
    App,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::Gh => "gh",
            Source::App => "app",
        }
    }
}

/// GUI 앱은 셸의 PATH를 물려받지 못할 수 있어(특히 macOS) 흔한 설치 경로도 시도한다.
fn gh_candidates() -> Vec<&'static str> {
    let mut list = vec!["gh"];
    if cfg!(target_os = "macos") {
        list.extend(["/opt/homebrew/bin/gh", "/usr/local/bin/gh"]);
    } else if cfg!(unix) {
        list.extend(["/usr/bin/gh", "/usr/local/bin/gh", "/home/linuxbrew/.linuxbrew/bin/gh"]);
    }
    list
}

fn gh_token() -> Option<String> {
    // PR_NUDGE_NO_GH가 있으면 gh CLI 로그인을 쓰지 않는다. 앱 로그인을 시험하거나 그쪽만 쓰고 싶을 때.
    if std::env::var_os("PR_NUDGE_NO_GH").is_some() {
        return None;
    }
    for gh in gh_candidates() {
        let mut cmd = Command::new(gh);
        cmd.args(["auth", "token", "--hostname", "github.com"]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: 콘솔 창이 깜빡이지 않게
        }
        let Ok(output) = cmd.output() else { continue };
        let token = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if output.status.success() && !token.is_empty() {
            return Some(token);
        }
    }
    None
}

fn entry() -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, ACCOUNT).map_err(|e| format!("자격 증명 저장소를 열지 못했습니다: {e}"))
}

fn stored_token() -> Option<String> {
    entry().ok()?.get_password().ok().filter(|t| !t.is_empty())
}

pub fn store_token(token: &str) -> Result<(), String> {
    entry()?.set_password(token).map_err(|e| format!("토큰을 저장하지 못했습니다: {e}"))
}

/// 앱 로그인 토큰을 지운다. 없어도 오류가 아니다.
pub fn clear_token() {
    if let Ok(entry) = entry() {
        let _ = entry.delete_credential();
    }
}

/// 쓸 수 있는 토큰과 그 출처. gh CLI를 먼저 본다.
pub fn current() -> Option<(String, Source)> {
    gh_token()
        .map(|t| (t, Source::Gh))
        .or_else(|| stored_token().map(|t| (t, Source::App)))
}

pub struct DeviceCode {
    device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    expires_in: u64,
    interval: u64,
}

fn post_form(agent: &ureq::Agent, url: &str, form: &[(&str, &str)]) -> Result<Value, String> {
    let result = agent.post(url).set("Accept", "application/json").set("User-Agent", "pr-nudge").send_form(form);
    let resp = match result {
        Ok(r) => r,
        Err(ureq::Error::Status(_, r)) => r,
        Err(ureq::Error::Transport(t)) => return Err(format!("네트워크 오류: {t}")),
    };
    let body = resp.into_string().unwrap_or_default();
    serde_json::from_str(&body).map_err(|_| "GitHub 응답을 해석하지 못했습니다.".to_string())
}

/// 로그인 1단계: 사용자가 브라우저에 입력할 코드를 받는다.
pub fn request_device_code(agent: &ureq::Agent) -> Result<DeviceCode, String> {
    if CLIENT_ID.is_empty() {
        return Err("이 빌드에는 앱 로그인이 설정돼 있지 않습니다. 터미널에서 'gh auth login'으로 로그인하세요.".into());
    }
    let v = post_form(agent, "https://github.com/login/device/code", &[("client_id", CLIENT_ID), ("scope", SCOPE)])?;
    let text = |key: &str| v[key].as_str().map(str::to_string);
    match (text("device_code"), text("user_code"), text("verification_uri")) {
        (Some(device_code), Some(user_code), Some(verification_uri)) => Ok(DeviceCode {
            device_code,
            user_code,
            verification_uri,
            expires_in: v["expires_in"].as_u64().unwrap_or(900),
            interval: v["interval"].as_u64().unwrap_or(5),
        }),
        _ => Err(format!(
            "로그인을 시작하지 못했습니다: {}",
            text("error_description").or(text("error")).unwrap_or_else(|| "알 수 없는 응답".into())
        )),
    }
}

/// 로그인 2단계: 사용자가 브라우저에서 승인할 때까지 기다렸다가 토큰을 받는다.
/// `generation`이 `mine`과 달라지면(취소되거나 새 로그인이 시작되면) 멈춘다.
pub fn wait_for_token(agent: &ureq::Agent, code: &DeviceCode, generation: &AtomicU64, mine: u64) -> Result<String, String> {
    let deadline = Instant::now() + Duration::from_secs(code.expires_in);
    let mut interval = code.interval.max(1);
    loop {
        // 취소를 빨리 알아채도록 1초씩 끊어서 기다린다
        for _ in 0..interval {
            if generation.load(Ordering::SeqCst) != mine {
                return Err("로그인을 취소했습니다.".into());
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        if Instant::now() >= deadline {
            return Err("코드가 만료됐습니다. 다시 시도하세요.".into());
        }
        let v = post_form(
            agent,
            "https://github.com/login/oauth/access_token",
            &[
                ("client_id", CLIENT_ID),
                ("device_code", &code.device_code),
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ],
        )?;
        if let Some(token) = v["access_token"].as_str() {
            return Ok(token.to_string());
        }
        match v["error"].as_str().unwrap_or_default() {
            "authorization_pending" => {}
            "slow_down" => interval += 5,
            "expired_token" => return Err("코드가 만료됐습니다. 다시 시도하세요.".into()),
            "access_denied" => return Err("브라우저에서 승인을 거부했습니다.".into()),
            other => {
                let detail = v["error_description"].as_str().unwrap_or(other);
                return Err(format!("로그인에 실패했습니다: {detail}"));
            }
        }
    }
}
