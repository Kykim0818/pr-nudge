using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Net;
using System.Text;

namespace PrNudge
{
    class GitHubException : Exception
    {
        public GitHubException(string message) : base(message) { }
    }

    /// <summary>
    /// github.com API 클라이언트. 토큰은 gh CLI에서 받아 메모리에만 둔다.
    /// </summary>
    class GitHub
    {
        const string Api = "https://api.github.com";

        string token;
        DateTime? notificationsLastModified;

        public string Login;
        public HashSet<string> Teams = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        public int RateRemaining = -1;
        public int PollIntervalHint = 60;

        const string RepoQuery = @"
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
}";

        static string ReadToken()
        {
            ProcessStartInfo psi = new ProcessStartInfo("gh", "auth token --hostname github.com");
            psi.UseShellExecute = false;
            psi.RedirectStandardOutput = true;
            psi.RedirectStandardError = true;
            psi.CreateNoWindow = true;
            try
            {
                using (Process p = Process.Start(psi))
                {
                    string output = p.StandardOutput.ReadToEnd().Trim();
                    p.StandardError.ReadToEnd();
                    p.WaitForExit();
                    if (p.ExitCode != 0 || output.Length == 0)
                        throw new GitHubException("gh 로그인이 필요합니다. 터미널에서 'gh auth login'을 실행하세요.");
                    return output;
                }
            }
            catch (Win32Exception)
            {
                throw new GitHubException("gh CLI를 찾을 수 없습니다. https://cli.github.com 에서 설치하세요.");
            }
        }

        string Send(string method, string url, string body, DateTime? ifModifiedSince,
            out HttpStatusCode status, out WebHeaderCollection headers)
        {
            status = 0;
            headers = null;
            for (int attempt = 0; attempt < 2; attempt++)
            {
                if (token == null) token = ReadToken();

                HttpWebRequest req = (HttpWebRequest)WebRequest.Create(url);
                req.Method = method;
                req.UserAgent = "pr-nudge";
                req.Accept = "application/vnd.github+json";
                req.Headers["Authorization"] = "Bearer " + token;
                req.Timeout = 20000;
                req.ReadWriteTimeout = 20000;
                if (ifModifiedSince.HasValue) req.IfModifiedSince = ifModifiedSince.Value;
                if (body != null)
                {
                    byte[] bytes = Encoding.UTF8.GetBytes(body);
                    req.ContentType = "application/json";
                    using (Stream s = req.GetRequestStream()) s.Write(bytes, 0, bytes.Length);
                }

                HttpWebResponse resp;
                try { resp = (HttpWebResponse)req.GetResponse(); }
                catch (WebException ex)
                {
                    resp = ex.Response as HttpWebResponse;
                    if (resp == null) throw new GitHubException("네트워크 오류: " + ex.Message);
                }

                using (resp)
                {
                    status = resp.StatusCode;
                    headers = resp.Headers;
                    int remaining;
                    if (int.TryParse(resp.Headers["X-RateLimit-Remaining"], out remaining)) RateRemaining = remaining;

                    string text;
                    using (StreamReader r = new StreamReader(resp.GetResponseStream(), Encoding.UTF8)) text = r.ReadToEnd();

                    if (status == HttpStatusCode.Unauthorized && attempt == 0)
                    {
                        token = null;   // gh에서 토큰이 갱신됐을 수 있으니 한 번 다시 읽는다
                        continue;
                    }
                    return text;
                }
            }
            return null;
        }

        object GraphQL(string query, Dictionary<string, object> variables)
        {
            Dictionary<string, object> payload = new Dictionary<string, object>();
            payload["query"] = query;
            if (variables != null) payload["variables"] = variables;

            HttpStatusCode status;
            WebHeaderCollection headers;
            string text = Send("POST", Api + "/graphql", J.Write(payload), null, out status, out headers);
            if (status != HttpStatusCode.OK)
                throw new GitHubException("GitHub 응답 " + (int)status + ": " + Fmt.Clip(text, 200));

            object root = J.Parse(text);
            foreach (object err in J.Arr(root, "errors"))
                throw new GitHubException(J.Str(err, "message"));
            return J.Get(root, "data");
        }

        /// <summary>내 계정과 소속 팀을 읽는다. 팀 단위 리뷰 요청을 판별하는 데 쓴다.</summary>
        public void LoadIdentity()
        {
            Login = J.Str(GraphQL("query { viewer { login } }", null), "viewer", "login");
            if (string.IsNullOrEmpty(Login)) throw new GitHubException("계정 정보를 읽지 못했습니다.");

            Teams.Clear();
            for (int page = 1; page <= 5; page++)
            {
                HttpStatusCode status;
                WebHeaderCollection headers;
                string text = Send("GET", Api + "/user/teams?per_page=100&page=" + page, null, null, out status, out headers);
                if (status != HttpStatusCode.OK) break;   // 팀 조회 권한이 없어도 개인 요청은 동작한다
                int count = 0;
                foreach (object t in J.Arr(J.Parse(text)))
                {
                    count++;
                    Teams.Add(J.Str(t, "organization", "login") + "/" + J.Str(t, "slug"));
                }
                if (count < 100) break;
            }
        }

        /// <summary>
        /// 알림함에 변화가 있는지 조건부 요청으로 확인한다. 변화가 없으면(304) 호출 한도를 쓰지 않는다.
        /// </summary>
        public bool NotificationsChanged()
        {
            HttpStatusCode status;
            WebHeaderCollection headers;
            Send("GET", Api + "/notifications?per_page=1", null, notificationsLastModified, out status, out headers);

            int hint;
            if (headers != null && int.TryParse(headers["X-Poll-Interval"], out hint) && hint > 0) PollIntervalHint = hint;

            if (status == HttpStatusCode.NotModified) return false;
            if (status != HttpStatusCode.OK) return false;

            DateTime modified;
            if (headers != null && DateTime.TryParse(headers["Last-Modified"], out modified))
                notificationsLastModified = modified;
            return true;
        }

        static void ReadReviewer(object node, out string name, out bool isTeam)
        {
            name = null;
            isTeam = false;
            if (node == null) return;
            if (J.Str(node, "__typename") == "Team")
            {
                isTeam = true;
                name = J.Str(node, "organization", "login") + "/" + J.Str(node, "slug");
            }
            else name = J.Str(node, "login");
        }

        public List<PullRequest> FetchRepo(RepoRef repo, out bool truncated)
        {
            Dictionary<string, object> vars = new Dictionary<string, object>();
            vars["owner"] = repo.Owner;
            vars["name"] = repo.Name;
            object data = GraphQL(RepoQuery, vars);

            object prs = J.Get(data, "repository", "pullRequests");
            if (prs == null) throw new GitHubException("저장소를 찾을 수 없거나 접근 권한이 없습니다.");
            truncated = J.Bool(prs, "pageInfo", "hasNextPage");

            List<PullRequest> result = new List<PullRequest>();
            foreach (object n in J.Arr(prs, "nodes"))
            {
                PullRequest pr = new PullRequest();
                pr.Repo = repo.Full;
                pr.Number = J.Int(n, 0, "number");
                pr.Title = J.Str(n, "title");
                pr.Url = J.Str(n, "url");
                pr.Author = J.Str(n, "author", "login") ?? "(삭제된 계정)";
                pr.AuthorIsBot = J.Str(n, "author", "__typename") == "Bot";
                pr.IsDraft = J.Bool(n, "isDraft");
                pr.CreatedAt = J.Date(n, "createdAt") ?? DateTime.UtcNow;
                pr.UpdatedAt = J.Date(n, "updatedAt") ?? pr.CreatedAt;
                pr.Mergeable = J.Str(n, "mergeable");
                pr.ReviewDecision = J.Str(n, "reviewDecision");

                foreach (object c in J.Arr(n, "commits", "nodes"))
                    pr.CiState = J.Str(c, "commit", "statusCheckRollup", "state");

                // 리뷰어별로 가장 최근 요청 시각
                Dictionary<string, DateTime> requestedAt = new Dictionary<string, DateTime>(StringComparer.OrdinalIgnoreCase);
                foreach (object ev in J.Arr(n, "timelineItems", "nodes"))
                {
                    string name; bool isTeam;
                    ReadReviewer(J.Get(ev, "requestedReviewer"), out name, out isTeam);
                    DateTime? at = J.Date(ev, "createdAt");
                    if (name != null && at.HasValue) requestedAt[name] = at.Value;
                }

                foreach (object rr in J.Arr(n, "reviewRequests", "nodes"))
                {
                    string name; bool isTeam;
                    ReadReviewer(J.Get(rr, "requestedReviewer"), out name, out isTeam);
                    if (name == null) continue;
                    // GitHub가 같은 리뷰어를 두 번 돌려주는 경우가 있다(직접 지정 + CODEOWNERS 등)
                    if (pr.Pending.Exists(delegate(PendingReviewer x) { return string.Equals(x.Name, name, StringComparison.OrdinalIgnoreCase); })) continue;
                    PendingReviewer p = new PendingReviewer { Name = name, IsTeam = isTeam };
                    DateTime at;
                    if (requestedAt.TryGetValue(name, out at)) p.Since = at;
                    pr.Pending.Add(p);
                }

                foreach (object rv in J.Arr(n, "reviews", "nodes"))
                {
                    string author = J.Str(rv, "author", "login");
                    string state = J.Str(rv, "state");
                    DateTime? at = J.Date(rv, "submittedAt");
                    if (author == null || !at.HasValue || state == "PENDING") continue;
                    if (string.Equals(author, pr.Author, StringComparison.OrdinalIgnoreCase)) continue;
                    pr.Reviews.Add(new Review { Author = author, State = state, SubmittedAt = at.Value });
                }
                pr.Reviews.Sort(delegate(Review a, Review b) { return a.SubmittedAt.CompareTo(b.SubmittedAt); });

                result.Add(pr);
            }
            return result;
        }
    }
}
