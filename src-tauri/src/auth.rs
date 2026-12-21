//! GitHub 인증. gh CLI 로그인이 있으면 그것을 쓰고, 없으면 앱에서 직접 로그인한 토큰을 쓴다.
//! 앱 로그인 토큰은 OS 자격 증명 저장소(Windows 자격 증명 관리자, macOS 키체인)에 둔다.

use serde_json::Value;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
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

/// 콘솔 창이 깜빡이지 않게 한다(Windows).
fn hidden(program: &str) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

/// gh가 있을 만한 곳. GUI 앱은 셸의 PATH를 물려받지 못할 수 있고(특히 macOS),
/// 앱이 떠 있는 동안 설치하면 PATH가 갱신되지 않으므로 흔한 설치 경로도 직접 본다.
fn gh_candidates() -> Vec<String> {
    // PR_NUDGE_GH로 gh의 위치를 직접 지정할 수 있다(표준이 아닌 곳에 설치했을 때).
    if let Ok(path) = std::env::var("PR_NUDGE_GH") {
        return vec![path];
    }
    let mut list = vec!["gh".to_string()];
    if cfg!(windows) {
        for (var, tail) in [
            ("ProgramFiles", "GitHub CLI\\gh.exe"),
            ("ProgramFiles(x86)", "GitHub CLI\\gh.exe"),
            ("LOCALAPPDATA", "Programs\\GitHub CLI\\gh.exe"),
        ] {
            if let Ok(base) = std::env::var(var) {
                list.push(format!("{base}\\{tail}"));
            }
        }
    } else if cfg!(target_os = "macos") {
        list.extend(["/opt/homebrew/bin/gh", "/usr/local/bin/gh"].map(String::from));
    } else {
        list.extend(["/usr/bin/gh", "/usr/local/bin/gh", "/home/linuxbrew/.linuxbrew/bin/gh"].map(String::from));
    }
    list
}

/// 실행되는 gh의 경로. 설치돼 있지 않으면 None.
pub fn gh_path() -> Option<String> {
    gh_candidates().into_iter().find(|gh| {
        hidden(gh).arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
    })
}

fn gh_token() -> Option<String> {
    // PR_NUDGE_NO_GH가 있으면 gh CLI 로그인을 쓰지 않는다. 앱 로그인을 시험하거나 그쪽만 쓰고 싶을 때.
    if std::env::var_os("PR_NUDGE_NO_GH").is_some() {
        return None;
    }
    for gh in gh_candidates() {
        let Ok(output) = hidden(&gh).args(["auth", "token", "--hostname", "github.com"]).output() else { continue };
        let token = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if output.status.success() && !token.is_empty() {
            return Some(token);
        }
    }
    None
}

/// gh의 웹 로그인을 대신 실행한다. gh가 내준 일회용 코드와 주소를 `on_code`로 넘기고,
/// 사용자가 브라우저에서 승인해 gh가 끝날 때까지 기다린다. 토큰은 gh가 자기 저장소에 보관한다.
/// `generation`이 `mine`과 달라지면(취소되면) gh를 종료한다.
pub fn gh_login(generation: &AtomicU64, mine: u64, on_code: impl FnOnce(String, String)) -> Result<(), String> {
    let gh = gh_path().ok_or("GitHub CLI를 찾을 수 없습니다.")?;
    let mut child = hidden(&gh)
        .args(["auth", "login", "--hostname", "github.com", "--git-protocol", "https", "--web", "--skip-ssh-key"])
        .env("GH_PROMPT_DISABLED", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("GitHub CLI를 실행하지 못했습니다: {e}"))?;

    // gh는 안내를 표준 오류로 쓴다. 기다리는 동안에도 취소를 볼 수 있게 다른 스레드에서 읽는다.
    let stderr = child.stderr.take().expect("stderr를 파이프로 열었다");
    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });

    let mut on_code = Some(on_code);
    let mut code: Option<String> = None;
    let mut last_line = String::new();
    let mut read = |line: String, code: &mut Option<String>| {
        if let Some((_, rest)) = line.split_once("one-time code:") {
            *code = Some(rest.trim().to_string());
        }
        if let (Some(at), Some(found)) = (line.find("https://"), code.as_ref()) {
            let uri = line[at..].split_whitespace().next().unwrap_or_default().to_string();
            if let Some(callback) = on_code.take() {
                callback(found.clone(), uri);
            }
        }
        if !line.trim().is_empty() {
            last_line = line.trim().to_string();
        }
    };

    loop {
        while let Ok(line) = rx.try_recv() {
            read(line, &mut code);
        }
        if generation.load(Ordering::SeqCst) != mine {
            let _ = child.kill();
            let _ = child.wait();
            return Err("로그인을 취소했습니다.".into());
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                while let Ok(line) = rx.recv_timeout(Duration::from_millis(200)) {
                    read(line, &mut code);
                }
                return if status.success() {
                    Ok(())
                } else if last_line.is_empty() {
                    Err("GitHub CLI 로그인에 실패했습니다.".into())
                } else {
                    Err(format!("GitHub CLI 로그인에 실패했습니다: {last_line}"))
                };
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(300)),
            Err(e) => return Err(format!("GitHub CLI 상태를 확인하지 못했습니다: {e}")),
        }
    }
}

/// GitHub CLI에서 로그아웃한다. 터미널의 gh 명령도 함께 로그아웃된다.
pub fn gh_logout(user: Option<&str>) -> Result<(), String> {
    let gh = gh_path().ok_or("GitHub CLI를 찾을 수 없습니다.")?;
    let mut cmd = hidden(&gh);
    cmd.args(["auth", "logout", "--hostname", "github.com"]).env("GH_PROMPT_DISABLED", "1").stdin(Stdio::null());
    if let Some(user) = user {
        cmd.args(["--user", user]);
    }
    let output = cmd.output().map_err(|e| format!("GitHub CLI를 실행하지 못했습니다: {e}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!("GitHub CLI 로그아웃에 실패했습니다: {}", String::from_utf8_lossy(&output.stderr).trim()))
    }
}

/// GitHub CLI 설치를 사용자가 볼 수 있는 터미널 창에서 시작한다.
/// 패키지 관리자(winget, Homebrew)가 없어 시작하지 못했으면 false.
pub fn start_gh_install() -> bool {
    if cfg!(windows) {
        let has_winget = hidden("winget").arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
        has_winget
            && hidden("cmd")
                .args(["/c", "start", "PR Nudge", "cmd", "/k", "winget install --id GitHub.cli -e --source winget"])
                .spawn()
                .is_ok()
    } else if cfg!(target_os = "macos") {
        let Some(brew) = ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"].into_iter().find(|p| std::path::Path::new(p).exists()) else {
            return false;
        };
        Command::new("osascript")
            .args(["-e", &format!("tell application \"Terminal\" to do script \"{brew} install gh\""), "-e", "tell application \"Terminal\" to activate"])
            .spawn()
            .is_ok()
    } else {
        false
    }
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
    if crate::practice::active() {
        // 연습 모드는 실제 계정을 쓰지 않는다
        return (!crate::practice::logged_out()).then(|| ("practice".to_string(), Source::App));
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// 실제 gh로 로그인을 시작해 코드를 받는 데까지 확인하고 취소한다. 승인하지 않으므로 로그인 상태는 바뀌지 않는다.
    /// 네트워크와 gh가 필요해 평소에는 돌리지 않는다: cargo test -- --ignored
    #[test]
    #[ignore]
    fn gh_login_hands_over_code_and_cancels() {
        let generation = AtomicU64::new(1);
        let mut seen = None;
        let result = gh_login(&generation, 1, |code, uri| {
            seen = Some((code, uri));
            generation.store(2, Ordering::SeqCst); // 코드를 받자마자 취소
        });
        let (code, uri) = seen.expect("gh가 코드를 내줘야 한다");
        assert_eq!(code.len(), 9, "XXXX-XXXX 형태");
        assert_eq!(code.as_bytes()[4], b'-');
        assert_eq!(uri, "https://github.com/login/device");
        assert_eq!(result, Err("로그인을 취소했습니다.".to_string()));
    }
}
