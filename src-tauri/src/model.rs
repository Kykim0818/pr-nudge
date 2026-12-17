//! PR 모델과 "지금 누구 차례인가" 분류.

use crate::config::Config;
use chrono::{DateTime, Duration, Utc};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Turn {
    NeedsMyReview,
    WaitingReviewer,
    AuthorAction,
    ReadyToMerge,
    Draft,
}

#[derive(Clone, Debug)]
pub struct PendingReviewer {
    /// 사용자 login 또는 "org/team-slug"
    pub name: String,
    pub is_team: bool,
    /// 마지막으로 리뷰를 요청받은 시각
    pub since: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug)]
pub struct Review {
    pub author: String,
    /// APPROVED, CHANGES_REQUESTED, COMMENTED, DISMISSED
    pub state: String,
    pub submitted_at: DateTime<Utc>,
}

#[derive(Clone, Debug)]
pub struct PullRequest {
    pub repo: String,
    pub number: i64,
    pub title: String,
    pub url: String,
    pub author: String,
    pub author_is_bot: bool,
    pub is_draft: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// MERGEABLE, CONFLICTING, UNKNOWN
    pub mergeable: String,
    /// SUCCESS, FAILURE, ERROR, PENDING, EXPECTED 또는 빈 문자열
    pub ci_state: String,
    /// APPROVED, CHANGES_REQUESTED, REVIEW_REQUIRED 또는 빈 문자열
    pub review_decision: String,
    pub pending: Vec<PendingReviewer>,
    /// 작성자 본인 것을 뺀 리뷰, 시간순
    pub reviews: Vec<Review>,
    /// 작성자가 아닌 사람이 마지막으로 댓글이나 코멘트 리뷰를 남긴 시각. 봇은 뺀다.
    pub feedback_at: Option<DateTime<Utc>>,
    /// 작성자가 마지막으로 움직인 시각: 커밋, 댓글, 답글, 리뷰 요청
    pub author_moved_at: Option<DateTime<Utc>>,

    // classify가 채우는 값
    pub turn: Turn,
    pub mine: bool,
    pub needs_me: bool,
    pub re_requested: bool,
    pub via_team_only: bool,
    pub my_request_since: Option<DateTime<Utc>>,
    pub stale: bool,
    pub status: String,
    /// 내가 열어 봐야 하는 PR인가. 막대와 트레이의 숫자가 이것을 센다.
    pub todo: bool,
    /// todo인 이유 하나. PR 하나는 한 번만 세므로 가장 앞선 이유만 둔다.
    pub todo_reason: &'static str,
    /// 내 PR이고 지금은 리뷰어 차례인가
    pub waiting: bool,
}

impl PullRequest {
    pub fn key(&self) -> String {
        format!("{}#{}", self.repo, self.number)
    }

    pub fn has_problem(&self) -> bool {
        self.ci_state == "FAILURE" || self.ci_state == "ERROR" || self.mergeable == "CONFLICTING"
    }
}

fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// 리뷰어별 최종 의견. 승인/변경 요청/기각이 있으면 그것을, 없으면 마지막 코멘트를 쓴다.
fn latest_opinions(pr: &PullRequest) -> HashMap<String, &Review> {
    let mut latest: HashMap<String, &Review> = HashMap::new();
    for r in &pr.reviews {
        let key = r.author.to_ascii_lowercase();
        let keep_previous = r.state == "COMMENTED"
            && latest.get(&key).is_some_and(|prev| prev.state != "COMMENTED");
        if !keep_previous {
            latest.insert(key, r);
        }
    }
    latest
}

fn effective_decision(pr: &PullRequest) -> &str {
    if !pr.review_decision.is_empty() && pr.review_decision != "REVIEW_REQUIRED" {
        return &pr.review_decision;
    }
    let opinions = latest_opinions(pr);
    if opinions.values().any(|r| r.state == "CHANGES_REQUESTED") {
        return "CHANGES_REQUESTED";
    }
    // 보호 규칙이 승인을 더 요구하는 중이면 자체 계산한 승인으로 덮어쓰지 않는다.
    if pr.review_decision == "REVIEW_REQUIRED" {
        return "REVIEW_REQUIRED";
    }
    if opinions.values().any(|r| r.state == "APPROVED") {
        "APPROVED"
    } else {
        ""
    }
}

pub fn classify(pr: &mut PullRequest, me: &str, my_teams: &HashSet<String>, cfg: &Config, now: DateTime<Utc>) {
    pr.mine = same(&pr.author, me);

    let direct = pr.pending.iter().find(|p| !p.is_team && same(&p.name, me));
    let via_team = pr.pending.iter().find(|p| p.is_team && my_teams.contains(&p.name.to_ascii_lowercase()));
    let requested = !pr.mine && (direct.is_some() || via_team.is_some());

    pr.needs_me = requested && !pr.is_draft;
    pr.via_team_only = requested && direct.is_none();
    pr.my_request_since = direct.or(via_team).and_then(|p| p.since);
    pr.re_requested = direct.is_some() && pr.reviews.iter().any(|r| same(&r.author, me));

    let mut problems: Vec<&str> = Vec::new();
    if pr.ci_state == "FAILURE" || pr.ci_state == "ERROR" {
        problems.push("CI 실패");
    }
    if pr.mergeable == "CONFLICTING" {
        problems.push("충돌");
    }

    let decision = effective_decision(pr).to_string();
    let mut status;

    if pr.is_draft {
        pr.turn = Turn::Draft;
        status = format!("Draft {}째", age(now - pr.created_at));
    } else if pr.needs_me {
        pr.turn = Turn::NeedsMyReview;
        let label = if pr.re_requested {
            "재리뷰 요청"
        } else if pr.via_team_only {
            "팀 리뷰 요청"
        } else {
            "리뷰 요청"
        };
        status = match pr.my_request_since {
            Some(since) => format!("{label} {}째", age(now - since)),
            None => label.to_string(),
        };
    } else if !problems.is_empty() {
        pr.turn = Turn::AuthorAction;
        status = "작성자 수정 필요".to_string();
    } else if !pr.pending.is_empty() {
        pr.turn = Turn::WaitingReviewer;
        let names: Vec<&str> = pr.pending.iter().map(|p| p.name.as_str()).collect();
        status = format!("{} 리뷰 대기", names.join(", "));
        if let Some(oldest) = pr.pending.iter().filter_map(|p| p.since).min() {
            status.push_str(&format!(" {}째", age(now - oldest)));
        }
    } else if decision == "CHANGES_REQUESTED" {
        pr.turn = Turn::AuthorAction;
        status = "변경 요청 받음".to_string();
    } else if decision == "APPROVED" {
        pr.turn = Turn::ReadyToMerge;
        status = "승인됨 · 머지 가능".to_string();
    } else {
        pr.turn = Turn::AuthorAction;
        status = if pr.reviews.is_empty() { "리뷰어 미지정" } else { "승인 부족 · 리뷰어 재요청 필요" }.to_string();
    }

    if !problems.is_empty() {
        status.push_str(&format!(" · {}", problems.join(", ")));
    }
    if pr.ci_state == "PENDING" || pr.ci_state == "EXPECTED" {
        status.push_str(" · CI 진행 중");
    }

    let limit = if pr.is_draft { cfg.draft_stale_days } else { cfg.stale_days };
    pr.stale = (now - pr.updated_at).num_days() >= limit;
    if pr.stale {
        status.push_str(&format!(" · {} 변화 없음", age(now - pr.updated_at)));
    }
    pr.status = status;

    // 내 PR에 남이 댓글을 달았고 그 뒤로 내가 움직이지 않았는가
    let unanswered = pr.feedback_at.is_some_and(|at| pr.author_moved_at.is_none_or(|moved| at > moved));
    pr.todo_reason = if !pr.mine {
        // 봇이 만든 PR은 봇 알림을 켠 경우에만 센다
        if pr.needs_me && (!pr.author_is_bot || cfg.notify_bots) { "리뷰" } else { "" }
    } else if pr.is_draft {
        "Draft"
    } else if pr.ci_state == "FAILURE" || pr.ci_state == "ERROR" {
        "CI 실패"
    } else if pr.mergeable == "CONFLICTING" {
        "충돌"
    } else if pr.turn == Turn::ReadyToMerge {
        "머지 가능"
    } else if pr.turn == Turn::AuthorAction && decision == "CHANGES_REQUESTED" {
        "변경 요청"
    } else if unanswered {
        "댓글"
    } else if pr.turn == Turn::AuthorAction {
        "리뷰어 지정"
    } else {
        ""
    };
    pr.todo = !pr.todo_reason.is_empty();
    pr.waiting = pr.mine && !pr.todo;
}

pub fn age(d: Duration) -> String {
    if d.num_minutes() < 1 {
        "방금".to_string()
    } else if d.num_minutes() < 60 {
        format!("{}분", d.num_minutes())
    } else if d.num_hours() < 48 {
        format!("{}시간", d.num_hours())
    } else {
        format!("{}일", d.num_days())
    }
}

pub fn review_state(state: &str) -> &str {
    match state {
        "APPROVED" => "승인",
        "CHANGES_REQUESTED" => "변경 요청",
        "COMMENTED" => "코멘트",
        "DISMISSED" => "리뷰 기각",
        other => other,
    }
}

pub fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pr(author: &str) -> PullRequest {
        let now = Utc::now();
        PullRequest {
            repo: "o/r".into(),
            number: 1,
            title: "t".into(),
            url: "https://github.com/o/r/pull/1".into(),
            author: author.into(),
            author_is_bot: false,
            is_draft: false,
            created_at: now,
            updated_at: now,
            mergeable: "MERGEABLE".into(),
            ci_state: "SUCCESS".into(),
            review_decision: String::new(),
            pending: Vec::new(),
            reviews: Vec::new(),
            feedback_at: None,
            author_moved_at: None,
            todo: false,
            todo_reason: "",
            waiting: false,
            turn: Turn::AuthorAction,
            mine: false,
            needs_me: false,
            re_requested: false,
            via_team_only: false,
            my_request_since: None,
            stale: false,
            status: String::new(),
        }
    }

    fn pending(name: &str, is_team: bool) -> PendingReviewer {
        PendingReviewer { name: name.into(), is_team, since: Some(Utc::now()) }
    }

    fn review(author: &str, state: &str, minutes_ago: i64) -> Review {
        Review { author: author.into(), state: state.into(), submitted_at: Utc::now() - Duration::minutes(minutes_ago) }
    }

    fn run(p: &mut PullRequest, teams: &[&str]) {
        let teams: HashSet<String> = teams.iter().map(|t| t.to_string()).collect();
        classify(p, "me", &teams, &Config::default(), Utc::now());
    }

    #[test]
    fn direct_request_needs_me() {
        let mut p = pr("alice");
        p.pending.push(pending("Me", false));
        run(&mut p, &[]);
        assert_eq!(p.turn, Turn::NeedsMyReview);
        assert!(p.needs_me && !p.re_requested && !p.via_team_only);
    }

    #[test]
    fn request_after_my_review_is_re_request() {
        let mut p = pr("alice");
        p.pending.push(pending("me", false));
        p.reviews.push(review("me", "CHANGES_REQUESTED", 60));
        run(&mut p, &[]);
        assert!(p.re_requested);
        assert!(p.status.starts_with("재리뷰 요청"));
    }

    #[test]
    fn team_request_counts_when_i_am_in_the_team() {
        let mut p = pr("alice");
        p.pending.push(pending("Org/Core", true));
        run(&mut p, &["org/core"]);
        assert!(p.needs_me && p.via_team_only);

        let mut other = pr("alice");
        other.pending.push(pending("org/other", true));
        run(&mut other, &["org/core"]);
        assert_eq!(other.turn, Turn::WaitingReviewer);
    }

    #[test]
    fn draft_never_nudges() {
        let mut p = pr("alice");
        p.is_draft = true;
        p.pending.push(pending("me", false));
        run(&mut p, &[]);
        assert_eq!(p.turn, Turn::Draft);
        assert!(!p.needs_me);
    }

    #[test]
    fn my_own_pr_waits_for_reviewer() {
        let mut p = pr("me");
        p.pending.push(pending("bob", false));
        run(&mut p, &[]);
        assert!(p.mine && !p.needs_me);
        assert_eq!(p.turn, Turn::WaitingReviewer);
    }

    #[test]
    fn problems_put_the_ball_with_the_author() {
        let mut p = pr("alice");
        p.pending.push(pending("bob", false));
        p.ci_state = "FAILURE".into();
        run(&mut p, &[]);
        assert_eq!(p.turn, Turn::AuthorAction);
        assert!(p.status.contains("CI 실패"));
    }

    #[test]
    fn approval_without_branch_protection_is_ready() {
        let mut p = pr("alice");
        p.reviews.push(review("bob", "APPROVED", 30));
        p.reviews.push(review("bob", "COMMENTED", 10));
        run(&mut p, &[]);
        assert_eq!(p.turn, Turn::ReadyToMerge);
    }

    #[test]
    fn changes_requested_wins_over_approval() {
        let mut p = pr("alice");
        p.reviews.push(review("bob", "APPROVED", 30));
        p.reviews.push(review("carol", "CHANGES_REQUESTED", 20));
        run(&mut p, &[]);
        assert_eq!(p.turn, Turn::AuthorAction);
        assert!(p.status.starts_with("변경 요청 받음"));
    }

    #[test]
    fn required_review_is_not_overridden_by_one_approval() {
        let mut p = pr("alice");
        p.review_decision = "REVIEW_REQUIRED".into();
        p.reviews.push(review("bob", "APPROVED", 30));
        run(&mut p, &[]);
        assert_eq!(p.turn, Turn::AuthorAction);
    }

    #[test]
    fn review_request_is_todo_but_bot_pr_follows_setting() {
        let mut p = pr("alice");
        p.pending.push(pending("me", false));
        run(&mut p, &[]);
        assert!(p.todo && p.todo_reason == "리뷰" && !p.waiting);

        let mut bot = pr("dependabot");
        bot.author_is_bot = true;
        bot.pending.push(pending("me", false));
        run(&mut bot, &[]);
        assert!(bot.needs_me && !bot.todo);
    }

    #[test]
    fn my_pr_waiting_for_reviewer_is_not_todo() {
        let mut p = pr("me");
        p.pending.push(pending("bob", false));
        run(&mut p, &[]);
        assert!(!p.todo && p.waiting);
    }

    #[test]
    fn comment_on_my_pr_is_todo_until_i_move() {
        let mut p = pr("me");
        p.pending.push(pending("bob", false));
        p.feedback_at = Some(Utc::now() - Duration::minutes(10));
        p.author_moved_at = Some(Utc::now() - Duration::minutes(30));
        run(&mut p, &[]);
        assert!(p.todo && p.todo_reason == "댓글" && !p.waiting);

        p.author_moved_at = Some(Utc::now());
        run(&mut p, &[]);
        assert!(!p.todo && p.waiting);
    }

    #[test]
    fn my_draft_problem_ready_and_change_request_are_todo() {
        let mut draft = pr("me");
        draft.is_draft = true;
        run(&mut draft, &[]);
        assert_eq!(draft.todo_reason, "Draft");

        let mut broken = pr("me");
        broken.pending.push(pending("bob", false));
        broken.mergeable = "CONFLICTING".into();
        run(&mut broken, &[]);
        assert_eq!(broken.todo_reason, "충돌");

        let mut ready = pr("me");
        ready.reviews.push(review("bob", "APPROVED", 5));
        ready.feedback_at = Some(Utc::now());
        run(&mut ready, &[]);
        assert_eq!(ready.todo_reason, "머지 가능");

        let mut changes = pr("me");
        changes.reviews.push(review("bob", "CHANGES_REQUESTED", 5));
        run(&mut changes, &[]);
        assert_eq!(changes.todo_reason, "변경 요청");
    }

    #[test]
    fn other_peoples_prs_without_my_request_are_neither() {
        let mut p = pr("alice");
        p.pending.push(pending("bob", false));
        p.feedback_at = Some(Utc::now());
        run(&mut p, &[]);
        assert!(!p.todo && !p.waiting);
    }

    #[test]
    fn stale_after_configured_days() {
        let mut p = pr("alice");
        p.updated_at = Utc::now() - Duration::days(6);
        run(&mut p, &[]);
        assert!(p.stale && p.status.contains("변화 없음"));
    }
}
