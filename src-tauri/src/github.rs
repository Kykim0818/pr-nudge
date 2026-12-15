//! github.com API 클라이언트. 토큰은 gh CLI에서 받아 메모리에만 둔다.

use crate::config::RepoRef;
use crate::model::{clip, PendingReviewer, PullRequest, Review, Turn};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

const API: &str = "https://api.github.com";

const REPO_QUERY: &str = r#"
query($owner:String!, $name:String!) {
  repository(owner:$owner, name:$name) {
    pullRequests(states:OPEN, first:100, orderBy:{field:UPDATED_AT, direction:DESC}) {
      pageInfo { hasNextPage }
      nodes {
        number title url isDraft createdAt updatedAt mergeable reviewDecision
        author { login __typename }
        reviewRequests(first:30) { nodes { requestedReviewer { ...Reviewer } } }
        reviews(last:60) { nodes { state submittedAt author { login } } }
        timelineItems(last:40, itemTypes:[REVIEW_REQUESTED_EVENT]) {
          nodes { ... on ReviewRequestedEvent { createdAt requestedReviewer { ...Reviewer } } }
        }
        commits(last:1) { nodes { commit { statusCheckRollup { state } } } }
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
    notifications_last_modified: Option<String>,
    pub login: Option<String>,
    /// 내가 속한 팀, 소문자 "org/slug"
    pub teams: HashSet<String>,
    pub rate_remaining: Option<i64>,
    pub poll_interval_hint: u64,
}

/// GUI 앱은 셸의 PATH를 물려받지 못할 수 있어(특히 macOS) 흔한 설치 경로도 시도한다.
fn gh_candidates() -> Vec<&'static str> {
    let mut list = vec!["gh"];
    if cfg!(target_os = "macos") {
        list.extend(["/opt/homebrew/bin/gh", "/usr/local/bin/gh"]);
    } else if cfg!(unix) {
        list.extend(["/usr/bin/gh", "/usr/local/bin/gh", "/home/linuxbrew/.linuxbrew/bin/gh"]);
    }
    list
}

fn read_token() -> Result<String, String> {
    let mut found = false;
    for gh in gh_candidates() {
        let mut cmd = Command::new(gh);
        cmd.args(["auth", "token", "--hostname", "github.com"]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: 콘솔 창이 깜빡이지 않게
        }
        let Ok(output) = cmd.output() else { continue };
        found = true;
        let token = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if output.status.success() && !token.is_empty() {
            return Ok(token);
        }
    }
    Err(if found {
        "gh 로그인이 필요합니다. 터미널에서 'gh auth login'을 실행하세요.".to_string()
    } else {
        "gh CLI를 찾을 수 없습니다. https://cli.github.com 에서 설치하세요.".to_string()
    })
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

impl GitHub {
    pub fn new() -> Result<GitHub, String> {
        // OS 인증서 저장소를 쓴다. 사내 프록시가 자체 인증서로 TLS를 검사해도 동작하게 하기 위함.
        let tls = native_tls::TlsConnector::new().map_err(|e| format!("TLS 초기화 실패: {e}"))?;
        let agent = ureq::AgentBuilder::new()
            .tls_connector(Arc::new(tls))
            .timeout(Duration::from_secs(20))
            .try_proxy_from_env(true)
            .build();
        Ok(GitHub {
            agent,
            token: None,
            notifications_last_modified: None,
            login: None,
            teams: HashSet::new(),
            rate_remaining: None,
            poll_interval_hint: 60,
        })
    }

    fn send(&mut self, method: &str, url: &str, body: Option<&Value>, if_modified_since: Option<&str>) -> Result<Response, String> {
        for attempt in 0..2 {
            let token = match &self.token {
                Some(t) => t.clone(),
                None => {
                    let t = read_token()?;
                    self.token = Some(t.clone());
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
            if status == 401 && attempt == 0 {
                self.token = None; // gh에서 토큰이 갱신됐을 수 있으니 한 번 다시 읽는다
                continue;
            }
            return Ok(Response { status, body, poll_interval, last_modified });
        }
        Err("인증에 실패했습니다.".to_string())
    }

    fn graphql(&mut self, query: &str, variables: Value) -> Result<Value, String> {
        let payload = json!({ "query": query, "variables": variables });
        let resp = self.send("POST", &format!("{API}/graphql"), Some(&payload), None)?;
        if resp.status != 200 {
            return Err(format!("GitHub 응답 {}: {}", resp.status, clip(&resp.body, 200)));
        }
        let mut root: Value = serde_json::from_str(&resp.body).map_err(|e| format!("응답 해석 실패: {e}"))?;
        if let Some(message) = root["errors"][0]["message"].as_str() {
            return Err(message.to_string());
        }
        Ok(root["data"].take())
    }

    /// 내 계정과 소속 팀을 읽는다. 팀 단위 리뷰 요청을 판별하는 데 쓴다.
    pub fn load_identity(&mut self) -> Result<(), String> {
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
        let data = self.graphql(REPO_QUERY, json!({ "owner": repo.owner, "name": repo.name }))?;
        let prs = &data["repository"]["pullRequests"];
        if prs.is_null() {
            return Err("저장소를 찾을 수 없거나 접근 권한이 없습니다.".to_string());
        }
        let truncated = prs["pageInfo"]["hasNextPage"].as_bool().unwrap_or(false);

        let mut result = Vec::new();
        for n in nodes(prs) {
            let author = n["author"]["login"].as_str().unwrap_or("(삭제된 계정)").to_string();
            let created_at = date(&n["createdAt"]).unwrap_or_else(Utc::now);

            // 리뷰어별로 가장 최근 요청 시각
            let mut requested_at: HashMap<String, DateTime<Utc>> = HashMap::new();
            for ev in nodes(&n["timelineItems"]) {
                if let (Some((name, _)), Some(at)) = (reviewer(&ev["requestedReviewer"]), date(&ev["createdAt"])) {
                    requested_at.insert(name.to_ascii_lowercase(), at);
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
                if state == "PENDING" || who.eq_ignore_ascii_case(&author) {
                    continue;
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
