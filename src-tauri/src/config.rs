//! 설정 파일(config.json) 읽기와 저장 위치.

use chrono::{DateTime, Datelike, Local, NaiveTime};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// 설정과 상태 파일을 두는 폴더. 앱 식별자와 같은 이름을 쓴다.
const DIR_NAME: &str = "dev.prnudge.desktop";

pub const TEMPLATE: &str = r#"{
  "repos": [
  ],
  "pollSeconds": 60,
  "refreshMinutes": 5,
  "remindMinutes": 60,
  "workDays": [1, 2, 3, 4, 5],
  "workStart": "08:30",
  "workEnd": "17:30",
  "staleDays": 5,
  "draftStaleDays": 10,
  "notifyBots": false,
  "showBarOnNews": true,
  "theme": "system",
  "hideTo": "tray"
}
"#;

/// PR_NUDGE_DIR 환경 변수가 있으면 그 폴더를, 없으면 OS별 사용자 설정 폴더를 쓴다.
pub fn data_dir() -> PathBuf {
    #[cfg(test)]
    {
        if let Some(dir) = TEST_DIR.with(|d| d.borrow().clone()) {
            return dir;
        }
    }
    if let Some(dir) = std::env::var_os("PR_NUDGE_DIR") {
        return PathBuf::from(dir);
    }
    let home = |var: &str| std::env::var_os(var).map(PathBuf::from).unwrap_or_default();
    if cfg!(windows) {
        home("APPDATA").join(DIR_NAME)
    } else if cfg!(target_os = "macos") {
        home("HOME").join("Library/Application Support").join(DIR_NAME)
    } else {
        home("HOME").join(".config").join(DIR_NAME)
    }
}

#[cfg(test)]
thread_local! {
    static TEST_DIR: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// 이 스레드가 쓰는 설정 폴더를 바꾼다. 테스트끼리 파일이 섞이지 않게 한다.
#[cfg(test)]
pub fn use_dir(dir: PathBuf) {
    TEST_DIR.with(|d| *d.borrow_mut() = Some(dir));
}

pub fn config_path() -> PathBuf {
    data_dir().join("config.json")
}

pub fn state_path() -> PathBuf {
    data_dir().join("state.json")
}

/// 작은 창을 띄워 두었는지와 그 위치. 설정과 달리 사용자가 직접 고칠 일이 없어 따로 둔다.
pub fn window_path() -> PathBuf {
    data_dir().join("window.json")
}

/// 설정 파일이 없으면 빈 템플릿을 만든다. 새로 만들었으면 true.
pub fn ensure_file() -> bool {
    let path = config_path();
    if path.exists() {
        return false;
    }
    let _ = std::fs::create_dir_all(data_dir());
    std::fs::write(path, TEMPLATE).is_ok()
}

#[derive(Clone, Debug, PartialEq)]
pub struct RepoRef {
    pub owner: String,
    pub name: String,
}

impl RepoRef {
    pub fn full(&self) -> String {
        format!("{}/{}", self.owner, self.name)
    }

    /// "owner/name" 또는 https://github.com/owner/name(.git) 형태를 받는다.
    pub fn parse(text: &str) -> Option<RepoRef> {
        let mut s = text.trim();
        if let Some(idx) = s.to_ascii_lowercase().find("github.com") {
            s = &s[idx + "github.com".len()..];
        }
        let s = s.trim_matches(|c| c == '/' || c == ':');
        let s = s.strip_suffix(".git").unwrap_or(s);
        let mut parts = s.split('/').filter(|p| !p.is_empty());
        let owner = parts.next()?;
        let name = parts.next()?;
        Some(RepoRef { owner: owner.to_string(), name: name.to_string() })
    }
}

/// 설정 파일에 적힌 그대로의 값. 설정 화면이 읽고 쓰는 형태이기도 하다.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Raw {
    pub repos: Vec<String>,
    pub poll_seconds: u64,
    pub refresh_minutes: i64,
    pub remind_minutes: i64,
    pub work_days: Vec<u32>,
    pub work_start: String,
    pub work_end: String,
    pub stale_days: i64,
    pub draft_stale_days: i64,
    pub notify_bots: bool,
    /// 알림을 보낼 때 숨겨 둔 막대를 다시 띄울지
    pub show_bar_on_news: bool,
    /// "system"(OS를 따름), "light", "dark"
    pub theme: String,
    /// 작은 창의 "–"를 눌렀을 때 가는 곳. "tray"(트레이로 숨김) 또는 "taskbar"(작업표시줄로 최소화)
    pub hide_to: String,
    /// 컴퓨터를 켤 때 자동으로 시작할지. 설정 화면에서 한 번도 정하지 않았으면 없다.
    /// OS에 등록한 것과 따로 적어 두는 이유: 설치 파일로 새 버전을 올리면 OS 쪽 등록이 지워진다.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autostart: Option<bool>,
}

impl Default for Raw {
    fn default() -> Self {
        Raw {
            repos: Vec::new(),
            poll_seconds: 60,
            refresh_minutes: 5,
            remind_minutes: 60,
            work_days: vec![1, 2, 3, 4, 5],
            work_start: "08:30".into(),
            work_end: "17:30".into(),
            stale_days: 5,
            draft_stale_days: 10,
            notify_bots: false,
            show_bar_on_news: true,
            theme: "system".into(),
            hide_to: "tray".into(),
            autostart: None,
        }
    }
}

pub fn load_raw() -> Result<Raw, String> {
    let text = std::fs::read_to_string(config_path()).map_err(|e| format!("설정 파일을 읽지 못했습니다: {e}"))?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("설정 파일 형식이 잘못됐습니다: {e}"))
}

/// 설정 화면에서 받은 값을 검증해 저장한다. 저장소 주소는 "owner/name"으로 정리한다.
pub fn save_raw(mut raw: Raw) -> Result<(), String> {
    let mut repos: Vec<String> = Vec::new();
    for text in &raw.repos {
        let repo = RepoRef::parse(text).ok_or_else(|| format!("저장소 주소를 해석하지 못했습니다: {text}"))?;
        if !repos.iter().any(|r| r.eq_ignore_ascii_case(&repo.full())) {
            repos.push(repo.full());
        }
    }
    raw.repos = repos;
    for (label, value) in [("근무 시작", &raw.work_start), ("근무 종료", &raw.work_end)] {
        NaiveTime::parse_from_str(value, "%H:%M").map_err(|_| format!("{label} 시각은 09:00 형식이어야 합니다."))?;
    }
    if raw.work_start >= raw.work_end {
        return Err("근무 종료 시각은 시작 시각보다 늦어야 합니다.".into());
    }
    raw.work_days.retain(|d| *d < 7);
    raw.work_days.sort_unstable();
    raw.work_days.dedup();
    raw.poll_seconds = raw.poll_seconds.max(60);
    raw.refresh_minutes = raw.refresh_minutes.max(1);
    raw.remind_minutes = raw.remind_minutes.max(5);
    raw.stale_days = raw.stale_days.max(1);
    raw.draft_stale_days = raw.draft_stale_days.max(1);

    let text = serde_json::to_string_pretty(&raw).map_err(|e| e.to_string())?;
    let _ = std::fs::create_dir_all(data_dir());
    std::fs::write(config_path(), text + "\n").map_err(|e| format!("설정 파일을 저장하지 못했습니다: {e}"))
}

#[derive(Clone, Debug)]
pub struct Config {
    pub repos: Vec<RepoRef>,
    pub bad_repos: Vec<String>,
    pub poll_seconds: u64,
    pub refresh_minutes: i64,
    pub remind_minutes: i64,
    /// 0=일요일 … 6=토요일
    pub work_days: Vec<u32>,
    pub work_start: NaiveTime,
    pub work_end: NaiveTime,
    pub stale_days: i64,
    pub draft_stale_days: i64,
    pub notify_bots: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config::from_raw(Raw::default())
    }
}

impl Config {
    fn from_raw(raw: Raw) -> Config {
        let mut repos: Vec<RepoRef> = Vec::new();
        let mut bad_repos = Vec::new();
        for text in &raw.repos {
            match RepoRef::parse(text) {
                Some(r) => {
                    if !repos.iter().any(|x| x.full().eq_ignore_ascii_case(&r.full())) {
                        repos.push(r);
                    }
                }
                None => bad_repos.push(text.clone()),
            }
        }
        let time = |s: &str, fallback: (u32, u32)| {
            NaiveTime::parse_from_str(s, "%H:%M")
                .unwrap_or_else(|_| NaiveTime::from_hms_opt(fallback.0, fallback.1, 0).unwrap())
        };
        // 연습 모드는 기다리지 않고 볼 수 있게 짧은 주기를 허용한다
        let (min_poll, min_remind) = if crate::practice::active() { (3, 1) } else { (60, 5) };
        Config {
            repos,
            bad_repos,
            poll_seconds: raw.poll_seconds.max(min_poll),
            refresh_minutes: raw.refresh_minutes.max(1),
            remind_minutes: raw.remind_minutes.max(min_remind),
            work_days: raw.work_days.iter().map(|d| d % 7).collect(),
            work_start: time(&raw.work_start, (9, 0)),
            work_end: time(&raw.work_end, (18, 0)),
            stale_days: raw.stale_days.max(1),
            draft_stale_days: raw.draft_stale_days.max(1),
            notify_bots: raw.notify_bots,
        }
    }

    pub fn load() -> Result<Config, String> {
        Ok(Config::from_raw(load_raw()?))
    }

    pub fn is_work_time(&self, now: DateTime<Local>) -> bool {
        let day = now.weekday().num_days_from_sunday();
        let time = now.time();
        self.work_days.contains(&day) && time >= self.work_start && time < self.work_end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_repo_forms() {
        let want = RepoRef { owner: "o".into(), name: "r".into() };
        assert_eq!(RepoRef::parse("o/r"), Some(want.clone()));
        assert_eq!(RepoRef::parse("https://github.com/o/r"), Some(want.clone()));
        assert_eq!(RepoRef::parse("https://github.com/o/r.git"), Some(want.clone()));
        assert_eq!(RepoRef::parse("git@github.com:o/r.git"), Some(want.clone()));
        assert_eq!(RepoRef::parse("https://github.com/o/r/pulls"), Some(want));
        assert_eq!(RepoRef::parse("just-a-name"), None);
    }

    #[test]
    fn save_normalizes_and_rejects_bad_input() {
        let dir = std::env::temp_dir().join(format!("pr-nudge-test-{}", std::process::id()));
        std::env::set_var("PR_NUDGE_DIR", &dir);

        let mut raw = Raw::default();
        raw.repos = vec!["https://github.com/o/r.git".into(), "O/R".into(), "o/other".into()];
        raw.remind_minutes = 1;
        raw.work_days = vec![5, 1, 1, 9];
        save_raw(raw.clone()).unwrap();

        let saved = load_raw().unwrap();
        assert_eq!(saved.repos, ["o/r", "o/other"]);
        assert_eq!(saved.remind_minutes, 5);
        assert_eq!(saved.work_days, [1, 5]);

        raw.repos = vec!["not a repo".into()];
        assert!(save_raw(raw.clone()).is_err());
        raw.repos.clear();
        raw.work_start = "19:00".into();
        assert!(save_raw(raw).is_err());
        // 거부된 저장은 파일을 바꾸지 않는다
        assert_eq!(load_raw().unwrap().repos, ["o/r", "o/other"]);

        let _ = std::fs::remove_dir_all(dir);
    }
}
