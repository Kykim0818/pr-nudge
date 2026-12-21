//! github.com API 클라이언트. 토큰은 gh CLI에서 받아 메모리에만 둔다.

use crate::auth::{self, Source, NEED_LOGIN};
use crate::config::RepoRef;
use crate::model::{clip, PendingReviewer, PullRequest, Review, Turn};
use crate::practice;
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

const API: &str = "https://api.github.com";

/// GitHub는 권한이 없는 비공개 저장소를 "없는 저장소"로 응답한다.
pub const NO_ACCESS: &str = "저장소를 찾을 수 없거나 접근 권한이 없습니다.";
/// 앱 로그인에서 같은 응답이 오면 조직이 OAuth 앱을 제한하고 있을 가능성이 크다.
pub const NO_ACCESS_APP: &str = "저장소가 보이지 않습니다. 주소가 맞다면, 조직이 PR Nudge 앱을 아직 승인하지 않은 것입니다.";

const REPO_QUERY: &str = r#"
query($owner:String!, $name:String!) {
  repository(owner:$owner, name:$name) {
    pullRequests(states:OPEN, first:100, orderBy:{field:UPDATED_AT, direction:DESC}) {
      pageInfo { hasNextPage }
      nodes {
        number title url isDraft createdAt updatedAt mergeable reviewDecision
        author { login __typename }
        reviewRequests(first:30) { nodes { requestedReviewer { ...Reviewer } } }
        reviews(last:60) { nodes { state submittedAt author { login __typename } } }
        comments(last:30) { nodes { createdAt author { login __typename } } }
        timelineItems(last:40, itemTypes:[REVIEW_REQUESTED_EVENT]) {
          nodes { ... on ReviewRequestedEvent { createdAt requestedReviewer { ...Reviewer } } }
        }
        commits(last:1) { nodes { commit { committedDate statusCheckRollup { state } } } }
      }
    }
  }
}
fragment Reviewer on RequestedReviewer {
  __typename
  ... on User { login }
  ... on Bot { login }
  ... on Mannequin { login }
  ... on Team { slug organization { login } }
}"#;

struct Response {
    status: u16,
    body: String,
    poll_interval: Option<u64>,
    last_modified: Option<String>,
}

pub struct GitHub {
    agent: ureq::Agent,
    token: Option<String>,
    pub source: Option<Source>,
    notifications_last_modified: Option<String>,
    pub login: Option<String>,
    /// 내가 속한 팀, 소문자 "org/slug"
    pub teams: HashSet<String>,
    pub rate_remaining: Option<i64>,
    pub poll_interval_hint: u64,
}

fn date(v: &Value) -> Option<DateTime<Utc>> {
    v.as_str()
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.with_timezone(&Utc))
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

fn nodes(v: &Value) -> &[Value] {
    v["nodes"].as_array().map(Vec::as_slice).unwrap_or(&[])
}

/// (이름, 팀 여부). 삭제된 계정처럼 읽을 수 없으면 None.
fn reviewer(node: &Value) -> Option<(String, bool)> {
    if node["__typename"] == "Team" {
        let org = node["organization"]["login"].as_str()?;
        let slug = node["slug"].as_str()?;
        Some((format!("{org}/{slug}"), true))
    } else {
        Some((node["login"].as_str()?.to_string(), false))
    }
}

/// OS 인증서 저장소를 쓰는 HTTP 클라이언트. 사내 프록시가 자체 인증서로 TLS를 검사해도 동작하게 하기 위함.
pub fn new_agent() -> Result<ureq::Agent, String> {
    let tls = native_tls::TlsConnector::new().map_err(|e| format!("TLS 초기화 실패: {e}"))?;
    Ok(ureq::AgentBuilder::new()
        .tls_connector(Arc::new(tls))
        .timeout(Duration::from_secs(20))
        .try_proxy_from_env(true)
        .build())
}

impl GitHub {
    pub fn new() -> Result<GitHub, String> {
        Ok(GitHub {
            agent: new_agent()?,
            token: None,
            source: None,
            notifications_last_modified: None,
            login: None,
            teams: HashSet::new(),
            rate_remaining: None,
            // 연습 모드는 상황이 초 단위로 바뀌므로 자주 본다
            poll_interval_hint: if practice::active() { 3 } else { 60 },
        })
    }

    fn send(&mut self, method: &str, url: &str, body: Option<&Value>, if_modified_since: Option<&str>) -> Result<Response, String> {
        for attempt in 0..2 {
            let token = match &self.token {
                Some(t) => t.clone(),
                None => {
                    let (t, source) = auth::current().ok_or_else(|| NEED_LOGIN.to_string())?;
                    self.token = Some(t.clone());
                    self.source = Some(source);
                    t
                }
            };
            let mut req = self
                .agent
                .request(method, url)
                .set("User-Agent", "pr-nudge")
                .set("Accept", "application/vnd.github+json")
                .set("Authorization", &format!("Bearer {token}"));
            if let Some(since) = if_modified_since {
                req = req.set("If-Modified-Since", since);
            }
            let result = match body {
                Some(b) => req.send_json(b),
                None => req.call(),
            };
            let resp = match result {
                Ok(r) => r,
                Err(ureq::Error::Status(_, r)) => r,
                Err(ureq::Error::Transport(t)) => return Err(format!("네트워크 오류: {t}")),
            };
            let status = resp.status();
            let header = |name: &str| resp.header(name).map(str::to_string);
            let rate_remaining = header("X-RateLimit-Remaining").and_then(|v| v.parse().ok());
            let poll_interval = header("X-Poll-Interval").and_then(|v| v.parse().ok());
            let last_modified = header("Last-Modified");
            let body = resp.into_string().unwrap_or_default();

            if rate_remaining.is_some() {
                self.rate_remaining = rate_remaining;
            }
            if status == 401 {
                self.token = None;
                if attempt == 0 {
                    continue; // 토큰이 갱신됐을 수 있으니 한 번 다시 읽는다
                }
                // 다시 읽은 토큰도 거부됐다. 앱 로그인 토큰이면 지우고 다시 로그인하게 한다.
                return Err(if self.source == Some(Source::App) {
                    auth::clear_token();
                    NEED_LOGIN.to_string()
                } else {
                    "GitHub가 gh CLI의 토큰을 거부했습니다. 터미널에서 'gh auth login'을 다시 실행하세요.".to_string()
                });
            }
            return Ok(Response { status, body, poll_interval, last_modified });
        }
        Err(NEED_LOGIN.to_string())
    }

    fn graphql(&mut self, query: &str, variables: Value) -> Result<Value, String> {
        let payload = json!({ "query": query, "variables": variables });
        let resp = self.send("POST", &format!("{API}/graphql"), Some(&payload), None)?;
        if resp.status != 200 {
            return Err(format!("GitHub 응답 {}: {}", resp.status, clip(&resp.body, 200)));
        }
        let mut root: Value = serde_json::from_str(&resp.body).map_err(|e| format!("응답 해석 실패: {e}"))?;
        if root["errors"][0]["type"] == "NOT_FOUND" {
            let app_login = self.source == Some(Source::App);
            return Err(if app_login { NO_ACCESS_APP } else { NO_ACCESS }.to_string());
        }
        if let Some(message) = root["errors"][0]["message"].as_str() {
            return Err(message.to_string());
        }
        Ok(root["data"].take())
    }

    /// 내 계정과 소속 팀을 읽는다. 팀 단위 리뷰 요청을 판별하는 데 쓴다.
    pub fn load_identity(&mut self) -> Result<(), String> {
        if practice::active() {
            practice::check()?;
            self.login = Some(practice::ME.to_string());
            self.source = Some(Source::App);
            return Ok(());
        }
        let data = self.graphql("query { viewer { login } }", Value::Null)?;
        let login = data["viewer"]["login"].as_str().ok_or("계정 정보를 읽지 못했습니다.")?.to_string();

        let mut teams = HashSet::new();
        for page in 1..=5 {
            let resp = self.send("GET", &format!("{API}/user/teams?per_page=100&page={page}"), None, None)?;
            if resp.status != 200 {
                break; // 팀 조회 권한이 없어도 개인 요청은 동작한다
            }
            let list: Vec<Value> = serde_json::from_str(&resp.body).unwrap_or_default();
            for team in &list {
                if let (Some(org), Some(slug)) = (team["organization"]["login"].as_str(), team["slug"].as_str()) {
                    teams.insert(format!("{org}/{slug}").to_ascii_lowercase());
                }
            }
            if list.len() < 100 {
                break;
            }
        }
        self.login = Some(login);
        self.teams = teams;
        Ok(())
    }

    /// 알림함에 변화가 있는지 조건부 요청으로 확인한다. 변화가 없으면(304) 호출 한도를 쓰지 않는다.
    pub fn notifications_changed(&mut self) -> Result<bool, String> {
        if practice::active() {
            practice::check()?;
            return Ok(true);
        }
        let since = self.notifications_last_modified.clone();
        let resp = self.send("GET", &format!("{API}/notifications?per_page=1"), None, since.as_deref())?;
        if let Some(hint) = resp.poll_interval.filter(|h| *h > 0) {
            self.poll_interval_hint = hint;
        }
        if resp.status != 200 {
            return Ok(false);
        }
        if resp.last_modified.is_some() {
            self.notifications_last_modified = resp.last_modified;
        }
        Ok(true)
    }

    /// 저장소의 열린 PR을 읽는다. 두 번째 값은 100건을 넘어 잘렸는지 여부.
    pub fn fetch_repo(&mut self, repo: &RepoRef) -> Result<(Vec<PullRequest>, bool), String> {
        if practice::active() {
            return Ok((practice::prs(&repo.full(), crate::clock::now()), false));
        }
        let data = self.graphql(REPO_QUERY, json!({ "owner": repo.owner, "name": repo.name }))?;
        let prs = &data["repository"]["pullRequests"];
        if prs.is_null() {
            return Err(NO_ACCESS.to_string());
        }
        let truncated = prs["pageInfo"]["hasNextPage"].as_bool().unwrap_or(false);

        let mut result = Vec::new();
        for n in nodes(prs) {
            let author = n["author"]["login"].as_str().unwrap_or("(삭제된 계정)").to_string();
            let created_at = date(&n["createdAt"]).unwrap_or_else(Utc::now);

            // 리뷰어별로 가장 최근 요청 시각
            let mut requested_at: HashMap<String, DateTime<Utc>> = HashMap::new();
            // "마지막으로 움직인 사람"을 가리기 위한 두 시각
            let mut feedback_at: Option<DateTime<Utc>> = None;
            let mut author_moved_at: Option<DateTime<Utc>> = None;
            for ev in nodes(&n["timelineItems"]) {
                if let (Some((name, _)), Some(at)) = (reviewer(&ev["requestedReviewer"]), date(&ev["createdAt"])) {
                    requested_at.insert(name.to_ascii_lowercase(), at);
                    author_moved_at = author_moved_at.max(Some(at));
                }
            }
            if let Some(at) = nodes(&n["commits"]).last().and_then(|c| date(&c["commit"]["committedDate"])) {
                author_moved_at = author_moved_at.max(Some(at));
            }
            for c in nodes(&n["comments"]) {
                let Some(at) = date(&c["createdAt"]) else { continue };
                if c["author"]["login"].as_str().is_some_and(|who| who.eq_ignore_ascii_case(&author)) {
                    author_moved_at = author_moved_at.max(Some(at));
                } else if c["author"]["__typename"] != "Bot" {
                    feedback_at = feedback_at.max(Some(at));
                }
            }

            let mut pending: Vec<PendingReviewer> = Vec::new();
            for rr in nodes(&n["reviewRequests"]) {
                let Some((name, is_team)) = reviewer(&rr["requestedReviewer"]) else { continue };
                // GitHub가 같은 리뷰어를 두 번 돌려주는 경우가 있다(직접 지정 + CODEOWNERS 등)
                if pending.iter().any(|p| p.name.eq_ignore_ascii_case(&name)) {
                    continue;
                }
                let since = requested_at.get(&name.to_ascii_lowercase()).copied();
                pending.push(PendingReviewer { name, is_team, since });
            }

            let mut reviews: Vec<Review> = Vec::new();
            for rv in nodes(&n["reviews"]) {
                let (Some(who), Some(at)) = (rv["author"]["login"].as_str(), date(&rv["submittedAt"])) else { continue };
                let state = text(&rv["state"]);
                if state == "PENDING" {
                    continue;
                }
                // 코드 줄에 단 댓글과 답글은 코멘트 리뷰로 들어온다
                if who.eq_ignore_ascii_case(&author) {
                    author_moved_at = author_moved_at.max(Some(at));
                    continue;
                }
                if state == "COMMENTED" && rv["author"]["__typename"] != "Bot" {
                    feedback_at = feedback_at.max(Some(at));
                }
                reviews.push(Review { author: who.to_string(), state, submitted_at: at });
            }
            reviews.sort_by_key(|r| r.submitted_at);

            let ci_state = nodes(&n["commits"])
                .last()
                .map(|c| text(&c["commit"]["statusCheckRollup"]["state"]))
                .unwrap_or_default();

            result.push(PullRequest {
                repo: repo.full(),
                number: n["number"].as_i64().unwrap_or(0),
                title: text(&n["title"]),
                url: text(&n["url"]),
                author_is_bot: n["author"]["__typename"] == "Bot",
                author,
                is_draft: n["isDraft"].as_bool().unwrap_or(false),
                created_at,
                updated_at: date(&n["updatedAt"]).unwrap_or(created_at),
                mergeable: text(&n["mergeable"]),
                ci_state,
                review_decision: text(&n["reviewDecision"]),
                pending,
                reviews,
                feedback_at,
                author_moved_at,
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
            });
        }
        Ok((result, truncated))
    }
}

/// 로그인한 계정이 접근할 수 있는 저장소. 최근에 푸시된 순서. 설정 화면에서 골라 추가하는 데 쓴다.
pub fn list_repos() -> Result<Vec<Value>, String> {
    const QUERY: &str = "query($after: String) { viewer { repositories(first: 100, after: $after,         affiliations: [OWNER, COLLABORATOR, ORGANIZATION_MEMBER], ownerAffiliations: [OWNER, COLLABORATOR, ORGANIZATION_MEMBER],         orderBy: {field: PUSHED_AT, direction: DESC}) { nodes { nameWithOwner isPrivate isArchived } pageInfo { hasNextPage endCursor } } } }";
    if practice::active() {
        return Ok(practice::REPOS.iter().map(|name| json!({ "name": name, "private": false })).collect());
    }
    let mut gh = GitHub::new()?;
    let mut repos = Vec::new();
    let mut after = Value::Null;
    // 아주 많은 저장소에 접근할 수 있는 계정에서 끝없이 읽지 않도록 1000개까지만
    for _ in 0..10 {
        let mut data = gh.graphql(QUERY, json!({ "after": after }))?;
        let page = &mut data["viewer"]["repositories"];
        for node in nodes(page) {
            if node["isArchived"] == true {
                continue;
            }
            repos.push(json!({ "name": node["nameWithOwner"], "private": node["isPrivate"] }));
        }
        if page["pageInfo"]["hasNextPage"] != true {
            break;
        }
        after = page["pageInfo"]["endCursor"].take();
    }
    Ok(repos)
}

#[cfg(test)]
mod live_tests {
    /// 실제 계정으로 저장소 목록을 읽는다. 로그인된 PC에서만: cargo test -- --ignored list_repos
    #[test]
    #[ignore]
    fn list_repos_reads_accessible_repositories() {
        let started = std::time::Instant::now();
        let repos = super::list_repos().expect("저장소 목록");
        println!("{}개, {:?}", repos.len(), started.elapsed());
        assert!(!repos.is_empty());
    }
}
