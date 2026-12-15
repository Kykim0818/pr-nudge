//! 설정 파일(config.json) 읽기와 저장 위치.

use chrono::{DateTime, Datelike, Local, NaiveTime};
use serde::Deserialize;
use std::path::PathBuf;

/// 설정과 상태 파일을 두는 폴더. 앱 식별자와 같은 이름을 쓴다.
const DIR_NAME: &str = "dev.prnudge.desktop";

pub const TEMPLATE: &str = r#"{
  "repos": [
  ],
  "pollSeconds": 60,
  "refreshMinutes": 5,
  "remindMinutes": 120,
  "reRequestRemindMinutes": 60,
  "workDays": [1, 2, 3, 4, 5],
  "workStart": "09:00",
  "workEnd": "18:00",
  "staleDays": 5,
  "draftStaleDays": 10,
  "notifyBots": false
}
"#;

/// PR_NUDGE_DIR 환경 변수가 있으면 그 폴더를, 없으면 OS별 사용자 설정 폴더를 쓴다.
pub fn data_dir() -> PathBuf {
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

pub fn config_path() -> PathBuf {
    data_dir().join("config.json")
}

pub fn state_path() -> PathBuf {
    data_dir().join("state.json")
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

#[derive(Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Raw {
    repos: Vec<String>,
    poll_seconds: u64,
    refresh_minutes: i64,
    remind_minutes: i64,
    re_request_remind_minutes: i64,
    work_days: Vec<u32>,
    work_start: String,
    work_end: String,
    stale_days: i64,
    draft_stale_days: i64,
    notify_bots: bool,
}

impl Default for Raw {
    fn default() -> Self {
        Raw {
            repos: Vec::new(),
            poll_seconds: 60,
            refresh_minutes: 5,
            remind_minutes: 120,
            re_request_remind_minutes: 60,
            work_days: vec![1, 2, 3, 4, 5],
            work_start: "09:00".into(),
            work_end: "18:00".into(),
            stale_days: 5,
            draft_stale_days: 10,
            notify_bots: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub repos: Vec<RepoRef>,
    pub bad_repos: Vec<String>,
    pub poll_seconds: u64,
    pub refresh_minutes: i64,
    pub remind_minutes: i64,
    pub re_request_remind_minutes: i64,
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
        Config {
            repos,
            bad_repos,
            poll_seconds: raw.poll_seconds.max(60),
            refresh_minutes: raw.refresh_minutes.max(1),
            remind_minutes: raw.remind_minutes.max(5),
            re_request_remind_minutes: raw.re_request_remind_minutes.max(5),
            work_days: raw.work_days.iter().map(|d| d % 7).collect(),
            work_start: time(&raw.work_start, (9, 0)),
            work_end: time(&raw.work_end, (18, 0)),
            stale_days: raw.stale_days.max(1),
            draft_stale_days: raw.draft_stale_days.max(1),
            notify_bots: raw.notify_bots,
        }
    }

    pub fn load() -> Result<Config, String> {
        let text = std::fs::read_to_string(config_path())
            .map_err(|e| format!("설정 파일을 읽지 못했습니다: {e}"))?;
        let raw: Raw = serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|e| format!("설정 파일 형식이 잘못됐습니다: {e}"))?;
        Ok(Config::from_raw(raw))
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
}
