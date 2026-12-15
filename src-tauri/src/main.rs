// pr-nudge: 관심 저장소의 PR 상태를 트레이에서 보여주고, 내 리뷰를 기다리는 PR을 계속 알려준다.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod auth;
mod config;
mod engine;
mod github;
mod model;

use engine::{Engine, Notice, Sink, Snapshot};
use model::{clip, PullRequest, Turn};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_notification::NotificationExt as _;
use tauri_plugin_opener::OpenerExt as _;

const TRAY_ID: &str = "main";
const WINDOW: &str = "main";
const MINI: &str = "mini";
const MINI_WIDTH: f64 = 320.0;
const MINI_HEIGHT: f64 = 60.0;
const MINI_MAX_HEIGHT: f64 = 460.0;

const ICON_OK: &[u8] = include_bytes!("../icons/tray/ok.png");
const ICON_ERROR: &[u8] = include_bytes!("../icons/tray/error.png");
const ICON_COUNT: [&[u8]; 10] = [
    include_bytes!("../icons/tray/1.png"),
    include_bytes!("../icons/tray/2.png"),
    include_bytes!("../icons/tray/3.png"),
    include_bytes!("../icons/tray/4.png"),
    include_bytes!("../icons/tray/5.png"),
    include_bytes!("../icons/tray/6.png"),
    include_bytes!("../icons/tray/7.png"),
    include_bytes!("../icons/tray/8.png"),
    include_bytes!("../icons/tray/9.png"),
    include_bytes!("../icons/tray/9plus.png"),
];

fn tray_icon(count: usize, error: bool) -> &'static [u8] {
    if error {
        ICON_ERROR
    } else if count == 0 {
        ICON_OK
    } else {
        ICON_COUNT[count.min(10) - 1]
    }
}

/// 브라우저로 여는 주소는 github.com의 https 주소로 제한한다.
fn open_url(app: &AppHandle, url: &str) {
    if url.starts_with("https://github.com/") {
        let _ = app.opener().open_url(url, None::<&str>);
    }
}

/// 진행 중인 로그인을 구분하는 번호. 취소하거나 새로 시작하면 올라가서 이전 대기를 멈춘다.
#[derive(Default)]
struct LoginState {
    generation: AtomicU64,
}

/// 항상 위에 떠 있는 작은 창의 상태. 켜 두었는지와 마지막 위치(물리 픽셀)를 기억한다.
#[derive(Default, Clone, Copy, serde::Serialize, serde::Deserialize)]
struct MiniState {
    pinned: bool,
    x: Option<i32>,
    y: Option<i32>,
}

#[derive(Default)]
struct Mini(Mutex<MiniState>);

impl Mini {
    fn load() -> Mini {
        let state = std::fs::read_to_string(config::window_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        Mini(Mutex::new(state))
    }

    fn get(&self) -> MiniState {
        *self.0.lock().unwrap()
    }

    fn update(&self, change: impl FnOnce(&mut MiniState)) {
        change(&mut self.0.lock().unwrap());
    }

    fn save(&self) {
        if let Ok(text) = serde_json::to_string(&self.get()) {
            let _ = std::fs::write(config::window_path(), text);
        }
    }
}

/// 저장해 둔 위치가 지금 연결된 화면 안에 있으면 그 위치를, 아니면 주 화면의 오른쪽 아래를 고른다.
fn mini_position(app: &AppHandle, saved: MiniState) -> Option<PhysicalPosition<i32>> {
    let monitors = app.available_monitors().unwrap_or_default();
    if let (Some(x), Some(y)) = (saved.x, saved.y) {
        let visible = monitors.iter().any(|m| {
            let (p, s) = (m.position(), m.size());
            x >= p.x && y >= p.y && x < p.x + s.width as i32 - 40 && y < p.y + s.height as i32 - 40
        });
        if visible {
            return Some(PhysicalPosition::new(x, y));
        }
    }
    let monitor = app.primary_monitor().ok().flatten().or_else(|| monitors.into_iter().next())?;
    let scale = monitor.scale_factor();
    let (p, s) = (monitor.position(), monitor.size());
    Some(PhysicalPosition::new(
        p.x + s.width as i32 - ((MINI_WIDTH + 24.0) * scale) as i32,
        p.y + s.height as i32 - ((MINI_HEIGHT + 96.0) * scale) as i32,
    ))
}

/// 작은 창을 띄우거나 닫는다. 상태를 저장하고 다른 창과 트레이에 알린다.
fn set_pinned(app: &AppHandle, pinned: bool) {
    let mini = app.state::<Mini>();
    mini.update(|s| s.pinned = pinned);
    mini.save();
    if pinned {
        show_mini(app);
    } else if let Some(window) = app.get_webview_window(MINI) {
        let _ = window.close();
    }
    let _ = app.emit("pinned-changed", pinned);
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || update_tray(&handle));
}

fn show_mini(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MINI) {
        let _ = window.show();
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let saved = app.state::<Mini>().get();
        let Ok(window) = WebviewWindowBuilder::new(&app, MINI, WebviewUrl::App("mini.html".into()))
            .title("pr-nudge")
            .inner_size(MINI_WIDTH, MINI_HEIGHT)
            .decorations(false)
            .resizable(false)
            .maximizable(false)
            .minimizable(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .shadow(true)
            .visible(false)
            .build()
        else {
            return;
        };
        if let Some(position) = mini_position(&app, saved) {
            let _ = window.set_position(position);
        }
        let _ = window.show();

        let handle = app.clone();
        window.on_window_event(move |event| {
            let mini = handle.state::<Mini>();
            match event {
                // 기억하는 것은 접힌 막대의 위치다. 위로 펼쳐져 있으면 막대는 창의 아래쪽에 있다.
                WindowEvent::Moved(position) => {
                    let up = handle.state::<MiniDirection>().0.lock().map(|d| *d).unwrap_or(false);
                    let offset = match handle.get_webview_window(MINI) {
                        Some(w) if up => {
                            let bar = (MINI_HEIGHT * w.scale_factor().unwrap_or(1.0)) as i32;
                            w.outer_size().map(|s| s.height as i32 - bar).unwrap_or(0)
                        }
                        _ => 0,
                    };
                    mini.update(|s| {
                        s.x = Some(position.x);
                        s.y = Some(position.y + offset);
                    });
                }
                // 끌어 옮긴 뒤 다른 곳을 누르면 위치를 저장한다
                WindowEvent::Focused(false) | WindowEvent::Destroyed => mini.save(),
                _ => {}
            }
        });
    });
}

fn show_dashboard(app: &AppHandle) {
    show_window(app, false);
}

/// 대시보드 창은 열 때만 만들고 닫으면 없앤다. 창이 없을 때는 WebView가 메모리를 쓰지 않는다.
/// `settings`가 true면 설정 화면으로 연다.
fn show_window(app: &AppHandle, settings: bool) {
    if let Some(window) = app.get_webview_window(WINDOW) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        if settings {
            let _ = app.emit("open-settings", ());
        }
        return;
    }
    // 메뉴·트레이 이벤트 처리 중에 창을 바로 만들면 Windows에서 멈출 수 있어 다른 스레드에서 만든다
    let app = app.clone();
    let page = if settings { "index.html#settings" } else { "index.html" };
    std::thread::spawn(move || {
        let _ = WebviewWindowBuilder::new(&app, WINDOW, WebviewUrl::App(page.into()))
            .title("pr-nudge")
            .inner_size(1080.0, 640.0)
            .min_inner_size(640.0, 320.0)
            .build();
    });
}

fn toggle_dashboard(app: &AppHandle) {
    match app.get_webview_window(WINDOW) {
        Some(window) if window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(false) => {
            let _ = window.close();
        }
        _ => show_dashboard(app),
    }
}

fn build_menu(app: &AppHandle, snapshot: &Snapshot) -> tauri::Result<Menu<tauri::Wry>> {
    let menu = Menu::new(app)?;
    let waiting: Vec<&PullRequest> = snapshot.prs.iter().filter(|p| p.needs_me).take(10).collect();
    if waiting.is_empty() {
        menu.append(&MenuItem::with_id(app, "none", "내 리뷰를 기다리는 PR 없음", false, None::<&str>)?)?;
    }
    for pr in waiting {
        let mark = if pr.re_requested { "↻ " } else { "" };
        let label = format!("{mark}{}  {}", pr.key(), clip(&pr.title, 50)).replace('&', "&&");
        menu.append(&MenuItem::with_id(app, format!("pr:{}", pr.url), label, true, None::<&str>)?)?;
    }
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(app, "dashboard", "대시보드 열기", true, None::<&str>)?)?;
    let pinned = app.state::<Mini>().get().pinned;
    menu.append(&CheckMenuItem::with_id(app, "pin", "항상 위에 작게 띄우기", true, pinned, None::<&str>)?)?;
    menu.append(&MenuItem::with_id(app, "refresh", "지금 새로고침", true, None::<&str>)?)?;
    menu.append(&MenuItem::with_id(app, "settings", "설정", true, None::<&str>)?)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(app, "quit", "종료", true, None::<&str>)?)?;
    Ok(menu)
}

fn update_tray(app: &AppHandle) {
    let snapshot = app.state::<Engine>().snapshot();
    let Some(tray) = app.tray_by_id(TRAY_ID) else { return };
    let count = snapshot.needs_me_count();
    let error = snapshot.needs_login || (!snapshot.errors.is_empty() && snapshot.prs.is_empty());

    if let Ok(icon) = Image::from_bytes(tray_icon(count, error)) {
        let _ = tray.set_icon(Some(icon));
    }
    let tip = match snapshot.updated {
        _ if snapshot.needs_login => "pr-nudge · 로그인 필요".to_string(),
        Some(_) => format!("pr-nudge · 내 리뷰 대기 {count}건 · 열린 PR {}건", snapshot.prs.len()),
        None => "pr-nudge · 불러오는 중".to_string(),
    };
    let _ = tray.set_tooltip(Some(tip));
    if let Ok(menu) = build_menu(app, &snapshot) {
        let _ = tray.set_menu(Some(menu));
    }
}

fn on_menu(app: &AppHandle, id: &str) {
    if let Some(url) = id.strip_prefix("pr:") {
        open_url(app, url);
        return;
    }
    match id {
        "dashboard" => show_dashboard(app),
        "pin" => set_pinned(app, !app.state::<Mini>().get().pinned),
        "refresh" => app.state::<Engine>().refresh_now(),
        "settings" => show_window(app, true),
        "quit" => {
            app.state::<Mini>().save();
            app.state::<Engine>().stop();
            app.exit(0);
        }
        _ => {}
    }
}

struct AppSink {
    app: AppHandle,
}

impl Sink for AppSink {
    fn notify(&self, notice: Notice) {
        let _ = self
            .app
            .notification()
            .builder()
            .title(clip(&notice.title, 62))
            .body(clip(&notice.body, 250))
            .extra("url", notice.url.unwrap_or_default())
            .show();
    }

    fn updated(&self) {
        let app = self.app.clone();
        let _ = self.app.run_on_main_thread(move || update_tray(&app));
        let _ = self.app.emit("snapshot-updated", ());
    }
}

fn group_index(pr: &PullRequest) -> usize {
    if pr.turn == Turn::NeedsMyReview {
        0
    } else if pr.mine {
        1
    } else {
        match pr.turn {
            Turn::WaitingReviewer => 2,
            Turn::AuthorAction => 3,
            Turn::ReadyToMerge => 4,
            _ => 5,
        }
    }
}

/// 리뷰어별로 몇 건을 쥐고 있는지. 한 사람에게 몰리는 것을 보기 위함.
fn reviewer_load(prs: &[PullRequest]) -> Vec<Value> {
    let mut load: BTreeMap<&str, usize> = BTreeMap::new();
    for pr in prs.iter().filter(|p| !p.is_draft) {
        for p in &pr.pending {
            *load.entry(&p.name).or_default() += 1;
        }
    }
    let mut sorted: Vec<(&str, usize)> = load.into_iter().collect();
    sorted.sort_by(|a, b| b.1.cmp(&a.1));
    sorted.into_iter().map(|(name, count)| json!({ "name": name, "count": count })).collect()
}

#[tauri::command]
fn get_snapshot(engine: tauri::State<'_, Engine>, mini: tauri::State<'_, Mini>) -> Value {
    let snapshot = engine.snapshot();
    let now = chrono::Utc::now();
    let me = snapshot.login.clone().unwrap_or_default();

    let mut prs: Vec<&PullRequest> = snapshot.prs.iter().collect();
    prs.sort_by(|a, b| {
        group_index(a).cmp(&group_index(b)).then_with(|| {
            if a.turn == Turn::NeedsMyReview {
                // 오래 기다린 요청이 위로
                a.my_request_since.unwrap_or(a.updated_at).cmp(&b.my_request_since.unwrap_or(b.updated_at))
            } else {
                b.updated_at.cmp(&a.updated_at)
            }
        })
    });

    let rows: Vec<Value> = prs
        .iter()
        .map(|pr| {
            let involved = pr.mine || pr.needs_me || pr.reviews.iter().any(|r| r.author.eq_ignore_ascii_case(&me));
            json!({
                "key": pr.key(),
                "repo": pr.repo,
                "number": pr.number,
                "title": pr.title,
                "url": pr.url,
                "author": pr.author,
                "mine": pr.mine,
                "group": group_index(pr),
                "status": pr.status,
                "updated": format!("{} 전", model::age(now - pr.updated_at)),
                "needsMe": pr.needs_me,
                "snoozed": pr.needs_me && engine.is_snoozed(&pr.key()),
                "stale": pr.stale,
                "problem": pr.has_problem(),
                "involved": involved,
                "turn": match pr.turn {
                    Turn::NeedsMyReview => "needsMe",
                    Turn::WaitingReviewer => "waiting",
                    Turn::AuthorAction => "author",
                    Turn::ReadyToMerge => "ready",
                    Turn::Draft => "draft",
                },
                "reRequested": pr.re_requested,
                "viaTeam": pr.via_team_only,
                "ciFailed": pr.ci_state == "FAILURE" || pr.ci_state == "ERROR",
                "conflict": pr.mergeable == "CONFLICTING",
                // 내 리뷰를 기다리는 PR은 요청받은 뒤로, 나머지는 마지막 움직임 뒤로 지난 시간
                "age": model::age(now - if pr.needs_me { pr.my_request_since.unwrap_or(pr.updated_at) } else { pr.updated_at }),
                "waitingOn": pr.pending.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
            })
        })
        .collect();

    json!({
        "login": snapshot.login,
        "repoCount": snapshot.repo_count,
        "prCount": snapshot.prs.len(),
        "needsMeCount": snapshot.needs_me_count(),
        "myActionCount": snapshot.prs.iter().filter(|p| p.mine && p.turn == Turn::AuthorAction).count(),
        "myReadyCount": snapshot.prs.iter().filter(|p| p.mine && p.turn == Turn::ReadyToMerge).count(),
        "pinned": mini.get().pinned,
        "auth": snapshot.auth,
        "updated": snapshot.updated.map(|t| t.format("%H:%M").to_string()),
        "rateRemaining": snapshot.rate_remaining,
        "errors": snapshot.errors,
        "needsLogin": snapshot.needs_login,
        "needsOrgApproval": snapshot.needs_org_approval,
        "appLoginAvailable": !auth::CLIENT_ID.is_empty(),
        "load": reviewer_load(&snapshot.prs),
        "prs": rows,
    })
}

#[tauri::command]
fn refresh(engine: tauri::State<'_, Engine>) {
    engine.refresh_now();
}

#[tauri::command]
fn snooze(engine: tauri::State<'_, Engine>, key: String) {
    engine.snooze(&key);
}

#[tauri::command]
fn open_pr(app: AppHandle, url: String) {
    open_url(&app, &url);
}

/// 앱 로그인을 시작한다. 브라우저에 입력할 코드를 돌려주고, 승인을 기다리는 일은 뒤에서 계속한다.
/// 결과는 "login-result" 이벤트로 알린다.
#[tauri::command(async)]
fn login_start(app: AppHandle) -> Result<Value, String> {
    let agent = github::new_agent()?;
    let code = auth::request_device_code(&agent)?;
    let mine = app.state::<LoginState>().generation.fetch_add(1, Ordering::SeqCst) + 1;
    let info = json!({ "userCode": code.user_code, "verificationUri": code.verification_uri });
    open_url(&app, &code.verification_uri);

    let handle = app.clone();
    std::thread::spawn(move || {
        let generation = &handle.state::<LoginState>().generation;
        let result = auth::wait_for_token(&agent, &code, generation, mine).and_then(|token| auth::store_token(&token));
        if generation.load(Ordering::SeqCst) != mine {
            return; // 취소됐거나 새 로그인이 시작됐다
        }
        match result {
            Ok(()) => {
                handle.state::<Engine>().reset_auth();
                let _ = handle.emit("login-result", json!({ "ok": true }));
            }
            Err(message) => {
                let _ = handle.emit("login-result", json!({ "ok": false, "message": message }));
            }
        }
    });
    Ok(info)
}

/// 로그인 화면이 다음 단계를 고르는 데 쓰는 PC 상태.
#[tauri::command(async)]
fn login_status() -> Value {
    json!({ "ghInstalled": auth::gh_path().is_some(), "appLoginAvailable": !auth::CLIENT_ID.is_empty() })
}

/// GitHub CLI 설치를 터미널 창에서 시작한다. 패키지 관리자가 없으면 다운로드 페이지를 연다.
#[tauri::command(async)]
fn install_gh(app: AppHandle) -> &'static str {
    if auth::start_gh_install() {
        "terminal"
    } else {
        let _ = app.opener().open_url("https://cli.github.com", None::<&str>);
        "web"
    }
}

/// GitHub CLI의 웹 로그인을 대신 진행한다. 브라우저에 입력할 코드를 돌려주고,
/// 승인을 기다리는 일은 뒤에서 계속한다. 결과는 "login-result" 이벤트로 알린다.
#[tauri::command(async)]
fn gh_login_start(app: AppHandle) -> Result<Value, String> {
    let mine = app.state::<LoginState>().generation.fetch_add(1, Ordering::SeqCst) + 1;
    let (tx, rx) = std::sync::mpsc::channel::<Result<(String, String), String>>();
    let handle = app.clone();
    std::thread::spawn(move || {
        let generation = &handle.state::<LoginState>().generation;
        let code_tx = tx.clone();
        let result = auth::gh_login(generation, mine, move |code, uri| {
            let _ = code_tx.send(Ok((code, uri)));
        });
        if let Err(message) = &result {
            let _ = tx.send(Err(message.clone())); // 코드를 받기 전에 실패한 경우 명령에 알린다
        }
        if generation.load(Ordering::SeqCst) != mine {
            return; // 취소됐거나 새 로그인이 시작됐다
        }
        match result {
            Ok(()) => {
                handle.state::<Engine>().reset_auth();
                let _ = handle.emit("login-result", json!({ "ok": true }));
            }
            Err(message) => {
                let _ = handle.emit("login-result", json!({ "ok": false, "message": message }));
            }
        }
    });

    match rx.recv_timeout(std::time::Duration::from_secs(30)) {
        Ok(Ok((code, uri))) => {
            open_url(&app, &uri);
            Ok(json!({ "userCode": code, "verificationUri": uri }))
        }
        Ok(Err(message)) => Err(message),
        Err(_) => {
            app.state::<LoginState>().generation.fetch_add(1, Ordering::SeqCst);
            Err("GitHub CLI가 로그인 코드를 내주지 않았습니다. 터미널에서 'gh auth login'을 실행해 보세요.".into())
        }
    }
}

#[tauri::command]
fn login_cancel(login: tauri::State<'_, LoginState>) {
    login.generation.fetch_add(1, Ordering::SeqCst);
}

/// 로그아웃한다. GitHub CLI 로그인을 쓰고 있었다면 CLI에서도 로그아웃되고, 앱에 저장한 토큰도 지운다.
#[tauri::command(async)]
fn logout(engine: tauri::State<'_, Engine>) -> Result<(), String> {
    let result = match auth::current() {
        Some((_, auth::Source::Gh)) => auth::gh_logout(engine.snapshot().login.as_deref()),
        _ => Ok(()),
    };
    auth::clear_token();
    engine.reset_auth();
    result
}

/// 로그인한 계정이 접근할 수 있는 저장소 목록.
#[tauri::command(async)]
fn list_repos() -> Result<Vec<Value>, String> {
    github::list_repos()
}

#[tauri::command]
fn set_pin(app: AppHandle, pinned: bool) {
    set_pinned(&app, pinned);
}

#[tauri::command]
fn open_dashboard(app: AppHandle) {
    show_dashboard(&app);
}

/// 작은 창의 높이를 바꾼다. 화면 아래쪽에 있으면 위로 펼쳐서 화면 밖으로 나가지 않게 한다.
/// 위로 펼쳤으면 "up", 아래로 펼쳤으면 "down".
#[tauri::command]
fn mini_resize(app: AppHandle, height: f64) -> &'static str {
    let Some(window) = app.get_webview_window(MINI) else { return "down" };
    let scale = window.scale_factor().unwrap_or(1.0);
    let (Ok(position), Ok(size)) = (window.outer_position(), window.outer_size()) else { return "down" };
    let new_height = (height.clamp(MINI_HEIGHT, MINI_MAX_HEIGHT) * scale).round() as u32;

    // 접힌 상태의 막대가 화면 가운데보다 아래에 있으면 위로 펼친다. 막대는 창의 위(아래로 펼침) 또는 아래(위로 펼침)에 붙어 있다.
    let bar = (MINI_HEIGHT * scale) as i32;
    let was_up = app.state::<MiniDirection>().0.lock().map(|d| *d).unwrap_or(false);
    let bar_top = if was_up { position.y + size.height as i32 - bar } else { position.y };
    let up = window.current_monitor().ok().flatten().is_some_and(|m| bar_top + bar / 2 > m.position().y + m.size().height as i32 / 2);
    let top = if up { bar_top + bar - new_height as i32 } else { bar_top };

    let _ = window.set_size(PhysicalSize::new(size.width, new_height));
    let _ = window.set_position(PhysicalPosition::new(position.x, top));
    if let Ok(mut direction) = app.state::<MiniDirection>().0.lock() {
        *direction = up && new_height as i32 > bar;
    }
    if up { "up" } else { "down" }
}

/// 작은 창이 지금 위로 펼쳐져 있는지. 접을 때 막대의 위치를 되찾는 데 쓴다.
#[derive(Default)]
struct MiniDirection(Mutex<bool>);

#[tauri::command]
fn get_settings(app: AppHandle, engine: tauri::State<'_, Engine>) -> Result<Value, String> {
    let snapshot = engine.snapshot();
    Ok(json!({
        "config": config::load_raw()?,
        "autostart": app.autolaunch().is_enabled().unwrap_or(false),
        "configPath": config::config_path().to_string_lossy(),
        "login": snapshot.login,
        "auth": snapshot.auth,
        "needsLogin": snapshot.needs_login,
        "pinned": app.state::<Mini>().get().pinned,
    }))
}

#[tauri::command]
fn save_settings(app: AppHandle, engine: tauri::State<'_, Engine>, config: config::Raw, autostart: bool) -> Result<(), String> {
    config::save_raw(config)?;
    let auto = app.autolaunch();
    if auto.is_enabled().unwrap_or(false) != autostart {
        let result = if autostart { auto.enable() } else { auto.disable() };
        result.map_err(|e| format!("자동 실행 설정을 바꾸지 못했습니다: {e}"))?;
    }
    engine.refresh_now();
    Ok(())
}

/// GitHub에서 이 앱에 준 권한과 조직별 승인 상태를 보여주는 페이지를 연다.
#[tauri::command]
fn open_app_permissions(app: AppHandle) {
    open_url(&app, &format!("https://github.com/settings/connections/applications/{}", auth::CLIENT_ID));
}

#[tauri::command]
fn open_config_file(app: AppHandle) {
    let _ = app.opener().open_path(config::config_path().to_string_lossy(), None::<&str>);
}

/// 한 번 조회해 표준 출력에 요약을 쓴다. 트레이 없이 상태만 확인할 때 쓴다.
fn print_once() -> i32 {
    match Engine::new().run_once() {
        Ok(snapshot) => {
            println!(
                "{} · 저장소 {}개 · 열린 PR {}건 · 내 리뷰 대기 {}건",
                snapshot.login.as_deref().unwrap_or("?"),
                snapshot.repo_count,
                snapshot.prs.len(),
                snapshot.needs_me_count()
            );
            for pr in &snapshot.prs {
                println!("[{:?}] {} | {} | {} | {}", pr.turn, pr.key(), pr.author, pr.status, clip(&pr.title, 60));
            }
            for error in &snapshot.errors {
                println!("오류: {error}");
            }
            if snapshot.errors.is_empty() { 0 } else { 1 }
        }
        Err(message) => {
            println!("오류: {message}");
            1
        }
    }
}

fn main() {
    let config_created = config::ensure_file();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--once") {
        std::process::exit(print_once());
    }
    let show_at_start = args.iter().any(|a| a == "--show");
    let show_settings = args.iter().any(|a| a == "--settings");

    let app = tauri::Builder::default()
        // 이미 실행 중이면 새로 띄우지 않고 기존 인스턴스의 대시보드를 연다
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_dashboard(app)))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, None))
        .manage(Engine::new())
        .manage(LoginState::default())
        .manage(Mini::load())
        .manage(MiniDirection::default())
        .invoke_handler(tauri::generate_handler![
            get_snapshot,
            refresh,
            snooze,
            open_pr,
            login_status,
            install_gh,
            gh_login_start,
            login_start,
            login_cancel,
            logout,
            list_repos,
            set_pin,
            open_dashboard,
            mini_resize,
            get_settings,
            save_settings,
            open_app_permissions,
            open_config_file
        ])
        .setup(move |app| {
            let handle = app.handle().clone();

            // 메뉴 막대 앱으로 동작한다(Dock 아이콘 없음)
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            // 알림 클릭: PR 주소가 있으면 브라우저로, 없으면(묶음 알림) 대시보드로
            let click = handle.clone();
            app.notification().on_action(move |performed| {
                let url = performed
                    .notification()
                    .and_then(|n| n.extra().get("url"))
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string();
                if url.is_empty() {
                    show_dashboard(&click);
                } else {
                    open_url(&click, &url);
                }
            })?;

            let menu = build_menu(&handle, &Snapshot::default())?;
            TrayIconBuilder::with_id(TRAY_ID)
                .icon(Image::from_bytes(ICON_OK)?)
                .tooltip("pr-nudge · 불러오는 중")
                .menu(&menu)
                // Windows는 왼쪽 클릭으로 대시보드를 여닫고, macOS는 관례대로 메뉴를 연다
                .show_menu_on_left_click(cfg!(target_os = "macos"))
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                        if !cfg!(target_os = "macos") {
                            toggle_dashboard(tray.app_handle());
                        }
                    }
                })
                .build(app)?;
            app.on_menu_event(|app, event| on_menu(app, event.id().as_ref()));

            app.state::<Engine>().start(Arc::new(AppSink { app: handle.clone() }));

            if config_created {
                let _ = app
                    .notification()
                    .builder()
                    .title("pr-nudge 시작")
                    .body("트레이 아이콘 메뉴의 '설정'에서 감시할 저장소를 추가하세요.")
                    .show();
            }
            if app.state::<Mini>().get().pinned {
                show_mini(&handle);
            }
            if show_settings {
                show_window(&handle, true);
            } else if show_at_start {
                show_dashboard(&handle);
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("pr-nudge를 시작하지 못했습니다");

    app.run(|_app, event| {
        // 창을 모두 닫아도 트레이에서 계속 돈다. 종료는 트레이 메뉴에서만 한다.
        if let RunEvent::ExitRequested { api, code, .. } = event {
            if code.is_none() {
                api.prevent_exit();
            }
        }
    });
}
