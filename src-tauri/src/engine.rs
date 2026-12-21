//! 백그라운드에서 GitHub를 조회하고 상태 변화를 알림으로 바꾼다.
//! 대기는 조건 변수의 타임아웃으로 하므로 쉬는 동안 CPU를 쓰지 않는다.

use crate::auth::NEED_LOGIN;
use crate::config::{self, Config};
use crate::github::{GitHub, NO_ACCESS_APP};
use crate::model::{self, clip, PullRequest, Turn};
use crate::practice;
use chrono::{DateTime, Duration, Local, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::SystemTime;

#[derive(Clone, Debug)]
pub struct Notice {
    pub title: String,
    pub body: String,
    /// None이면 클릭 시 막대를 연다
    pub url: Option<String>,
}

#[derive(Default)]
pub struct Snapshot {
    pub prs: Vec<PullRequest>,
    pub errors: Vec<String>,
    pub updated: Option<DateTime<Local>>,
    pub rate_remaining: Option<i64>,
    pub login: Option<String>,
    pub repo_count: usize,
    /// 쓸 수 있는 토큰이 없어 로그인이 필요한 상태
    pub needs_login: bool,
    /// 토큰 출처: "gh"(gh CLI) 또는 "app"(앱 로그인)
    pub auth: Option<&'static str>,
    /// 앱 로그인으로는 보이지 않는 저장소가 있다. 조직의 앱 승인이 필요할 수 있다.
    pub needs_org_approval: bool,
}

impl Snapshot {
    /// 내가 열어 봐야 하는 PR의 수. 막대의 동그라미와 트레이 아이콘이 보여주는 숫자.
    pub fn todo_count(&self) -> usize {
        self.prs.iter().filter(|p| p.todo).count()
    }

    /// 내 PR 중 리뷰어 차례라 기다리는 것의 수.
    pub fn waiting_count(&self) -> usize {
        self.prs.iter().filter(|p| p.waiting).count()
    }
}

/// 엔진이 바깥(트레이·알림·화면)에 알리는 통로.
pub trait Sink: Send + Sync + 'static {
    fn notify(&self, notice: Notice);
    fn updated(&self);
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct PrState {
    last_notified: Option<DateTime<Utc>>,
    snooze_until: Option<DateTime<Utc>>,
    request_since: Option<DateTime<Utc>>,
    last_review_seen: Option<DateTime<Utc>>,
    was_ready: bool,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Persisted {
    repos: HashSet<String>,
    prs: HashMap<String, PrState>,
    /// 이 시각까지 모든 알림을 끈다. 화면의 숫자는 계속 갱신된다.
    mute_until: Option<DateTime<Utc>>,
}

#[derive(Default)]
struct States {
    saved: Persisted,
    /// 근무 시간이 될 때까지 보류한 알림
    held: Vec<Notice>,
}

struct Inner {
    snapshot: Mutex<Arc<Snapshot>>,
    states: Mutex<States>,
    force: Mutex<bool>,
    wake: Condvar,
    stop: AtomicBool,
    reset_auth: AtomicBool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone)]
pub struct Engine {
    inner: Arc<Inner>,
}

impl Engine {
    pub fn new() -> Engine {
        Engine {
            inner: Arc::new(Inner {
                snapshot: Mutex::new(Arc::new(Snapshot::default())),
                states: Mutex::new(States::default()),
                force: Mutex::new(false),
                wake: Condvar::new(),
                stop: AtomicBool::new(false),
                reset_auth: AtomicBool::new(false),
            }),
        }
    }

    pub fn snapshot(&self) -> Arc<Snapshot> {
        lock(&self.inner.snapshot).clone()
    }

    pub fn start(&self, sink: Arc<dyn Sink>) {
        lock(&self.inner.states).saved = load_state();
        let inner = self.inner.clone();
        std::thread::Builder::new()
            .name("pr-nudge-engine".into())
            .spawn(move || Worker::new(inner, Some(sink)).run())
            .expect("엔진 스레드를 시작하지 못했습니다");
    }

    pub fn stop(&self) {
        self.inner.stop.store(true, Ordering::SeqCst);
        self.inner.wake.notify_all();
    }

    pub fn refresh_now(&self) {
        *lock(&self.inner.force) = true;
        self.inner.wake.notify_all();
    }

    /// 로그인·로그아웃 뒤에 부른다. 기억해 둔 토큰과 계정을 버리고 바로 다시 조회한다.
    pub fn reset_auth(&self) {
        self.inner.reset_auth.store(true, Ordering::SeqCst);
        self.refresh_now();
    }

    /// 알림 기록을 모두 잊는다. 연습 모드에서 상황을 바꿀 때 쓴다.
    pub fn forget(&self) {
        let mut states = lock(&self.inner.states);
        states.saved.prs.clear();
        states.saved.mute_until = None;
        states.held.clear();
        save_state(&states.saved);
    }

    /// 이 PR의 알림을 내일 0시까지 끈다.
    pub fn snooze(&self, key: &str) {
        let mut states = lock(&self.inner.states);
        states.saved.prs.entry(key.to_string()).or_default().snooze_until = tomorrow_midnight();
        save_state(&states.saved);
    }

    /// 모든 알림을 잠시 끈다. minutes가 없으면 내일 0시까지. 그동안 생긴 소식은 풀릴 때 한 번에 나간다.
    pub fn mute(&self, minutes: Option<i64>) {
        let until = match minutes {
            Some(m) => Some(Utc::now() + Duration::minutes(m.clamp(1, 24 * 60))),
            None => tomorrow_midnight(),
        };
        let mut states = lock(&self.inner.states);
        states.saved.mute_until = until;
        save_state(&states.saved);
    }

    pub fn unmute(&self) {
        let mut states = lock(&self.inner.states);
        states.saved.mute_until = None;
        save_state(&states.saved);
        drop(states);
        // 밀린 소식을 다음 주기까지 기다리지 않고 바로 내보낸다
        self.inner.wake.notify_all();
    }

    /// 알림이 꺼져 있으면 풀리는 시각.
    pub fn muted_until(&self) -> Option<DateTime<Utc>> {
        lock(&self.inner.states).saved.mute_until.filter(|until| *until > Utc::now())
    }

    pub fn is_snoozed(&self, key: &str) -> bool {
        lock(&self.inner.states)
            .saved
            .prs
            .get(key)
            .and_then(|s| s.snooze_until)
            .is_some_and(|until| until > Utc::now())
    }

    /// 알림·상태 저장 없이 한 번만 조회한다(--once).
    pub fn run_once(&self) -> Result<Arc<Snapshot>, String> {
        let mut worker = Worker::new(self.inner.clone(), None);
        worker.cfg = Config::load()?;
        worker.ensure_client()?;
        worker.refresh(false);
        Ok(self.snapshot())
    }
}

fn tomorrow_midnight() -> Option<DateTime<Utc>> {
    (Local::now() + Duration::days(1))
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .and_then(|t| t.and_local_timezone(Local).earliest())
        .map(|t| t.with_timezone(&Utc))
}

fn load_state() -> Persisted {
    // 상태 파일이 없거나 깨졌으면 처음부터 다시 쌓는다
    std::fs::read_to_string(config::state_path())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save_state(saved: &Persisted) {
    if let Ok(text) = serde_json::to_string(saved) {
        let _ = std::fs::write(config::state_path(), text);
    }
}

struct Worker {
    inner: Arc<Inner>,
    sink: Option<Arc<dyn Sink>>,
    gh: Option<GitHub>,
    cfg: Config,
    cfg_stamp: Option<SystemTime>,
    last_refresh: Option<DateTime<Utc>>,
    /// 로그인 필요 알림을 이미 띄웠는지. 로그인될 때까지 한 번만 알린다.
    login_notified: bool,
}

impl Worker {
    fn new(inner: Arc<Inner>, sink: Option<Arc<dyn Sink>>) -> Worker {
        Worker { inner, sink, gh: None, cfg: Config::default(), cfg_stamp: None, last_refresh: None, login_notified: false }
    }

    fn ensure_client(&mut self) -> Result<&mut GitHub, String> {
        if self.gh.is_none() {
            self.gh = Some(GitHub::new()?);
        }
        let gh = self.gh.as_mut().expect("방금 채움");
        if gh.login.is_none() {
            gh.load_identity()?;
        }
        Ok(gh)
    }

    fn run(mut self) {
        let mut first = true;
        while !self.inner.stop.load(Ordering::SeqCst) {
            let wait_seconds = match self.tick(first) {
                Ok(seconds) => {
                    first = false;
                    self.login_notified = false;
                    seconds
                }
                Err(message) => {
                    self.publish_error(message);
                    if practice::active() { 3 } else { 60 }
                }
            };
            let mut force = lock(&self.inner.force);
            if !*force {
                let timeout = std::time::Duration::from_secs(wait_seconds);
                force = self.inner.wake.wait_timeout(force, timeout).unwrap_or_else(|e| e.into_inner()).0;
            }
            drop(force);
        }
    }

    /// 한 주기를 돌고, 다음 주기까지 기다릴 초를 돌려준다.
    fn tick(&mut self, first: bool) -> Result<u64, String> {
        if self.inner.reset_auth.swap(false, Ordering::SeqCst) {
            self.gh = None;
            self.last_refresh = None;
        }
        let config_changed = self.reload_config_if_changed()?;
        let gh = self.ensure_client()?;
        let changed = gh.notifications_changed()?;
        let rate_low = gh.rate_remaining.is_some_and(|r| r < 500);
        let hint = gh.poll_interval_hint;

        // 한도가 얼마 안 남으면 전체 갱신을 느리게 한다
        let refresh_minutes = if rate_low { self.cfg.refresh_minutes * 4 } else { self.cfg.refresh_minutes };
        let overdue = self.last_refresh.is_none_or(|t| (Utc::now() - t).num_minutes() >= refresh_minutes);
        let forced = std::mem::take(&mut *lock(&self.inner.force));

        if first || changed || forced || config_changed || overdue {
            self.refresh(true);
        }
        self.remind();
        Ok(self.cfg.poll_seconds.max(hint))
    }

    fn reload_config_if_changed(&mut self) -> Result<bool, String> {
        let stamp = std::fs::metadata(config::config_path()).and_then(|m| m.modified()).ok();
        if stamp == self.cfg_stamp && stamp.is_some() {
            return Ok(false);
        }
        self.cfg = Config::load()?;
        self.cfg_stamp = stamp;
        Ok(true)
    }

    fn publish(&self, snapshot: Snapshot) {
        *lock(&self.inner.snapshot) = Arc::new(snapshot);
        if let Some(sink) = &self.sink {
            sink.updated();
        }
    }

    fn publish_error(&mut self, message: String) {
        let prev = lock(&self.inner.snapshot).clone();
        let needs_login = message == NEED_LOGIN;
        if needs_login {
            // 다른 계정의 PR이 남아 보이지 않게 비우고, 다음에 토큰을 처음부터 다시 찾는다
            self.gh = None;
            if !self.login_notified {
                self.login_notified = true;
                self.emit(Notice {
                    title: NEED_LOGIN.to_string(),
                    body: "이 알림을 누르거나 트레이 아이콘을 눌러 로그인하세요.".to_string(),
                    url: None,
                });
            }
        }
        self.publish(Snapshot {
            prs: if needs_login { Vec::new() } else { prev.prs.clone() },
            errors: vec![message],
            updated: prev.updated,
            rate_remaining: self.gh.as_ref().and_then(|g| g.rate_remaining),
            login: self.gh.as_ref().and_then(|g| g.login.clone()),
            repo_count: self.cfg.repos.len(),
            needs_login,
            auth: self.gh.as_ref().and_then(|g| g.source).map(|s| s.label()),
            needs_org_approval: false,
        });
    }

    fn refresh(&mut self, track: bool) {
        let prev = lock(&self.inner.snapshot).clone();
        let now = Utc::now();
        let cfg = self.cfg.clone();
        let Some(gh) = self.gh.as_mut() else { return };
        let me = gh.login.clone().unwrap_or_default();

        let mut snap = Snapshot::default();
        let mut fetched: HashSet<String> = HashSet::new();

        if cfg.repos.is_empty() {
            snap.errors.push("연결된 저장소가 없습니다. 설정에서 저장소를 연결하세요.".into());
        }
        for bad in &cfg.bad_repos {
            snap.errors.push(format!("저장소 주소를 해석하지 못했습니다: {bad}"));
        }

        for repo in &cfg.repos {
            match gh.fetch_repo(repo) {
                Ok((mut prs, truncated)) => {
                    for pr in &mut prs {
                        model::classify(pr, &me, &gh.teams, &cfg, now);
                    }
                    snap.prs.extend(prs);
                    fetched.insert(repo.full());
                    if truncated {
                        snap.errors.push(format!("{}: 열린 PR이 100건을 넘어 최근 갱신된 100건만 표시합니다.", repo.full()));
                    }
                }
                Err(message) => {
                    snap.needs_org_approval |= message == NO_ACCESS_APP;
                    snap.errors.push(format!("{}: {message}", repo.full()));
                    // 실패한 저장소는 직전 결과를 유지한다
                    snap.prs.extend(prev.prs.iter().filter(|p| p.repo.eq_ignore_ascii_case(&repo.full())).cloned());
                }
            }
        }

        snap.updated = Some(Local::now());
        snap.rate_remaining = gh.rate_remaining;
        snap.login = Some(me);
        snap.auth = gh.source.map(|s| s.label());
        snap.repo_count = cfg.repos.len();

        if track {
            self.diff(&snap.prs, &fetched, now);
        }
        self.last_refresh = Some(now);
        self.publish(snap);
    }

    /// 직전 상태와 비교해 "내 PR에 리뷰 도착", "머지 가능" 알림을 만들고 리마인드 타이머를 관리한다.
    fn diff(&self, prs: &[PullRequest], fetched: &HashSet<String>, now: DateTime<Utc>) {
        let mut guard = lock(&self.inner.states);
        let states = &mut *guard;
        let mut alive: HashSet<String> = HashSet::new();

        for pr in prs {
            let key = pr.key();
            alive.insert(key.clone());
            if !fetched.contains(&pr.repo) {
                continue;
            }
            // 처음 보는 저장소는 기존 리뷰를 "새 소식"으로 알리지 않는다
            let silent = !states.saved.repos.contains(&pr.repo);
            let st = states.saved.prs.entry(key.clone()).or_default();

            if pr.mine {
                let seen = st.last_review_seen;
                // 리뷰어별 마지막 새 리뷰. BTreeMap이라 알림 문구의 순서가 일정하다.
                let mut fresh: BTreeMap<&str, &str> = BTreeMap::new();
                for r in pr.reviews.iter().filter(|r| seen.is_none_or(|s| r.submitted_at > s)) {
                    fresh.insert(&r.author, model::review_state(&r.state));
                }
                if let Some(latest) = pr.reviews.iter().map(|r| r.submitted_at).max() {
                    st.last_review_seen = Some(seen.map_or(latest, |s| s.max(latest)));
                }

                let ready = pr.turn == Turn::ReadyToMerge;
                let became_ready = ready && !st.was_ready;
                st.was_ready = ready;

                if !silent && !fresh.is_empty() {
                    let who: Vec<String> = fresh.iter().map(|(a, s)| format!("{a} {s}")).collect();
                    let tail = if became_ready { " → 머지 가능" } else { "" };
                    states.held.push(Notice {
                        title: format!("리뷰 도착 · {key}"),
                        body: format!("{}{tail}\n{}", who.join(", "), pr.title),
                        url: Some(pr.url.clone()),
                    });
                } else if !silent && became_ready {
                    states.held.push(Notice {
                        title: format!("머지 가능 · {key}"),
                        body: pr.title.clone(),
                        url: Some(pr.url.clone()),
                    });
                }
            }

            if pr.needs_me {
                let newer = matches!((pr.my_request_since, st.request_since), (Some(new), Some(old)) if new > old);
                if st.request_since.is_none() || newer {
                    st.request_since = Some(pr.my_request_since.unwrap_or(now));
                    st.last_notified = None; // 새 요청·재요청은 즉시 알린다
                    st.snooze_until = None;
                }
            } else {
                st.request_since = None;
                st.last_notified = None;
                st.snooze_until = None;
            }
        }

        // 닫힌 PR의 상태는 버린다. 조회에 실패한 저장소의 것은 남겨 둔다.
        states.saved.prs.retain(|key, _| {
            let repo = key.rsplit_once('#').map_or("", |(repo, _)| repo);
            alive.contains(key) || !fetched.contains(repo)
        });
        states.saved.repos.extend(fetched.iter().cloned());
        save_state(&states.saved);
    }

    fn emit(&self, notice: Notice) {
        if let Some(sink) = &self.sink {
            sink.notify(notice);
        }
    }

    /// 근무 시간에만 알린다. 그 외 시간에 생긴 소식은 held에 쌓였다가 다음 근무 시간에 나간다.
    fn remind(&self) {
        // 알림은 상태 잠금을 놓은 뒤에 내보낸다. 알림을 받는 쪽(창과 트레이)은 화면 스레드를 기다리고,
        // 화면 스레드는 같은 잠금으로 상태를 읽으므로, 잡은 채로 내보내면 서로 기다리며 앱이 멈춘다.
        for notice in self.due_notices() {
            self.emit(notice);
        }
    }

    /// 지금 내보낼 알림을 고르고, 알렸다는 기록을 남긴다.
    fn due_notices(&self) -> Vec<Notice> {
        let mut out: Vec<Notice> = Vec::new();
        if !practice::working().unwrap_or_else(|| self.cfg.is_work_time(Local::now())) {
            return out;
        }
        let now = Utc::now();
        let snapshot = lock(&self.inner.snapshot).clone();
        let mut guard = lock(&self.inner.states);
        let states = &mut *guard;
        // 사용자가 알림을 잠시 껐으면 근무 시간 밖과 똑같이 쌓아 두기만 한다
        if states.saved.mute_until.is_some_and(|until| until > now) {
            return out;
        }

        let held = std::mem::take(&mut states.held);
        if held.len() > 3 {
            let titles: Vec<&str> = held.iter().take(3).map(|n| n.title.as_str()).collect();
            out.push(Notice { title: format!("내 PR 소식 {}건", held.len()), body: titles.join("\n"), url: None });
        } else {
            out.extend(held);
        }

        let mut fresh: Vec<&PullRequest> = Vec::new(); // 아직 한 번도 알리지 않은 요청
        let mut pending: Vec<&PullRequest> = Vec::new(); // 알림 대상 전체
        let mut timer_due = false;

        for pr in snapshot.prs.iter().filter(|p| p.needs_me) {
            if pr.author_is_bot && !self.cfg.notify_bots {
                continue;
            }
            let Some(st) = states.saved.prs.get(&pr.key()) else { continue };
            if st.snooze_until.is_some_and(|until| until > now) {
                continue;
            }
            pending.push(pr);
            match st.last_notified {
                None => fresh.push(pr),
                Some(last) => {
                    // 재요청도 새 요청과 같은 주기로 다시 알린다. 어느 쪽이 급한지는 앱이 알 수 없다.
                    if (now - last).num_minutes() >= self.cfg.remind_minutes {
                        timer_due = true;
                    }
                }
            }
        }

        // 새 요청은 그것만 바로, 주기가 돌아오면 대기 중인 것을 한 번에 묶어서 알린다
        let target = if !fresh.is_empty() {
            fresh
        } else if timer_due {
            pending
        } else {
            return out;
        };

        if let [pr] = target.as_slice() {
            let label = if pr.re_requested { "재리뷰 요청" } else { "리뷰 요청" };
            out.push(Notice {
                title: format!("{label} · {}", pr.key()),
                body: format!("{}\n{} · {}", pr.title, pr.author, pr.status),
                url: Some(pr.url.clone()),
            });
        } else {
            let mut lines: Vec<String> = target.iter().take(3).map(|p| format!("{} {}", p.key(), clip(&p.title, 40))).collect();
            if target.len() > 3 {
                lines.push(format!("외 {}건", target.len() - 3));
            }
            out.push(Notice { title: format!("내 리뷰를 기다리는 PR {}건", target.len()), body: lines.join("\n"), url: None });
        }

        for pr in &target {
            if let Some(st) = states.saved.prs.get_mut(&pr.key()) {
                st.last_notified = Some(now);
            }
        }
        save_state(&states.saved);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// 알림을 받는 쪽이 엔진의 상태를 다시 읽는 Sink. 실제 앱에서는 화면 스레드가 그렇게 한다.
    struct Reentrant {
        engine: Engine,
        seen: Mutex<usize>,
    }

    impl Sink for Reentrant {
        fn notify(&self, _notice: Notice) {
            let _ = self.engine.muted_until();
            *lock(&self.seen) += 1;
        }
        fn updated(&self) {}
    }

    /// 상태 잠금을 잡은 채로 알림을 내보내면, 알림을 받은 쪽이 상태를 읽으려는 순간 서로 기다리며 멈춘다.
    #[test]
    fn notices_go_out_after_the_state_lock_is_released() {
        let engine = Engine::new();
        lock(&engine.inner.states).held.push(Notice { title: "소식".into(), body: "내용".into(), url: None });
        let sink = Arc::new(Reentrant { engine: engine.clone(), seen: Mutex::new(0) });

        let mut worker = Worker::new(engine.inner.clone(), Some(sink.clone()));
        worker.cfg.work_days = (0..7).collect();
        worker.cfg.work_start = chrono::NaiveTime::MIN;
        worker.cfg.work_end = chrono::NaiveTime::from_hms_opt(23, 59, 59).expect("올바른 시각");

        let (done, wait) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            worker.remind();
            let _ = done.send(());
        });
        assert!(wait.recv_timeout(Duration::from_secs(5)).is_ok(), "알림을 내보내다가 멈췄다");
        assert_eq!(*lock(&sink.seen), 1);
    }
}
