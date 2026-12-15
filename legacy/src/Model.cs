using System;
using System.Collections.Generic;

namespace PrNudge
{
    /// <summary>지금 이 PR의 공이 누구에게 있는가.</summary>
    enum Turn
    {
        NeedsMyReview,
        WaitingReviewer,
        AuthorAction,
        ReadyToMerge,
        Draft
    }

    class PendingReviewer
    {
        public string Name;       // 사용자 login 또는 "org/team-slug"
        public bool IsTeam;
        public DateTime? Since;   // 마지막으로 리뷰를 요청받은 시각(UTC)
    }

    class Review
    {
        public string Author;
        public string State;      // APPROVED, CHANGES_REQUESTED, COMMENTED, DISMISSED
        public DateTime SubmittedAt;
    }

    class PullRequest
    {
        public string Repo;
        public int Number;
        public string Title;
        public string Url;
        public string Author;
        public bool AuthorIsBot;
        public bool IsDraft;
        public DateTime CreatedAt;
        public DateTime UpdatedAt;
        public string Mergeable;       // MERGEABLE, CONFLICTING, UNKNOWN
        public string CiState;         // SUCCESS, FAILURE, ERROR, PENDING, EXPECTED, null
        public string ReviewDecision;  // APPROVED, CHANGES_REQUESTED, REVIEW_REQUIRED, null
        public List<PendingReviewer> Pending = new List<PendingReviewer>();
        public List<Review> Reviews = new List<Review>();   // 작성자 본인 것 제외, 시간순

        // Classifier가 채우는 값
        public Turn Turn;
        public bool Mine;
        public bool NeedsMe;
        public bool ReRequested;
        public bool ViaTeamOnly;
        public DateTime? MyRequestSince;
        public bool Stale;
        public string Status;

        public string Key { get { return Repo + "#" + Number; } }
    }

    static class Classifier
    {
        static bool Same(string a, string b)
        {
            return string.Equals(a, b, StringComparison.OrdinalIgnoreCase);
        }

        /// <summary>리뷰어별 최종 의견. 승인/변경 요청/기각이 있으면 그것을, 없으면 마지막 코멘트를 쓴다.</summary>
        public static Dictionary<string, Review> LatestOpinions(PullRequest pr)
        {
            Dictionary<string, Review> latest = new Dictionary<string, Review>(StringComparer.OrdinalIgnoreCase);
            foreach (Review r in pr.Reviews)
            {
                bool opinionated = r.State != "COMMENTED";
                Review prev;
                if (latest.TryGetValue(r.Author, out prev) && prev.State != "COMMENTED" && !opinionated) continue;
                latest[r.Author] = r;
            }
            return latest;
        }

        static string EffectiveDecision(PullRequest pr)
        {
            if (!string.IsNullOrEmpty(pr.ReviewDecision) && pr.ReviewDecision != "REVIEW_REQUIRED") return pr.ReviewDecision;
            bool approved = false;
            foreach (Review r in LatestOpinions(pr).Values)
            {
                if (r.State == "CHANGES_REQUESTED") return "CHANGES_REQUESTED";
                if (r.State == "APPROVED") approved = true;
            }
            // 보호 규칙이 승인을 더 요구하는 중이면 자체 계산한 승인으로 덮어쓰지 않는다.
            if (pr.ReviewDecision == "REVIEW_REQUIRED") return "REVIEW_REQUIRED";
            return approved ? "APPROVED" : null;
        }

        public static void Classify(PullRequest pr, string me, HashSet<string> myTeams, Config cfg, DateTime nowUtc)
        {
            pr.Mine = Same(pr.Author, me);

            PendingReviewer direct = null;
            PendingReviewer viaTeam = null;
            foreach (PendingReviewer p in pr.Pending)
            {
                if (!p.IsTeam && Same(p.Name, me)) direct = p;
                else if (p.IsTeam && myTeams.Contains(p.Name)) viaTeam = p;
            }

            bool requested = !pr.Mine && (direct != null || viaTeam != null);
            pr.NeedsMe = requested && !pr.IsDraft;
            pr.ViaTeamOnly = requested && direct == null;
            pr.MyRequestSince = direct != null ? direct.Since : (viaTeam != null ? viaTeam.Since : null);
            pr.ReRequested = direct != null && pr.Reviews.Exists(delegate(Review r) { return Same(r.Author, me); });

            List<string> problems = new List<string>();
            if (pr.CiState == "FAILURE" || pr.CiState == "ERROR") problems.Add("CI 실패");
            if (pr.Mergeable == "CONFLICTING") problems.Add("충돌");

            string decision = EffectiveDecision(pr);
            string status;

            if (pr.IsDraft)
            {
                pr.Turn = Turn.Draft;
                status = "Draft " + Fmt.Age(nowUtc - pr.CreatedAt) + "째";
            }
            else if (pr.NeedsMe)
            {
                pr.Turn = Turn.NeedsMyReview;
                string wait = pr.MyRequestSince.HasValue ? " " + Fmt.Age(nowUtc - pr.MyRequestSince.Value) + "째" : "";
                status = (pr.ReRequested ? "재리뷰 요청" : (pr.ViaTeamOnly ? "팀 리뷰 요청" : "리뷰 요청")) + wait;
            }
            else if (problems.Count > 0)
            {
                pr.Turn = Turn.AuthorAction;
                status = "작성자 조치 필요";
            }
            else if (pr.Pending.Count > 0)
            {
                pr.Turn = Turn.WaitingReviewer;
                List<string> names = new List<string>();
                DateTime? oldest = null;
                foreach (PendingReviewer p in pr.Pending)
                {
                    names.Add(p.Name);
                    if (p.Since.HasValue && (!oldest.HasValue || p.Since.Value < oldest.Value)) oldest = p.Since;
                }
                status = string.Join(", ", names.ToArray()) + " 리뷰 대기"
                    + (oldest.HasValue ? " " + Fmt.Age(nowUtc - oldest.Value) + "째" : "");
            }
            else if (decision == "CHANGES_REQUESTED")
            {
                pr.Turn = Turn.AuthorAction;
                status = "변경 요청 받음";
            }
            else if (decision == "APPROVED")
            {
                pr.Turn = Turn.ReadyToMerge;
                status = "승인됨 · 머지 가능";
            }
            else
            {
                pr.Turn = Turn.AuthorAction;
                status = pr.Reviews.Count == 0 ? "리뷰어 미지정" : "승인 부족 · 리뷰어 재요청 필요";
            }

            if (problems.Count > 0) status += " · " + string.Join(", ", problems.ToArray());
            if (pr.CiState == "PENDING" || pr.CiState == "EXPECTED") status += " · CI 진행 중";

            int limit = pr.IsDraft ? cfg.DraftStaleDays : cfg.StaleDays;
            pr.Stale = (nowUtc - pr.UpdatedAt).TotalDays >= limit;
            if (pr.Stale) status += " · " + Fmt.Age(nowUtc - pr.UpdatedAt) + " 방치";

            pr.Status = status;
        }
    }

    static class Fmt
    {
        public static string Age(TimeSpan t)
        {
            if (t.TotalMinutes < 1) return "방금";
            if (t.TotalMinutes < 60) return (int)t.TotalMinutes + "분";
            if (t.TotalHours < 48) return (int)t.TotalHours + "시간";
            return (int)t.TotalDays + "일";
        }

        public static string ReviewState(string state)
        {
            switch (state)
            {
                case "APPROVED": return "승인";
                case "CHANGES_REQUESTED": return "변경 요청";
                case "COMMENTED": return "코멘트";
                case "DISMISSED": return "리뷰 기각";
                default: return state;
            }
        }

        public static string Clip(string s, int max)
        {
            if (s == null) return "";
            return s.Length <= max ? s : s.Substring(0, max - 1) + "…";
        }
    }
}
