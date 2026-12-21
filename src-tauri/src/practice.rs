//! 연습 모드. GitHub 대신 미리 정한 상황을 재생한다.
//!
//! 리뷰 요청이 마침 와 있어야만 확인할 수 있는 동작(알림, 다시 알림, 트레이 숫자)을
//! 원하는 때에 실제 창으로 보기 위한 것이다. `pr-nudge --practice` 또는 `--practice=상황`으로 켠다.
//! 설정과 알림 기록은 임시 폴더에 따로 두므로 평소 쓰는 PR Nudge와 섞이지 않고, 함께 켜 둘 수 있다.

use crate::auth::NEED_LOGIN;
use crate::clock;
use crate::model::{PendingReviewer, PullRequest, Review, Turn};
use chrono::{DateTime, Duration, Utc};

/// 연습 모드에서 "나"로 쓰는 계정
pub const ME: &str = "me";
pub const REPOS: [&str; 2] = ["acme/web", "acme/api"];
/// 가짜 PR을 눌렀을 때 여는 곳. 없는 PR 주소를 열면 404가 나오므로 저장소 첫 화면으로 보낸다.
const URL: &str = "https://github.com/Kykim0818/pr-nudge";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scenario {
    Request,
    Remind,
    Many,
    Mine,
    AfterHours,
    Login,
    Error,
}

impl Scenario {
    pub const ALL: [Scenario; 7] =
        [Scenario::Request, Scenario::Remind, Scenario::Many, Scenario::Mine, Scenario::AfterHours, Scenario::Login, Scenario::Error];

    pub fn id(self) -> &'static str {
        match self {
            Scenario::Request => "request",
            Scenario::Remind => "remind",
            Scenario::Many => "many",
            Scenario::Mine => "mine",
            Scenario::AfterHours => "afterhours",
            Scenario::Login => "login",
            Scenario::Error => "error",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Scenario::Request => "리뷰 요청 도착",
            Scenario::Remind => "다시 알림",
            Scenario::Many => "여러 건",
            Scenario::Mine => "내 PR 소식",
            Scenario::AfterHours => "근무 시간 밖",
            Scenario::Login => "로그인 풀림",
            Scenario::Error => "조회 오류",
        }
    }

    /// 메뉴에 함께 보여 주는, 무슨 일이 언제 일어나는지
    pub fn hint(self) -> &'static str {
        match self {
            Scenario::Request => "10초 뒤 리뷰 요청 1건",
            Scenario::Remind => "리뷰 요청 1건, 1분마다 다시 알림",
            Scenario::Many => "리뷰 3건과 내 PR 2건으로 시작",
            Scenario::Mine => "10초 뒤 리뷰 도착, 25초 뒤 머지 가능",
            Scenario::AfterHours => "40초 동안 쌓았다가 한 번에 알림",
            Scenario::Login => "15초 뒤 로그인이 풀림",
            Scenario::Error => "15초 뒤부터 30초 동안 조회 실패",
        }
    }

    pub fn from_id(id: &str) -> Option<Scenario> {
        Scenario::ALL.into_iter().find(|s| s.id() == id)
    }
}

struct Running {
    scenario: Scenario,
    started: DateTime<Utc>,
}

#[cfg(not(test))]
static RUNNING: std::sync::Mutex<Option<Running>> = std::sync::Mutex::new(None);

#[cfg(not(test))]
fn running<R>(f: impl FnOnce(&mut Option<Running>) -> R) -> R {
    f(&mut RUNNING.lock().unwrap_or_else(|e| e.into_inner()))
}

#[cfg(test)]
thread_local! {
    // 테스트는 저마다의 스레드에서 돌므로, 한 테스트가 켠 연습 모드가 다른 테스트에 보이지 않는다
    static RUNNING: std::cell::RefCell<Option<Running>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
fn running<R>(f: impl FnOnce(&mut Option<Running>) -> R) -> R {
    RUNNING.with(|r| f(&mut r.borrow_mut()))
}

/// 연습 모드를 켜거나, 켜져 있으면 상황을 처음부터 다시 시작한다.
pub fn start(scenario: Scenario) {
    running(|r| *r = Some(Running { scenario, started: clock::now() }));
}

pub fn active() -> bool {
    running(|r| r.is_some())
}

pub fn current() -> Option<Scenario> {
    running(|r| r.as_ref().map(|r| r.scenario))
}

/// 지금 상황과 그 상황이 시작된 시각, 시작한 뒤 흐른 초
fn progress(now: DateTime<Utc>) -> Option<(Scenario, DateTime<Utc>, i64)> {
    running(|r| r.as_ref().map(|r| (r.scenario, r.started, (now - r.started).num_seconds())))
}

/// 근무 시간인지를 상황이 정하는 경우. 그 밖에는 설정을 따른다.
pub fn working() -> Option<bool> {
    match progress(clock::now())? {
        (Scenario::AfterHours, _, t) => Some(t >= 40),
        _ => None,
    }
}

/// 로그인이 풀린 상황인지
pub fn logged_out() -> bool {
    matches!(progress(clock::now()), Some((Scenario::Login, _, t)) if t >= 15)
}

/// 조회를 시작하기 전에 부른다. 상황이 정한 때에는 실제 앱이 내는 것과 같은 오류를 돌려준다.
pub fn check() -> Result<(), String> {
    match progress(clock::now()) {
        Some((Scenario::Login, _, t)) if t >= 15 => Err(NEED_LOGIN.to_string()),
        Some((Scenario::Error, _, t)) if (15..45).contains(&t) => Err("네트워크 오류: 연습 모드가 만든 오류입니다.".to_string()),
        _ => Ok(()),
    }
}

/// 연습 모드의 설정 파일 내용. 근무 시간을 하루 종일로 두어 언제 켜도 알림이 나가게 한다.
pub const CONFIG: &str = r#"{
  "repos": ["acme/web", "acme/api"],
  "pollSeconds": 3,
  "refreshMinutes": 1,
  "remindMinutes": 1,
  "workDays": [0, 1, 2, 3, 4, 5, 6],
  "workStart": "00:00",
  "workEnd": "23:59"
}
"#;

/// 설정과 기록을 둘 임시 폴더를 비우고 PR_NUDGE_DIR로 지정한다. 앱이 설정을 읽기 전에 부른다.
pub fn prepare_dir() {
    let dir = std::env::temp_dir().join("pr-nudge-practice");
    let _ = std::fs::create_dir_all(&dir);
    for name in ["state.json", "window.json"] {
        let _ = std::fs::remove_file(dir.join(name));
    }
    let _ = std::fs::write(dir.join("config.json"), CONFIG);
    std::env::set_var("PR_NUDGE_DIR", &dir);
}

fn pr(repo: &str, number: i64, title: &str, author: &str, started: DateTime<Utc>, age_minutes: i64) -> PullRequest {
    let created = started - Duration::minutes(age_minutes);
    PullRequest {
        repo: repo.to_string(),
        number,
        title: title.to_string(),
        url: URL.to_string(),
        author: author.to_string(),
        author_is_bot: false,
        is_draft: false,
        created_at: created,
        updated_at: created,
        mergeable: "MERGEABLE".to_string(),
        ci_state: "SUCCESS".to_string(),
        review_decision: "REVIEW_REQUIRED".to_string(),
        pending: Vec::new(),
        reviews: Vec::new(),
        feedback_at: None,
        author_moved_at: Some(created),
        turn: Turn::AuthorAction,
        mine: false,
        needs_me: false,
        re_requested: false,
        via_team_only: false,
        my_request_since: None,
        stale: false,
        status: String::new(),
        todo: false,
        todo_reason: "",
        waiting: false,
    }
}

fn asks(mut pr: PullRequest, who: &str, since: DateTime<Utc>) -> PullRequest {
    pr.pending.push(PendingReviewer { name: who.to_string(), is_team: false, since: Some(since) });
    pr
}

fn reviewed(mut pr: PullRequest, who: &str, state: &str, at: DateTime<Utc>) -> PullRequest {
    pr.reviews.push(Review { author: who.to_string(), state: state.to_string(), submitted_at: at });
    pr.updated_at = pr.updated_at.max(at);
    pr
}

/// 내 리뷰를 기다리는 PR 하나. 다시 알림, 로그인 풀림, 조회 오류 상황이 함께 쓴다.
fn one_request(started: DateTime<Utc>) -> PullRequest {
    asks(pr("acme/web", 102, "결제 화면 금액 반올림 수정", "dana", started, 180), ME, started - Duration::minutes(120))
}

/// 내 PR 하나에 `at` 시각에 리뷰가 달리는 흐름
fn my_pr_reviewed(number: i64, title: &str, reviewer: &str, at: DateTime<Utc>, started: DateTime<Utc>, now: DateTime<Utc>) -> PullRequest {
    let base = pr("acme/api", number, title, ME, started, 300);
    if now >= at {
        reviewed(base, reviewer, "COMMENTED", at)
    } else {
        asks(base, reviewer, started - Duration::minutes(240))
    }
}

/// 지금 시각에 이 저장소에 열려 있는 PR. 분류는 엔진이 실제 조회 결과와 똑같이 한다.
pub fn prs(repo: &str, now: DateTime<Utc>) -> Vec<PullRequest> {
    let Some((scenario, started, _)) = progress(now) else { return Vec::new() };
    timeline(scenario, started, now, repo)
}

/// `started`에 시작한 상황이 `now`에 보여 주는 PR.
/// 요청과 리뷰의 시각은 모두 `started`를 기준으로 고정한다. `now`를 기준으로 하면 조회할 때마다
/// 시각이 뒤로 밀려서, 엔진이 매번 새로 온 재요청으로 보고 계속 알린다.
fn timeline(scenario: Scenario, started: DateTime<Utc>, now: DateTime<Utc>, repo: &str) -> Vec<PullRequest> {
    let t = (now - started).num_seconds();
    let at = |seconds: i64| started + Duration::seconds(seconds);
    let hours = |h: i64| started - Duration::hours(h);

    // 나와 상관없는 PR 하나는 늘 열려 있다. 전체 보기에서만 보인다.
    let mut all = vec![asks(pr("acme/web", 90, "README 오타 수정", "kim", started, 600), "lee", hours(9))];

    match scenario {
        Scenario::Request => {
            if t >= 10 {
                all.push(asks(pr("acme/web", 101, "로그인 실패 시 안내 문구 추가", "dana", started, 30), ME, at(10)));
            }
        }
        Scenario::Remind | Scenario::Login | Scenario::Error => all.push(one_request(started)),
        Scenario::Many => {
            all.push(asks(pr("acme/web", 103, "주문 목록 페이지네이션", "dana", started, 400), ME, hours(3)));
            // 내가 한 번 리뷰했고 다시 요청받은 것
            let again = reviewed(pr("acme/web", 104, "장바구니 수량 변경 버그", "park", started, 3000), ME, "CHANGES_REQUESTED", hours(30));
            all.push(asks(again, ME, hours(26)));
            all.push(asks(pr("acme/api", 21, "토큰 만료 시간 설정 추가", "lee", started, 40), ME, started - Duration::minutes(20)));
            let mut failing = pr("acme/web", 105, "검색 결과 정렬 옵션", ME, started, 200);
            failing.ci_state = "FAILURE".to_string();
            all.push(failing);
            all.push(asks(pr("acme/api", 22, "응답 캐시 헤더 정리", ME, started, 500), "lee", hours(8)));
        }
        Scenario::Mine => {
            let mut mine = pr("acme/api", 23, "업로드 용량 제한 올리기", ME, started, 300);
            if t >= 10 {
                mine = reviewed(mine, "lee", "APPROVED", at(10));
            }
            if t >= 25 {
                mine = reviewed(mine, "park", "APPROVED", at(25));
                mine.review_decision = "APPROVED".to_string();
            }
            if t < 10 {
                mine = asks(mine, "lee", hours(4));
            }
            all.push(mine);
        }
        Scenario::AfterHours => {
            all.push(my_pr_reviewed(24, "로그 형식 통일", "lee", at(5), started, now));
            all.push(my_pr_reviewed(25, "재시도 횟수 설정", "park", at(10), started, now));
            all.push(my_pr_reviewed(26, "헬스 체크 경로 추가", "dana", at(15), started, now));
            all.push(my_pr_reviewed(27, "타임아웃 기본값 변경", "kim", at(20), started, now));
            if t >= 10 {
                all.push(asks(pr("acme/web", 106, "알림 설정 화면", "dana", started, 60), ME, at(10)));
            }
        }
    }
    all.retain(|p| p.repo.eq_ignore_ascii_case(repo));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_scenario_has_a_distinct_id_that_round_trips() {
        for s in Scenario::ALL {
            assert_eq!(Scenario::from_id(s.id()), Some(s));
        }
        assert_eq!(Scenario::from_id("없는 상황"), None);
    }

    /// 상황을 `seconds`초 흘린 뒤의 PR을 실제 조회 결과처럼 분류한다.
    fn after(scenario: Scenario, seconds: i64) -> Vec<PullRequest> {
        let now = Utc::now();
        let started = now - Duration::seconds(seconds);
        let cfg = crate::config::Config::default();
        let mut all = Vec::new();
        for repo in REPOS {
            for mut pr in timeline(scenario, started, now, repo) {
                crate::model::classify(&mut pr, ME, &Default::default(), &cfg, now);
                all.push(pr);
            }
        }
        all
    }

    fn reviews_for_me(prs: &[PullRequest]) -> usize {
        prs.iter().filter(|p| p.needs_me).count()
    }

    #[test]
    fn request_arrives_ten_seconds_in() {
        assert_eq!(reviews_for_me(&after(Scenario::Request, 5)), 0);
        assert_eq!(reviews_for_me(&after(Scenario::Request, 12)), 1);
    }

    #[test]
    fn many_starts_with_three_reviews_one_of_them_a_re_request() {
        let prs = after(Scenario::Many, 0);
        assert_eq!(reviews_for_me(&prs), 3);
        assert_eq!(prs.iter().filter(|p| p.re_requested).count(), 1);
        assert_eq!(prs.iter().filter(|p| p.mine).count(), 2);
        assert!(prs.iter().any(|p| p.mine && p.todo_reason == "CI 실패"));
    }

    #[test]
    fn my_pr_gets_a_review_then_becomes_mergeable() {
        let mine = |seconds| after(Scenario::Mine, seconds).into_iter().find(|p| p.mine).expect("내 PR");
        assert_eq!(mine(0).turn, Turn::WaitingReviewer);
        assert_eq!(mine(12).reviews.len(), 1);
        assert_ne!(mine(12).turn, Turn::ReadyToMerge);
        assert_eq!(mine(30).turn, Turn::ReadyToMerge);
    }

    #[test]
    fn after_hours_piles_up_four_reviews_and_a_request() {
        let prs = after(Scenario::AfterHours, 30);
        assert_eq!(prs.iter().filter(|p| p.mine && !p.reviews.is_empty()).count(), 4);
        assert_eq!(reviews_for_me(&prs), 1);
    }

    #[test]
    fn practice_config_parses_and_points_at_the_practice_repos() {
        let raw: crate::config::Raw = serde_json::from_str(CONFIG).expect("연습 모드 설정이 올바른 JSON이어야 한다");
        assert_eq!(raw.repos, REPOS);
    }
}
