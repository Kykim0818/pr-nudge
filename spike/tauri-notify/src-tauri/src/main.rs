// Spike: does clicking a desktop notification reach the app on Windows and macOS?
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    AppHandle, Emitter, Manager,
};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_opener::OpenerExt;

const TEST_URL: &str = "https://github.com/Kykim0818/pr-nudge";

fn log(app: &AppHandle, message: String) {
    let _ = app.emit("spike-log", message);
}

fn send(app: &AppHandle) {
    let result = app
        .notification()
        .builder()
        .title("pr-nudge 시험 알림")
        .body("이 알림을 클릭하면 브라우저에서 저장소가 열려야 합니다.")
        .extra("url", TEST_URL)
        .show();
    match result {
        Ok(()) => log(app, "알림을 보냈습니다. 화면에 떠 있는 동안 클릭해 보세요.".into()),
        Err(e) => log(app, format!("알림 전송 실패: {e}")),
    }
}

#[tauri::command]
fn send_test(app: AppHandle) {
    send(&app);
}

#[tauri::command]
fn permission(app: AppHandle) -> String {
    let before = app.notification().permission_state();
    let after = app.notification().request_permission();
    format!("알림 권한: 요청 전 {before:?}, 요청 후 {after:?}")
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![send_test, permission])
        .setup(|app| {
            let handle = app.handle().clone();
            app.notification().on_action(move |performed| {
                log(
                    &handle,
                    format!(
                        "클릭 감지됨: action={} / notification={:?}",
                        performed.action_id(),
                        performed.notification()
                    ),
                );
                match handle.opener().open_url(TEST_URL, None::<&str>) {
                    Ok(()) => log(&handle, "브라우저 열기 요청 성공".into()),
                    Err(e) => log(&handle, format!("브라우저 열기 실패: {e}")),
                }
            })?;

            let notify = MenuItem::with_id(app, "notify", "시험 알림 보내기", true, None::<&str>)?;
            let show = MenuItem::with_id(app, "show", "창 열기", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "종료", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&notify, &show, &quit])?;
            TrayIconBuilder::new()
                .icon(app.default_window_icon().expect("bundled icon").clone())
                .tooltip("pr-nudge spike")
                .menu(&menu)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "notify" => send(app),
                    "show" => {
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .build(app)?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("failed to run spike");
}
