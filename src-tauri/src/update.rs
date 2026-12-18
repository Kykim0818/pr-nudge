//! 새 버전 확인과 설치. GitHub 릴리스의 latest.json을 읽고, 서명이 맞는 설치 파일만 받아 설치한다.
//! 어디서 받을지와 공개 키는 tauri.conf.json의 plugins.updater에 있다.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::UpdaterExt as _;

/// 앱을 켠 뒤 처음 확인하기까지. 켜자마자의 PR 조회와 겹치지 않게 조금 기다린다.
pub const FIRST_CHECK: Duration = Duration::from_secs(30);
pub const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// 창을 띄울 때도 확인하되, 마지막 확인에서 이만큼 지났을 때만 한다.
pub const CHECK_ON_OPEN_AFTER: Duration = Duration::from_secs(60 * 60);

#[derive(Default)]
pub struct Updates {
    /// 받을 수 있는 새 버전
    available: Mutex<Option<String>>,
    /// 내려받아 설치하는 중인지. 두 번 누르는 것을 막는다.
    installing: AtomicBool,
    /// 마지막으로 확인을 시작한 때
    last_check: Mutex<Option<Instant>>,
}

impl Updates {
    pub fn available(&self) -> Option<String> {
        self.available.lock().ok().and_then(|v| v.clone())
    }

    pub fn installing(&self) -> bool {
        self.installing.load(Ordering::SeqCst)
    }

    /// 마지막 확인에서 `age`가 지났는지. 아직 한 번도 확인하지 않았으면(켠 직후) false다. 첫 확인은 정해진 때에 따로 한다.
    pub fn stale(&self, age: Duration) -> bool {
        self.last_check.lock().ok().and_then(|t| *t).is_some_and(|t| t.elapsed() >= age)
    }
}

/// 새 버전이 있는지 확인해 기억해 둔다. 있으면 그 버전을 돌려준다.
pub async fn check(app: &AppHandle) -> Result<Option<String>, String> {
    if let Ok(mut last) = app.state::<Updates>().last_check.lock() {
        *last = Some(Instant::now());
    }
    let updater = app.updater().map_err(|e| e.to_string())?;
    let version = updater.check().await.map_err(|e| e.to_string())?.map(|u| u.version);
    if let Ok(mut available) = app.state::<Updates>().available.lock() {
        *available = version.clone();
    }
    Ok(version)
}

/// 새 버전을 내려받아 설치한다. 이미 설치 중이면 false.
/// Windows에서는 설치 파일이 앱을 끄고 다시 켜므로 성공하면 돌아오지 않는다.
pub async fn install(app: &AppHandle) -> Result<bool, String> {
    let state = app.state::<Updates>();
    if state.installing.swap(true, Ordering::SeqCst) {
        return Ok(false);
    }
    let result = download_and_install(app).await;
    state.installing.store(false, Ordering::SeqCst);
    result.map(|_| true)
}

async fn download_and_install(app: &AppHandle) -> Result<(), String> {
    let updater = app.updater().map_err(|e| e.to_string())?;
    let update = updater.check().await.map_err(|e| e.to_string())?.ok_or("이미 최신 버전입니다.")?;
    update.download_and_install(|_, _| {}, || {}).await.map_err(|e| e.to_string())
}
