// PR Nudge: 연결된 저장소의 PR 상태를 트레이에서 보여주고, 내 리뷰를 기다리는 PR을 계속 알려준다.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod auth;
mod clock;
mod config;
mod engine;
mod github;
mod model;
mod practice;
mod update;

use engine::{Engine, Notice, Sink, Snapshot};
use model::{clip, PullRequest, Turn};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_notification::NotificationExt as _;
use tauri_plugin_opener::OpenerExt as _;

/// 자동 실행으로 등록할 때 붙이는 인자.
const AUTOSTART_FLAG: &str = "--autostart";
const TRAY_ID: &str = "main";
const WINDOW: &str = "main";
const MINI: &str = "mini";
const SETTINGS: &str = "settings";
const MINI_WIDTH: f64 = 380.0;
const MINI_HEIGHT: f64 = 82.0;
const MINI_MAX_HEIGHT: f64 = 460.0;
/// 펼친 목록이 이보다 좁아질 자리에서는 창을 위로 올린다. PR 서너 줄 높이.
const MINI_MIN_LIST: f64 = 200.0;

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

/// 작업표시줄 아이콘 위에 얹는 배지. 트레이 아이콘의 배지와 같은 그림이다.
#[cfg(target_os = "windows")]
const OVERLAY_ERROR: &[u8] = include_bytes!("../icons/overlay/error.png");
#[cfg(target_os = "windows")]
const OVERLAY_COUNT: [&[u8]; 10] = [
    include_bytes!("../icons/overlay/1.png"),
    include_bytes!("../icons/overlay/2.png"),
    include_bytes!("../icons/overlay/3.png"),
    include_bytes!("../icons/overlay/4.png"),
    include_bytes!("../icons/overlay/5.png"),
    include_bytes!("../icons/overlay/6.png"),
    include_bytes!("../icons/overlay/7.png"),
    include_bytes!("../icons/overlay/8.png"),
    include_bytes!("../icons/overlay/9.png"),
    include_bytes!("../icons/overlay/9plus.png"),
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
        // 브라우저를 띄우는 데 시간이 걸려도 화면이 굳지 않게 다른 스레드에서 연다
        let (app, url) = (app.clone(), url.to_string());
        std::thread::spawn(move || {
            let _ = app.opener().open_url(url, None::<&str>);
        });
    }
}

/// 진행 중인 로그인을 구분하는 번호. 취소하거나 새로 시작하면 올라가서 이전 대기를 멈춘다.
#[derive(Default)]
struct LoginState {
    generation: AtomicU64,
}

/// 막대의 상태. 마지막 위치(물리 픽셀)와 항상 위에 둘지를 기억한다.
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct MiniState {
    /// 막대를 다른 창보다 항상 위에 둘지
    on_top: bool,
    x: Option<i32>,
    y: Option<i32>,
}

impl Default for MiniState {
    fn default() -> Self {
        MiniState { on_top: true, x: None, y: None }
    }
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

/// 새 소식이 와서 사용자의 확인을 기다리는 중인지. 확인할 때까지 막대와 트레이 아이콘이 깜빡인다.
#[derive(Default)]
struct Attention {
    on: AtomicBool,
    blinking: AtomicBool,
}

/// 트레이 아이콘이 깜빡일 때 번갈아 보이는 호박색 원. 경고의 빨강보다 부드럽지만 눈에는 띈다.
fn alert_icon() -> Image<'static> {
    const SIZE: u32 = 32;
    let mut rgba = vec![0u8; (SIZE * SIZE * 4) as usize];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (dx, dy) = (x as f32 + 0.5 - 16.0, y as f32 + 0.5 - 16.0);
            let alpha = (14.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0);
            let i = ((y * SIZE + x) * 4) as usize;
            rgba[i..i + 4].copy_from_slice(&[0xF5, 0x9E, 0x0B, (alpha * 255.0) as u8]);
        }
    }
    Image::new_owned(rgba, SIZE, SIZE)
}

/// 알림을 보낼 만한 소식이 왔을 때 부른다. 막대, 트레이 아이콘, (전체 보기 창이 열려 있으면) 작업표시줄이 깜빡이기 시작한다.
fn start_attention(app: &AppHandle) {
    let attention = app.state::<Attention>();
    attention.on.store(true, Ordering::SeqCst);
    let _ = app.emit("attention", true);
    // 작은 창은 작업표시줄에 나오는 설정일 때만 그 아이콘을 깜빡인다
    let labels: &[&str] = if hides_to_taskbar() { &[WINDOW, MINI] } else { &[WINDOW] };
    for label in labels {
        if let Some(window) = app.get_webview_window(label) {
            let _ = window.request_user_attention(Some(tauri::UserAttentionType::Critical));
        }
    }
    if attention.blinking.swap(true, Ordering::SeqCst) {
        return; // 이미 깜빡이는 중
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let mut lit = false;
        while app.state::<Attention>().on.load(Ordering::SeqCst) {
            lit = !lit;
            let handle = app.clone();
            let _ = app.run_on_main_thread(move || {
                let Some(tray) = handle.tray_by_id(TRAY_ID) else { return };
                if !handle.state::<Attention>().on.load(Ordering::SeqCst) {
                    return;
                }
                let _ = tray.set_icon(if lit { Some(alert_icon()) } else { normal_icon(&handle) });
            });
            std::thread::sleep(std::time::Duration::from_millis(700));
        }
        app.state::<Attention>().blinking.store(false, Ordering::SeqCst);
        refresh_tray(&app);
    });
}

/// 사용자가 확인했다. 깜빡임을 모두 멈춘다.
fn acknowledge_attention(app: &AppHandle) {
    if !app.state::<Attention>().on.swap(false, Ordering::SeqCst) {
        return;
    }
    let _ = app.emit("attention", false);
    for label in [WINDOW, MINI] {
        if let Some(window) = app.get_webview_window(label) {
            let _ = window.request_user_attention(None);
        }
    }
    refresh_tray(app);
}

/// 트레이와 작업표시줄이 오류로 보여 줄 상태인지. 로그인이 풀렸거나, 아무것도 불러오지 못했을 때.
fn in_error(snapshot: &Snapshot) -> bool {
    snapshot.needs_login || (!snapshot.errors.is_empty() && snapshot.prs.is_empty())
}

/// 지금 상태에 맞는 평소의 트레이 아이콘.
fn normal_icon(app: &AppHandle) -> Option<Image<'static>> {
    let snapshot = app.state::<Engine>().snapshot();
    Image::from_bytes(tray_icon(snapshot.todo_count(), in_error(&snapshot))).ok()
}

/// 작업표시줄(Windows)과 Dock(macOS)의 앱 아이콘에 트레이와 같은 상태를 얹는다.
/// 확인할 PR이 있으면 그 수, 오류면 느낌표, 없으면 아무것도 얹지 않는다.
/// 작은 창은 "작업표시줄로 최소화" 설정일 때만 작업표시줄에 나온다.
fn update_taskbar(app: &AppHandle, snapshot: &Snapshot) {
    let (count, error) = (snapshot.todo_count(), in_error(snapshot));
    #[cfg(target_os = "windows")]
    for label in [MINI, WINDOW, SETTINGS] {
        let Some(window) = app.get_webview_window(label) else { continue };
        let bytes = match (error, count) {
            (true, _) => Some(OVERLAY_ERROR),
            (false, 0) => None,
            (false, n) => Some(OVERLAY_COUNT[n.min(10) - 1]),
        };
        let _ = window.set_overlay_icon(bytes.and_then(|b| Image::from_bytes(b).ok()));
    }
    // Dock 배지는 앱 전체에 하나라서 아무 창에나 한 번만 건다
    #[cfg(target_os = "macos")]
    if let Some(window) = [MINI, WINDOW, SETTINGS].into_iter().find_map(|label| app.get_webview_window(label)) {
        let label = match (error, count) {
            (true, _) => Some("!".to_string()),
            (false, 0) => None,
            (false, n) if n > 9 => Some("9+".to_string()),
            (false, n) => Some(n.to_string()),
        };
        let _ = window.set_badge_label(label);
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let _ = (app, count, error);
}

fn refresh_tray(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || update_tray(&handle));
}

/// 막대를 항상 위에 둘지 바꾼다. 상태를 저장하고 열려 있는 창과 트레이에 알린다.
fn set_on_top(app: &AppHandle, on_top: bool) {
    let mini = app.state::<Mini>();
    mini.update(|s| s.on_top = on_top);
    mini.save();
    if let Some(window) = app.get_webview_window(MINI) {
        let _ = window.set_always_on_top(on_top);
    }
    let _ = app.emit("on-top-changed", on_top);
    refresh_tray(app);
}

/// 로그인이 안 됐거나 연결된 저장소가 없으면 앱이 할 수 있는 일이 없다.
fn setup_needed() -> bool {
    auth::current().is_none() || config::load_raw().map(|c| c.repos.is_empty()).unwrap_or(true)
}

/// 사람이 앱을 열었을 때: 첫 설정이 끝나지 않았으면 설정 흐름을, 끝났으면 막대를 띄운다.
fn open_app(app: &AppHandle) {
    let app = app.clone();
    // 로그인 확인이 GitHub CLI를 실행하므로 다른 스레드에서 한다
    std::thread::spawn(move || {
        if setup_needed() {
            show_window(&app, View::Setup);
        } else {
            show_mini(&app);
        }
    });
}

/// 창을 만드는 동안 잡는 잠금. 창은 다른 스레드에서 만들기 때문에, 트레이를 연달아 누르면
/// 두 스레드가 모두 "아직 창이 없다"고 보고 같은 창을 두 개 만들 수 있다. 한 번에 하나만 만들고,
/// 잠금을 잡은 뒤에 창이 그새 생겼는지 다시 본다.
static OPENING: Mutex<()> = Mutex::new(());

fn show_mini(app: &AppHandle) {
    check_update_on_open(app);
    open_mini(app, false);
}

/// 새 소식이 왔을 때 숨겨 둔 막대를 다시 띄운다. 쓰던 창의 포커스는 가져가지 않고, 이미 떠 있으면 건드리지 않는다.
fn show_mini_quietly(app: &AppHandle) {
    open_mini(app, true);
}

/// 포커스를 가져가지 않고 창을 보인다. `show()`는 Windows에서 창을 활성화하므로 따로 부른다.
fn show_without_focus(window: &tauri::WebviewWindow) {
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        extern "system" {
            fn ShowWindow(hwnd: *mut std::ffi::c_void, command: i32) -> i32;
        }
        const SW_SHOWNOACTIVATE: i32 = 4;
        if let Ok(hwnd) = window.hwnd() {
            unsafe { ShowWindow(hwnd.0 as *mut std::ffi::c_void, SW_SHOWNOACTIVATE) };
            return;
        }
    }
    let _ = window.show();
}

fn theme_choice() -> String {
    config::load_raw().map(|c| c.theme).unwrap_or_else(|_| "system".into())
}

/// 설정이 밝게/어둡게로 고정돼 있으면 그 테마, 시스템을 따르면 None.
fn forced_theme(choice: &str) -> Option<tauri::Theme> {
    match choice {
        "dark" => Some(tauri::Theme::Dark),
        "light" => Some(tauri::Theme::Light),
        _ => None,
    }
}

/// 창 크기가 바뀌는 순간 새로 드러나는 자리가 흰색으로 번쩍이지 않게, 화면 바탕과 같은 색을 깔아 둔다.
fn paint_mini_background(window: &tauri::WebviewWindow, choice: &str) {
    let dark = match forced_theme(choice) {
        Some(theme) => theme == tauri::Theme::Dark,
        None => window.theme().is_ok_and(|t| t == tauri::Theme::Dark),
    };
    let surface = if dark { tauri::window::Color(0x1f, 0x20, 0x23, 255) } else { tauri::window::Color(255, 255, 255, 255) };
    let _ = window.set_background_color(Some(surface));
}

/// 설정의 테마를 모든 창에 적용한다: 창 테두리는 여기서, 화면 색은 각 창이 theme-changed를 받아 바꾼다.
fn apply_theme(app: &AppHandle) {
    let choice = theme_choice();
    app.set_theme(forced_theme(&choice));
    if let Some(window) = app.get_webview_window(MINI) {
        paint_mini_background(&window, &choice);
    }
    let _ = app.emit("theme-changed", choice);
}

#[tauri::command]
fn get_theme() -> String {
    theme_choice()
}

/// 작은 창의 "–"가 작업표시줄로 최소화하는 설정인지. 아니면 트레이로 숨긴다.
fn hides_to_taskbar() -> bool {
    config::load_raw().map(|c| c.hide_to == "taskbar").unwrap_or(false)
}

/// 작은 창을 치운다. 설정에 따라 작업표시줄로 최소화하거나, 창을 없애 트레이에만 남긴다.
fn hide_mini(app: &AppHandle) {
    let Some(window) = app.get_webview_window(MINI) else { return };
    if hides_to_taskbar() {
        let _ = window.minimize();
    } else {
        let _ = window.close();
    }
}

/// 떠 있는 작은 창에 "숨길 때" 설정을 맞춘다. 설정을 바꾼 직후에 부른다.
fn apply_hide_to(app: &AppHandle) {
    let Some(window) = app.get_webview_window(MINI) else { return };
    let taskbar = hides_to_taskbar();
    let _ = window.set_minimizable(taskbar);
    let _ = window.set_skip_taskbar(!taskbar);
    // 최소화해 둔 채로 트레이 쪽으로 바꾸면 창을 다시 올릴 길이 없어진다
    if !taskbar && window.is_minimized().unwrap_or(false) {
        let _ = window.close();
    }
    refresh_tray(app);
}

fn open_mini(app: &AppHandle, quiet: bool) {
    let exists = move |app: &AppHandle| {
        if !quiet {
            return focus(app, MINI);
        }
        let Some(window) = app.get_webview_window(MINI) else { return false };
        // 작업표시줄에 내려가 있으면 포커스를 가져가지 않고 올린다
        if window.is_minimized().unwrap_or(false) {
            #[cfg(not(windows))]
            let _ = window.unminimize();
            show_without_focus(&window);
        }
        true
    };
    if exists(app) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let _opening = OPENING.lock();
        if exists(&app) {
            return;
        }
        let saved = app.state::<Mini>().get();
        let taskbar = hides_to_taskbar();
        let Ok(window) = WebviewWindowBuilder::new(&app, MINI, WebviewUrl::App("mini.html".into()))
            .title("PR Nudge")
            .inner_size(MINI_WIDTH, MINI_HEIGHT)
            .decorations(false)
            .resizable(false)
            .maximizable(false)
            .minimizable(taskbar)
            .always_on_top(saved.on_top)
            .skip_taskbar(!taskbar)
            .shadow(true)
            .visible(false)
            .focused(!quiet)
            .build()
        else {
            return;
        };
        paint_mini_background(&window, &theme_choice());
        if let Some(position) = mini_position(&app, saved) {
            let _ = window.set_position(position);
        }
        if quiet {
            show_without_focus(&window);
        } else {
            let _ = window.show();
        }
        // 작업표시줄에 나오는 설정이면 그 아이콘에도 지금 상태를 얹는다
        refresh_tray(&app);

        let handle = app.clone();
        window.on_window_event(move |event| {
            let mini = handle.state::<Mini>();
            match event {
                // 기억하는 것은 접힌 막대의 위치다. 펼치느라 올라가 있으면 그만큼 아래다.
                WindowEvent::Moved(position) => {
                    let minimized = handle.get_webview_window(MINI).is_some_and(|w| w.is_minimized().unwrap_or(false));
                    if minimized || position.x <= -30000 || position.y <= -30000 {
                        return;
                    }
                    let offset = handle.state::<MiniLift>().0.lock().map(|l| *l).unwrap_or(0);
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

/// 큰 창에 처음 보여줄 화면.
#[derive(Clone, Copy, PartialEq)]
enum View {
    /// 전체 보기: 연결된 저장소의 열린 PR 전부
    Overview,
    /// 첫 설정 흐름: 로그인하고 저장소를 하나 이상 고른다
    Setup,
}

/// 큰 창은 열 때만 만들고 닫으면 없앤다. 창이 없을 때는 WebView가 메모리를 쓰지 않는다.
/// 이미 열려 있으면 보던 화면을 바꾸지 않고 앞으로 가져오기만 한다.
fn show_window(app: &AppHandle, view: View) {
    if focus(app, WINDOW) {
        return;
    }
    // 메뉴·트레이 이벤트 처리 중에 창을 바로 만들면 Windows에서 멈출 수 있어 다른 스레드에서 만든다
    let app = app.clone();
    let page = if view == View::Setup { "index.html#setup" } else { "index.html" };
    std::thread::spawn(move || {
        let _opening = OPENING.lock();
        if focus(&app, WINDOW) {
            return;
        }
        let _ = WebviewWindowBuilder::new(&app, WINDOW, WebviewUrl::App(page.into()))
            .title("PR Nudge")
            .inner_size(1080.0, 640.0)
            .min_inner_size(640.0, 320.0)
            .build();
        // 새로 뜬 창의 작업표시줄 아이콘에도 지금 상태를 얹는다
        refresh_tray(&app);
    });
}

/// 설정은 별도 창으로 연다.
fn show_settings(app: &AppHandle) {
    check_update_on_open(app);
    if focus(app, SETTINGS) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let _opening = OPENING.lock();
        if focus(&app, SETTINGS) {
            return;
        }
        let _ = WebviewWindowBuilder::new(&app, SETTINGS, WebviewUrl::App("index.html#settings".into()))
            .title("PR Nudge 설정")
            .inner_size(780.0, 700.0)
            .min_inner_size(560.0, 360.0)
            .build();
        refresh_tray(&app);
    });
}

/// 창이 이미 있으면 앞으로 가져오고 true를 돌려준다.
fn focus(app: &AppHandle, label: &str) -> bool {
    let Some(window) = app.get_webview_window(label) else { return false };
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
    true
}

/// 트레이 아이콘 클릭: 막대가 떠 있으면 숨기고, 없거나 작업표시줄에 내려가 있으면 연다.
/// 여기서 숨기는 것은 설정과 상관없이 트레이로만 남기는 것이다. 작업표시줄에서도 치우고 싶을 때 쓴다.
/// 더블클릭은 클릭 두 번으로 들어오므로, 바로 앞 클릭에 붙어 온 것은 무시한다. 안 그러면 열자마자 닫힌다.
fn toggle_app(app: &AppHandle) {
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    if let Ok(mut last) = LAST.lock() {
        let now = std::time::Instant::now();
        if last.is_some_and(|t| now.duration_since(t) < std::time::Duration::from_millis(500)) {
            return;
        }
        *last = Some(now);
    }
    match app.get_webview_window(MINI) {
        Some(window) if window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(false) => {
            let _ = window.close();
        }
        _ => open_app(app),
    }
}

fn build_menu(app: &AppHandle, snapshot: &Snapshot) -> tauri::Result<Menu<tauri::Wry>> {
    let menu = Menu::new(app)?;
    let todo: Vec<&PullRequest> = snapshot.prs.iter().filter(|p| p.todo).take(10).collect();
    if todo.is_empty() {
        menu.append(&MenuItem::with_id(app, "none", "확인할 PR 0", false, None::<&str>)?)?;
    }
    for pr in todo {
        let reason = if pr.re_requested { "재요청" } else { pr.todo_reason };
        let label = format!("[{reason}] {}  {}", pr.key(), clip(&pr.title, 50)).replace('&', "&&");
        menu.append(&MenuItem::with_id(app, format!("pr:{}", pr.url), label, true, None::<&str>)?)?;
    }
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    let state = app.state::<Mini>().get();
    menu.append(&MenuItem::with_id(app, "open", "열기", true, None::<&str>)?)?;
    menu.append(&MenuItem::with_id(app, "overview", "전체 보기", true, None::<&str>)?)?;
    menu.append(&CheckMenuItem::with_id(app, "on-top", "항상 다른 창 위에", true, state.on_top, None::<&str>)?)?;
    match mute_label(&app.state::<Engine>()) {
        Some(label) => menu.append(&MenuItem::with_id(app, "unmute", format!("알림 다시 켜기 ({label})"), true, None::<&str>)?)?,
        None => {
            let mute = Submenu::with_id(app, "mute", "알림 잠시 끄기", true)?;
            mute.append(&MenuItem::with_id(app, "mute:60", "1시간", true, None::<&str>)?)?;
            mute.append(&MenuItem::with_id(app, "mute:120", "2시간", true, None::<&str>)?)?;
            mute.append(&MenuItem::with_id(app, "mute:today", "오늘", true, None::<&str>)?)?;
            menu.append(&mute)?;
        }
    }
    menu.append(&MenuItem::with_id(app, "refresh", "지금 새로고침", true, None::<&str>)?)?;
    menu.append(&MenuItem::with_id(app, "settings", "설정", true, None::<&str>)?)?;
    if let Some(version) = app.state::<update::Updates>().available() {
        menu.append(&MenuItem::with_id(app, "update", format!("새 버전 {version} 설치"), true, None::<&str>)?)?;
    }
    if let Some(current) = practice::current() {
        let scenarios = Submenu::with_id(app, "practice", format!("연습 상황: {}", current.label()), true)?;
        for s in practice::Scenario::ALL {
            let label = format!("{} — {}", s.label(), s.hint());
            scenarios.append(&CheckMenuItem::with_id(app, format!("practice:{}", s.id()), label, true, s == current, None::<&str>)?)?;
        }
        menu.append(&PredefinedMenuItem::separator(app)?)?;
        menu.append(&scenarios)?;
    }
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(app, "quit", "종료", true, None::<&str>)?)?;
    Ok(menu)
}

fn update_tray(app: &AppHandle) {
    let snapshot = app.state::<Engine>().snapshot();
    let Some(tray) = app.tray_by_id(TRAY_ID) else { return };
    let count = snapshot.todo_count();

    // 깜빡이는 동안에는 깜빡임 쪽이 아이콘을 번갈아 바꾼다
    if !app.state::<Attention>().on.load(Ordering::SeqCst) {
        let _ = tray.set_icon(normal_icon(app));
    }
    let tip = match snapshot.updated {
        _ if snapshot.needs_login => "PR Nudge · 로그인 필요".to_string(),
        Some(_) => format!("PR Nudge · 확인할 PR {count} · 기다리는 PR {}", snapshot.waiting_count()),
        None => "PR Nudge · 불러오는 중".to_string(),
    };
    let tip = match practice::current() {
        Some(scenario) => format!("[연습: {}] {tip}", scenario.label()),
        None => tip,
    };
    let _ = tray.set_tooltip(Some(tip));
    update_taskbar(app, &snapshot);
    if let Ok(menu) = build_menu(app, &snapshot) {
        let _ = tray.set_menu(Some(menu));
    }
}

fn on_menu(app: &AppHandle, id: &str) {
    acknowledge_attention(app);
    if let Some(url) = id.strip_prefix("pr:") {
        open_url(app, url);
        return;
    }
    if let Some(length) = id.strip_prefix("mute:") {
        set_mute(app, Some(length.parse().ok()));
        return;
    }
    if let Some(scenario) = id.strip_prefix("practice:").and_then(practice::Scenario::from_id) {
        // 같은 상황을 다시 골라도 처음부터 다시 시작한다
        let engine = app.state::<Engine>();
        practice::start(scenario);
        engine.forget();
        engine.reset_auth();
        refresh_tray(app);
        return;
    }
    match id {
        "unmute" => set_mute(app, None),
        "open" => open_app(app),
        "overview" => show_window(app, View::Overview),
        "on-top" => set_on_top(app, !app.state::<Mini>().get().on_top),
        "refresh" => app.state::<Engine>().refresh_now(),
        "settings" => show_settings(app),
        "update" => start_update(app),
        "quit" => {
            app.state::<Mini>().save();
            app.state::<Engine>().stop();
            app.exit(0);
        }
        _ => {}
    }
}

/// 알림이 꺼져 있을 때 화면에 보여줄 말. "오늘"로 끈 것은 자정에 풀린다.
fn mute_label(engine: &Engine) -> Option<String> {
    let until = engine.muted_until()?.with_timezone(&chrono::Local);
    Some(if until.format("%H:%M").to_string() == "00:00" { "오늘 알림 끔".to_string() } else { until.format("%H:%M까지 끔").to_string() })
}

/// Some(Some(분)) 동안, Some(None)이면 오늘 하루 알림을 끈다. None이면 다시 켠다.
fn set_mute(app: &AppHandle, length: Option<Option<i64>>) {
    let engine = app.state::<Engine>();
    match length {
        Some(minutes) => engine.mute(minutes),
        None => engine.unmute(),
    }
    update_tray(app);
    let _ = app.emit("snapshot-updated", ());
}

struct AppSink {
    app: AppHandle,
}

impl Sink for AppSink {
    fn notify(&self, notice: Notice) {
        // 창과 트레이를 건드리는 일은 화면 스레드에 맡기고 기다리지 않는다.
        // 조회 스레드가 화면 스레드의 답을 기다리면, 화면 스레드가 엔진을 읽는 순간과 겹칠 때 앱이 멈춘다.
        let show = config::load_raw().map(|c| c.show_bar_on_news).unwrap_or(true);
        let app = self.app.clone();
        let _ = self.app.run_on_main_thread(move || {
            start_attention(&app);
            if show {
                show_mini_quietly(&app);
            }
        });
        let _ = self
            .app
            .notification()
            .builder()
            .title(clip(&format!("{}{}", if practice::active() { "[연습] " } else { "" }, notice.title), 62))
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

/// 확인할 PR이 언제부터 내 일이었는지. 리뷰 요청은 요청받은 때, 나머지는 마지막 움직임.
fn todo_since(pr: &PullRequest) -> chrono::DateTime<chrono::Utc> {
    if pr.needs_me { pr.my_request_since.unwrap_or(pr.updated_at) } else { pr.updated_at }
}

#[tauri::command]
fn get_snapshot(
    engine: tauri::State<'_, Engine>,
    mini: tauri::State<'_, Mini>,
    attention: tauri::State<'_, Attention>,
    updates: tauri::State<'_, update::Updates>,
) -> Value {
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
                "todo": pr.todo,
                "todoReason": pr.todo_reason,
                "waiting": pr.waiting,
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
        "todoCount": snapshot.todo_count(),
        "waitingCount": snapshot.waiting_count(),
        "oldestTodo": prs.iter().filter(|p| p.todo).map(|p| todo_since(p)).min().map(|since| model::age(now - since)),
        "muteLabel": mute_label(&engine),
        "onTop": mini.get().on_top,
        "hideTo": if hides_to_taskbar() { "taskbar" } else { "tray" },
        "practice": practice::current().map(|s| s.label()),
        "attention": attention.on.load(Ordering::SeqCst),
        "updateVersion": updates.available(),
        "updateInstalling": updates.installing(),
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

/// minutes가 없으면 오늘 하루.
#[tauri::command]
fn mute(app: AppHandle, minutes: Option<i64>) {
    set_mute(&app, Some(minutes));
}

#[tauri::command]
fn unmute(app: AppHandle) {
    set_mute(&app, None);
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
    if practice::active() {
        return Err("연습 모드에서는 로그아웃할 수 없습니다.".to_string());
    }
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

/// 전체 보기 창을 연다. 막대는 그대로 둔다.
#[tauri::command]
fn open_overview(app: AppHandle) {
    show_window(&app, View::Overview);
}

#[tauri::command]
fn set_always_on_top(app: AppHandle, on_top: bool) {
    set_on_top(&app, on_top);
}

#[tauri::command]
fn open_settings(app: AppHandle) {
    show_settings(&app);
}

/// 첫 설정 흐름을 연다. 큰 창이 이미 열려 있으면 그 창을 앞으로 가져온다.
#[tauri::command]
fn open_setup(app: AppHandle) {
    show_window(&app, View::Setup);
}

/// 사용자가 새 소식을 봤다. 깜빡임을 멈춘다.
#[tauri::command]
fn acknowledge(app: AppHandle) {
    acknowledge_attention(&app);
}

/// 작은 창의 "–": 설정에 따라 트레이로 숨기거나 작업표시줄로 최소화한다.
#[tauri::command]
fn hide_bar(app: AppHandle) {
    hide_mini(&app);
}

/// 첫 설정 흐름이 어느 단계인지 고르는 데 쓴다.
#[tauri::command(async)]
fn setup_state(engine: tauri::State<'_, Engine>) -> Value {
    json!({
        "loggedIn": auth::current().is_some(),
        "login": engine.snapshot().login,
        "appLoginAvailable": !auth::CLIENT_ID.is_empty(),
    })
}

/// 첫 설정을 마친다. 막대를 띄우고 설정 흐름이 있던 큰 창을 닫는다.
#[tauri::command]
fn finish_setup(app: AppHandle) {
    show_mini(&app);
    if let Some(window) = app.get_webview_window(WINDOW) {
        let _ = window.close();
    }
}

/// 막대 창의 높이를 바꾼다. 아래로 펼치는 것이 기본이고, 펼친 목록(`expanded_height`)이 아래에 들어갈
/// 자리가 없을 때만 위로 펼친다. 위로 펼치면(펼칠 것이면) "up", 아래면 "down".
#[tauri::command]
fn mini_resize(app: AppHandle, height: f64) {
    let Some(window) = app.get_webview_window(MINI) else { return };
    // 최소화된 동안에는 건드리지 않는다. 다시 올라오면 화면 쪽에서 한 번 더 부른다.
    if window.is_minimized().unwrap_or(false) {
        return;
    }
    let scale = window.scale_factor().unwrap_or(1.0);
    // 테두리와 그림자를 뺀 안쪽 크기로 계산한다. 바깥 크기를 다시 넣으면 접고 펼 때마다 창이 커진다.
    let Ok(position) = window.outer_position() else { return };
    let lift = app.state::<MiniLift>();
    let Ok(mut lifted) = lift.0.lock() else { return };

    let bar = (MINI_HEIGHT * scale).round() as i32;
    let wanted = (height.clamp(MINI_HEIGHT, MINI_MAX_HEIGHT) * scale).round() as i32;
    // 접힌 막대가 있어야 할 자리. 펼치느라 밀어 올렸으면 그만큼 아래다.
    let home = position.y + *lifted;

    // 항상 아래로 펼친다. 아래가 모자라면 목록을 그만큼 줄이고(안에서 스크롤),
    // PR 서너 줄도 안 들어갈 만큼 좁을 때만 창을 모자란 만큼 위로 올린다. 접으면 제자리로 돌아간다.
    let mut new_height = wanted;
    let mut top = home;
    if wanted > bar {
        if let Some(monitor) = window.current_monitor().ok().flatten() {
            // 작업표시줄을 뺀 영역 안에서 잰다
            let area = monitor.work_area();
            let bottom = area.position.y + area.size.height as i32;
            let room = bottom - home;
            let least = wanted.min(bar + (MINI_MIN_LIST * scale).round() as i32);
            if room >= least {
                new_height = wanted.min(room);
            } else {
                new_height = least;
                top = (bottom - least).max(area.position.y);
            }
        }
    }
    // 창을 옮기면 위치 저장이 따라 일어나므로, 올린 양을 먼저 적어 둔다
    *lifted = home - top;
    drop(lifted);

    let _ = window.set_size(PhysicalSize::new((MINI_WIDTH * scale).round() as u32, new_height as u32));
    let _ = window.set_position(PhysicalPosition::new(position.x, top));
}

/// 펼치느라 작은 창을 위로 올린 양(물리 픽셀). 접을 때 막대의 위치를 되찾는 데 쓴다.
#[derive(Default)]
struct MiniLift(Mutex<i32>);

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
        "onTop": app.state::<Mini>().get().on_top,
        "version": app.package_info().version.to_string(),
        "updateVersion": app.state::<update::Updates>().available(),
    }))
}

/// 새 버전이 있는지 확인하고, 결과를 열려 있는 창과 트레이에 알린다.
async fn look_for_update(app: &AppHandle) -> Result<Option<String>, String> {
    let before = app.state::<update::Updates>().available();
    let found = update::check(app).await?;
    if found != before {
        // 여기는 화면 스레드가 아니다. 트레이는 화면 스레드에 맡기고 기다리지 않는다.
        refresh_tray(app);
        let _ = app.emit("snapshot-updated", ());
    }
    Ok(found)
}

/// 사람이 창을 띄울 때 부른다. 마지막 확인에서 한 시간이 지났으면 새 버전이 있는지 다시 본다.
fn check_update_on_open(app: &AppHandle) {
    if cfg!(debug_assertions) || practice::active() || !app.state::<update::Updates>().stale(update::CHECK_ON_OPEN_AFTER) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let _ = look_for_update(&app).await;
    });
}

/// 설정의 "업데이트 확인". 새 버전이 있으면 그 버전을 돌려준다. 실패하면 원인(영어)을 그대로 돌려주고, 화면은 그것을 풍선말로만 보여준다.
#[tauri::command]
async fn check_update(app: AppHandle) -> Result<Option<String>, String> {
    look_for_update(&app).await
}

/// 새 버전을 내려받아 설치하기 시작한다. 진행과 실패는 "update-state"로 알린다.
fn start_update(app: &AppHandle) {
    // 설치 파일이 앱을 끄므로 창 위치를 먼저 적어 둔다
    app.state::<Mini>().save();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let _ = app.emit("update-state", json!({ "installing": true }));
        match update::install(&app).await {
            // 설치가 끝났는데 아직 살아 있으면(macOS) 새 버전으로 다시 켠다
            Ok(true) => {
                app.state::<Engine>().stop();
                app.restart();
            }
            Ok(false) => {}
            Err(message) => {
                let _ = app.emit("update-state", json!({ "installing": false, "error": "업데이트하지 못했습니다. 잠시 뒤 다시 시도해 주세요.", "detail": message }));
            }
        }
    });
}

#[tauri::command]
fn install_update(app: AppHandle) {
    start_update(&app);
}

#[tauri::command]
fn save_settings(app: AppHandle, engine: tauri::State<'_, Engine>, mut config: config::Raw, autostart: bool) -> Result<(), String> {
    config.autostart = Some(autostart);
    config::save_raw(config)?;
    let auto = app.autolaunch();
    // 연습 모드에서 바꾼 설정이 실제 자동 실행 등록을 건드리지 않게 한다
    if !practice::active() && auto.is_enabled().unwrap_or(false) != autostart {
        let result = if autostart { auto.enable() } else { auto.disable() };
        result.map_err(|e| format!("자동 실행 설정을 바꾸지 못했습니다: {e}"))?;
    }
    apply_theme(&app);
    apply_hide_to(&app);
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
                "{} · 저장소 {}개 · 열린 PR {}건 · 확인할 PR {} · 기다리는 PR {}",
                snapshot.login.as_deref().unwrap_or("?"),
                snapshot.repo_count,
                snapshot.prs.len(),
                snapshot.todo_count(),
                snapshot.waiting_count()
            );
            for pr in &snapshot.prs {
                let mark = if pr.todo { pr.todo_reason } else if pr.waiting { "기다림" } else { "-" };
                println!("[{:?}] {mark} | {} | {} | {} | {}", pr.turn, pr.key(), pr.author, pr.status, clip(&pr.title, 60));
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
    let args: Vec<String> = std::env::args().skip(1).collect();
    // 연습 모드: GitHub 대신 정해 둔 상황을 재생한다. 설정 폴더를 바꾸므로 설정을 읽기 전에 정한다.
    if let Some(arg) = args.iter().find(|a| a.as_str() == "--practice" || a.starts_with("--practice=")) {
        let wanted = arg.strip_prefix("--practice=").unwrap_or("request");
        practice::prepare_dir();
        practice::start(practice::Scenario::from_id(wanted).unwrap_or(practice::Scenario::Request));
    }
    config::ensure_file();
    if args.iter().any(|a| a == "--once") {
        std::process::exit(print_once());
    }
    // 컴퓨터를 켤 때 자동으로 실행된 경우. 사람이 직접 연 것과 구분한다.
    let autostarted = args.iter().any(|a| a == AUTOSTART_FLAG);
    let settings_at_start = args.iter().any(|a| a == "--settings");

    let mut builder = tauri::Builder::default();
    // 이미 실행 중이면 새로 띄우지 않고 기존 인스턴스의 창을 연다.
    // 연습 모드는 평소 쓰는 PR Nudge 옆에 따로 켜야 하므로 이 검사를 하지 않는다.
    if !practice::active() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| open_app(app)));
    }
    let app = builder
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, Some(vec![AUTOSTART_FLAG])))
        .manage(Engine::new())
        .manage(LoginState::default())
        .manage(Mini::load())
        .manage(MiniLift::default())
        .manage(Attention::default())
        .manage(update::Updates::default())
        .invoke_handler(tauri::generate_handler![
            get_snapshot,
            refresh,
            snooze,
            mute,
            unmute,
            open_pr,
            login_status,
            install_gh,
            gh_login_start,
            login_start,
            login_cancel,
            logout,
            list_repos,
            open_overview,
            set_always_on_top,
            open_settings,
            open_setup,
            hide_bar,
            acknowledge,
            setup_state,
            finish_setup,
            mini_resize,
            get_settings,
            get_theme,
            save_settings,
            check_update,
            install_update,
            open_app_permissions,
            open_config_file
        ])
        .setup(move |app| {
            let handle = app.handle().clone();

            // 메뉴 막대 앱으로 동작한다(Dock 아이콘 없음)
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            // 알림 클릭: PR 주소가 있으면 브라우저로, 없으면(묶음 알림) 막대로
            let click = handle.clone();
            app.notification().on_action(move |performed| {
                let url = performed
                    .notification()
                    .and_then(|n| n.extra().get("url"))
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string();
                if url.is_empty() {
                    open_app(&click);
                } else {
                    open_url(&click, &url);
                }
            })?;

            let menu = build_menu(&handle, &Snapshot::default())?;
            TrayIconBuilder::with_id(TRAY_ID)
                .icon(Image::from_bytes(ICON_OK)?)
                .tooltip("PR Nudge · 불러오는 중")
                .menu(&menu)
                // Windows는 왼쪽 클릭으로 창을 여닫고, macOS는 관례대로 메뉴를 연다
                .show_menu_on_left_click(cfg!(target_os = "macos"))
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click { button_state: MouseButtonState::Up, .. } = event {
                        acknowledge_attention(tray.app_handle());
                    }
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                        if !cfg!(target_os = "macos") {
                            toggle_app(tray.app_handle());
                        }
                    }
                })
                .build(app)?;
            app.on_menu_event(|app, event| on_menu(app, event.id().as_ref()));

            app.state::<Engine>().start(Arc::new(AppSink { app: handle.clone() }));

            // 설치 파일로 새 버전을 올리면 제거 단계가 OS의 자동 실행 등록을 지운다. 설정에 적어 둔 선택대로 다시 등록한다.
            // 선택을 적어 둔 적이 없으면(이전 버전의 설정) 지금 등록돼 있는지를 따른다.
            let auto = app.autolaunch();
            let wanted = config::load_raw().ok().and_then(|c| c.autostart);
            if !practice::active() && wanted.unwrap_or_else(|| auto.is_enabled().unwrap_or(false)) {
                let _ = auto.enable();
            }

            apply_theme(&handle);

            // 새 버전이 있는지 가끔 확인한다. 개발 중인 빌드는 확인하지 않는다.
            if !cfg!(debug_assertions) && !practice::active() {
                let checker = handle.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(update::FIRST_CHECK);
                    loop {
                        // 실패(오프라인 등)는 조용히 넘기고 다음에 다시 본다
                        let _ = tauri::async_runtime::block_on(look_for_update(&checker));
                        std::thread::sleep(update::CHECK_EVERY);
                    }
                });
            }

            if settings_at_start {
                show_settings(&handle);
            } else if autostarted {
                // 컴퓨터를 켰을 때는 설정 흐름을 띄우지 않는다. 설정이 덜 끝났으면 막대가 그 사실을 알린다.
                show_mini(&handle);
            } else {
                open_app(&handle);
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("PR Nudge를 시작하지 못했습니다");

    app.run(|_app, event| {
        // 창을 모두 닫아도 트레이에서 계속 돈다. 종료는 트레이 메뉴에서만 한다.
        if let RunEvent::ExitRequested { api, code, .. } = event {
            if code.is_none() {
                api.prevent_exit();
            }
        }
    });
}
