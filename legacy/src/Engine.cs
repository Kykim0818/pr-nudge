using System;
using System.Collections.Generic;
using System.IO;
using System.Text;
using System.Threading;

namespace PrNudge
{
    class Notice
    {
        public string Title;
        public string Text;
        public string Url;     // null이면 클릭 시 대시보드를 연다
    }

    class Snapshot
    {
        public List<PullRequest> Prs = new List<PullRequest>();
        public List<string> Errors = new List<string>();
        public DateTime? UpdatedLocal;
        public int RateRemaining = -1;
        public string Login;
        public int RepoCount;

        public int NeedsMeCount
        {
            get
            {
                int n = 0;
                foreach (PullRequest p in Prs) if (p.NeedsMe) n++;
                return n;
            }
        }
    }

    class PrState
    {
        public DateTime? LastNotified;
        public DateTime? SnoozeUntil;
        public DateTime? RequestSince;
        public DateTime? LastReviewSeen;
        public bool WasReady;
    }

    /// <summary>
    /// 백그라운드에서 GitHub를 조회하고, 상태 변화를 알림으로 바꾼다.
    /// 대기는 OS 타이머(WaitOne)로 하므로 쉬는 동안 CPU를 쓰지 않는다.
    /// </summary>
    class Engine
    {
        public event Action<Notice> Notify;
        public event Action Updated;
        public volatile Snapshot Current = new Snapshot();

        readonly GitHub gh = new GitHub();
        readonly AutoResetEvent wake = new AutoResetEvent(false);
        readonly object stateLock = new object();
        readonly Dictionary<string, PrState> states = new Dictionary<string, PrState>(StringComparer.OrdinalIgnoreCase);
        readonly HashSet<string> knownRepos = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        readonly List<Notice> held = new List<Notice>();

        Config cfg = new Config();
        DateTime cfgStamp = DateTime.MinValue;
        DateTime lastRefreshUtc = DateTime.MinValue;
        Thread thread;
        volatile bool stop;
        volatile bool forceRefresh;

        public void Start()
        {
            LoadState();
            thread = new Thread(Loop);
            thread.IsBackground = true;
            thread.Name = "pr-nudge-engine";
            thread.Start();
        }

        public void Stop()
        {
            stop = true;
            wake.Set();
        }

        public void RefreshNow()
        {
            forceRefresh = true;
            wake.Set();
        }

        public void Snooze(string key)
        {
            lock (stateLock)
            {
                PrState st;
                if (!states.TryGetValue(key, out st)) { st = new PrState(); states[key] = st; }
                st.SnoozeUntil = DateTime.Today.AddDays(1).ToUniversalTime();
                SaveState();
            }
        }

        public bool IsSnoozed(string key)
        {
            lock (stateLock)
            {
                PrState st;
                return states.TryGetValue(key, out st) && st.SnoozeUntil.HasValue && st.SnoozeUntil.Value > DateTime.UtcNow;
            }
        }

        /// <summary>알림·상태 저장 없이 한 번만 조회한다(--once).</summary>
        public Snapshot RunOnce()
        {
            cfg = Config.Load();
            gh.LoadIdentity();
            Refresh(false);
            return Current;
        }

        void Loop()
        {
            bool first = true;
            while (!stop)
            {
                int waitSeconds = 60;
                try
                {
                    ReloadConfigIfChanged();
                    if (gh.Login == null) gh.LoadIdentity();

                    bool changed = gh.NotificationsChanged();
                    int refreshMinutes = cfg.RefreshMinutes;
                    if (gh.RateRemaining >= 0 && gh.RateRemaining < 500) refreshMinutes *= 4;   // 한도가 얼마 안 남으면 느리게

                    if (first || changed || forceRefresh || (DateTime.UtcNow - lastRefreshUtc).TotalMinutes >= refreshMinutes)
                    {
                        forceRefresh = false;
                        Refresh(true);
                    }
                    Remind();
                    first = false;
                    waitSeconds = Math.Max(cfg.PollSeconds, gh.PollIntervalHint);
                }
                catch (Exception ex)
                {
                    Snapshot prev = Current;
                    Snapshot s = new Snapshot();
                    s.Prs = prev.Prs;
                    s.UpdatedLocal = prev.UpdatedLocal;
                    s.RateRemaining = gh.RateRemaining;
                    s.Login = gh.Login;
                    s.RepoCount = cfg.Repos.Count;
                    s.Errors.Add(ex.Message);
                    Current = s;
                    Raise(Updated);
                }
                wake.WaitOne(waitSeconds * 1000);
            }
        }

        void Raise(Action handler)
        {
            if (handler != null) handler();
        }

        void ReloadConfigIfChanged()
        {
            DateTime stamp = File.GetLastWriteTimeUtc(Config.FilePath);
            if (stamp == cfgStamp) return;
            cfg = Config.Load();
            cfgStamp = stamp;
            forceRefresh = true;
        }

        void Refresh(bool track)
        {
            Snapshot prev = Current;
            Snapshot snap = new Snapshot();
            HashSet<string> fetched = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            DateTime now = DateTime.UtcNow;

            if (cfg.Repos.Count == 0)
                snap.Errors.Add("감시할 저장소가 없습니다. 트레이 메뉴의 '설정 파일 열기'에서 repos에 주소를 추가하세요.");
            foreach (string bad in cfg.BadRepos)
                snap.Errors.Add("저장소 주소를 해석하지 못했습니다: " + bad);

            foreach (RepoRef repo in cfg.Repos)
            {
                try
                {
                    bool truncated;
                    List<PullRequest> prs = gh.FetchRepo(repo, out truncated);
                    foreach (PullRequest pr in prs) Classifier.Classify(pr, gh.Login, gh.Teams, cfg, now);
                    snap.Prs.AddRange(prs);
                    fetched.Add(repo.Full);
                    if (truncated) snap.Errors.Add(repo.Full + ": 열린 PR이 100건을 넘어 최근 갱신된 100건만 표시합니다.");
                }
                catch (GitHubException ex)
                {
                    snap.Errors.Add(repo.Full + ": " + ex.Message);
                    foreach (PullRequest old in prev.Prs)   // 실패한 저장소는 직전 결과를 유지한다
                        if (string.Equals(old.Repo, repo.Full, StringComparison.OrdinalIgnoreCase)) snap.Prs.Add(old);
                }
            }

            snap.UpdatedLocal = DateTime.Now;
            snap.RateRemaining = gh.RateRemaining;
            snap.Login = gh.Login;
            snap.RepoCount = cfg.Repos.Count;

            if (track) Diff(snap.Prs, fetched, now);
            lastRefreshUtc = now;
            Current = snap;
            Raise(Updated);
        }

        /// <summary>직전 상태와 비교해 "내 PR에 리뷰 도착", "머지 가능" 알림을 만들고 리마인드 타이머를 관리한다.</summary>
        void Diff(List<PullRequest> prs, HashSet<string> fetched, DateTime now)
        {
            lock (stateLock)
            {
                HashSet<string> alive = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
                foreach (PullRequest pr in prs)
                {
                    if (!fetched.Contains(pr.Repo)) { alive.Add(pr.Key); continue; }
                    alive.Add(pr.Key);

                    // 처음 보는 저장소는 기존 리뷰를 "새 소식"으로 알리지 않는다
                    bool silent = !knownRepos.Contains(pr.Repo);
                    PrState st;
                    if (!states.TryGetValue(pr.Key, out st)) { st = new PrState(); states[pr.Key] = st; }

                    if (pr.Mine)
                    {
                        DateTime seen = st.LastReviewSeen ?? DateTime.MinValue;
                        Dictionary<string, string> fresh = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
                        DateTime max = seen;
                        foreach (Review r in pr.Reviews)
                        {
                            if (r.SubmittedAt <= seen) continue;
                            fresh[r.Author] = Fmt.ReviewState(r.State);
                            if (r.SubmittedAt > max) max = r.SubmittedAt;
                        }
                        if (max > seen) st.LastReviewSeen = max;

                        bool ready = pr.Turn == Turn.ReadyToMerge;
                        bool becameReady = ready && !st.WasReady;
                        st.WasReady = ready;

                        if (!silent && fresh.Count > 0)
                        {
                            List<string> parts = new List<string>();
                            foreach (KeyValuePair<string, string> kv in fresh) parts.Add(kv.Key + " " + kv.Value);
                            held.Add(new Notice
                            {
                                Title = "리뷰 도착 · " + pr.Key,
                                Text = string.Join(", ", parts.ToArray()) + (becameReady ? " → 머지 가능" : "") + "\n" + pr.Title,
                                Url = pr.Url
                            });
                        }
                        else if (!silent && becameReady)
                        {
                            held.Add(new Notice { Title = "머지 가능 · " + pr.Key, Text = pr.Title, Url = pr.Url });
                        }
                    }

                    if (pr.NeedsMe)
                    {
                        bool newer = pr.MyRequestSince.HasValue && st.RequestSince.HasValue && pr.MyRequestSince.Value > st.RequestSince.Value;
                        if (!st.RequestSince.HasValue || newer)
                        {
                            st.RequestSince = pr.MyRequestSince ?? now;
                            st.LastNotified = null;    // 새 요청·재요청은 즉시 알린다
                            st.SnoozeUntil = null;
                        }
                    }
                    else
                    {
                        st.RequestSince = null;
                        st.LastNotified = null;
                        st.SnoozeUntil = null;
                    }
                }

                List<string> dead = new List<string>();
                foreach (string key in states.Keys)
                {
                    string repo = key.Substring(0, key.LastIndexOf('#'));
                    if (fetched.Contains(repo) && !alive.Contains(key)) dead.Add(key);
                }
                foreach (string key in dead) states.Remove(key);

                knownRepos.UnionWith(fetched);
                SaveState();
            }
        }

        void Emit(Notice n)
        {
            Action<Notice> handler = Notify;
            if (handler != null) handler(n);
        }

        /// <summary>근무 시간에만 알린다. 그 외 시간에 생긴 소식은 held에 쌓였다가 다음 근무 시간에 나간다.</summary>
        void Remind()
        {
            if (!cfg.IsWorkTime(DateTime.Now)) return;
            DateTime now = DateTime.UtcNow;

            lock (stateLock)
            {
                if (held.Count > 3)
                {
                    StringBuilder sb = new StringBuilder();
                    for (int i = 0; i < 3; i++) sb.AppendLine(held[i].Title);
                    Emit(new Notice { Title = "내 PR 소식 " + held.Count + "건", Text = sb.ToString().TrimEnd() });
                }
                else foreach (Notice n in held) Emit(n);
                held.Clear();

                List<PullRequest> fresh = new List<PullRequest>();     // 아직 한 번도 알리지 않은 요청
                List<PullRequest> pending = new List<PullRequest>();   // 알림 대상 전체
                bool timerDue = false;

                foreach (PullRequest pr in Current.Prs)
                {
                    if (!pr.NeedsMe) continue;
                    if (pr.AuthorIsBot && !cfg.NotifyBots) continue;
                    PrState st;
                    if (!states.TryGetValue(pr.Key, out st)) continue;
                    if (st.SnoozeUntil.HasValue && st.SnoozeUntil.Value > now) continue;

                    pending.Add(pr);
                    if (!st.LastNotified.HasValue) fresh.Add(pr);
                    else
                    {
                        int minutes = pr.ReRequested ? cfg.ReRequestRemindMinutes : cfg.RemindMinutes;
                        if ((now - st.LastNotified.Value).TotalMinutes >= minutes) timerDue = true;
                    }
                }

                // 새 요청은 그것만 바로, 주기가 돌아오면 대기 중인 것을 한 번에 묶어서 알린다
                List<PullRequest> target = fresh.Count > 0 ? fresh : (timerDue ? pending : null);
                if (target == null || target.Count == 0) return;

                if (target.Count == 1)
                {
                    PullRequest pr = target[0];
                    Emit(new Notice
                    {
                        Title = (pr.ReRequested ? "재리뷰 요청 · " : "리뷰 요청 · ") + pr.Key,
                        Text = pr.Title + "\n" + pr.Author + " · " + pr.Status,
                        Url = pr.Url
                    });
                }
                else
                {
                    StringBuilder sb = new StringBuilder();
                    for (int i = 0; i < target.Count && i < 3; i++)
                        sb.AppendLine(target[i].Key + " " + Fmt.Clip(target[i].Title, 40));
                    if (target.Count > 3) sb.AppendLine("외 " + (target.Count - 3) + "건");
                    Emit(new Notice { Title = "내 리뷰를 기다리는 PR " + target.Count + "건", Text = sb.ToString().TrimEnd() });
                }

                foreach (PullRequest pr in target) states[pr.Key].LastNotified = now;
                SaveState();
            }
        }

        void LoadState()
        {
            try
            {
                if (!File.Exists(Config.StatePath)) return;
                object root = J.Parse(File.ReadAllText(Config.StatePath, Encoding.UTF8));
                foreach (object r in J.Arr(root, "repos")) knownRepos.Add(Convert.ToString(r));
                Dictionary<string, object> prs = J.Get(root, "prs") as Dictionary<string, object>;
                if (prs == null) return;
                foreach (KeyValuePair<string, object> kv in prs)
                {
                    PrState st = new PrState();
                    st.LastNotified = J.Date(kv.Value, "lastNotified");
                    st.SnoozeUntil = J.Date(kv.Value, "snoozeUntil");
                    st.RequestSince = J.Date(kv.Value, "requestSince");
                    st.LastReviewSeen = J.Date(kv.Value, "lastReviewSeen");
                    st.WasReady = J.Bool(kv.Value, "wasReady");
                    states[kv.Key] = st;
                }
            }
            catch (Exception)
            {
                // 상태 파일이 깨졌으면 처음부터 다시 쌓는다
                states.Clear();
                knownRepos.Clear();
            }
        }

        void SaveState()
        {
            Dictionary<string, object> prs = new Dictionary<string, object>();
            foreach (KeyValuePair<string, PrState> kv in states)
            {
                Dictionary<string, object> d = new Dictionary<string, object>();
                d["lastNotified"] = J.Iso(kv.Value.LastNotified);
                d["snoozeUntil"] = J.Iso(kv.Value.SnoozeUntil);
                d["requestSince"] = J.Iso(kv.Value.RequestSince);
                d["lastReviewSeen"] = J.Iso(kv.Value.LastReviewSeen);
                d["wasReady"] = kv.Value.WasReady;
                prs[kv.Key] = d;
            }
            Dictionary<string, object> root = new Dictionary<string, object>();
            root["repos"] = new List<string>(knownRepos);
            root["prs"] = prs;
            try { File.WriteAllText(Config.StatePath, J.Write(root), new UTF8Encoding(false)); }
            catch (IOException) { }
        }
    }
}
