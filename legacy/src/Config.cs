using System;
using System.Collections.Generic;
using System.IO;
using System.Text;

namespace PrNudge
{
    class RepoRef
    {
        public string Owner;
        public string Name;
        public string Full { get { return Owner + "/" + Name; } }

        /// <summary>"owner/name" 또는 https://github.com/owner/name(.git) 형태를 받는다.</summary>
        public static RepoRef Parse(string text)
        {
            if (string.IsNullOrWhiteSpace(text)) return null;
            string s = text.Trim();
            int idx = s.IndexOf("github.com", StringComparison.OrdinalIgnoreCase);
            if (idx >= 0) s = s.Substring(idx + "github.com".Length);
            s = s.Trim('/', ':');
            if (s.EndsWith(".git", StringComparison.OrdinalIgnoreCase)) s = s.Substring(0, s.Length - 4);
            string[] parts = s.Split(new[] { '/' }, StringSplitOptions.RemoveEmptyEntries);
            if (parts.Length < 2) return null;
            return new RepoRef { Owner = parts[0], Name = parts[1] };
        }
    }

    class Config
    {
        public List<RepoRef> Repos = new List<RepoRef>();
        public List<string> BadRepos = new List<string>();
        public int PollSeconds = 60;
        public int RefreshMinutes = 5;
        public int RemindMinutes = 120;
        public int ReRequestRemindMinutes = 60;
        public HashSet<int> WorkDays = new HashSet<int> { 1, 2, 3, 4, 5 };
        public TimeSpan WorkStart = new TimeSpan(9, 0, 0);
        public TimeSpan WorkEnd = new TimeSpan(18, 0, 0);
        public int StaleDays = 5;
        public int DraftStaleDays = 10;
        public bool NotifyBots = false;

        public static string BaseDir { get { return AppDomain.CurrentDomain.BaseDirectory; } }
        public static string FilePath { get { return Path.Combine(BaseDir, "config.json"); } }
        public static string StatePath { get { return Path.Combine(BaseDir, "state.json"); } }

        const string Template =
@"{
  ""repos"": [
  ],
  ""pollSeconds"": 60,
  ""refreshMinutes"": 5,
  ""remindMinutes"": 120,
  ""reRequestRemindMinutes"": 60,
  ""workDays"": [1, 2, 3, 4, 5],
  ""workStart"": ""09:00"",
  ""workEnd"": ""18:00"",
  ""staleDays"": 5,
  ""draftStaleDays"": 10,
  ""notifyBots"": false
}
";

        /// <summary>설정 파일이 없으면 빈 템플릿을 만든다. 만들었으면 true.</summary>
        public static bool EnsureFile()
        {
            if (File.Exists(FilePath)) return false;
            File.WriteAllText(FilePath, Template, new UTF8Encoding(false));
            return true;
        }

        public static Config Load()
        {
            Config c = new Config();
            object root = J.Parse(File.ReadAllText(FilePath, Encoding.UTF8));

            foreach (object r in J.Arr(root, "repos"))
            {
                string text = Convert.ToString(r);
                RepoRef rr = RepoRef.Parse(text);
                if (rr == null) c.BadRepos.Add(text);
                else if (!c.Repos.Exists(delegate(RepoRef x) { return string.Equals(x.Full, rr.Full, StringComparison.OrdinalIgnoreCase); }))
                    c.Repos.Add(rr);
            }

            c.PollSeconds = Math.Max(60, J.Int(root, c.PollSeconds, "pollSeconds"));
            c.RefreshMinutes = Math.Max(1, J.Int(root, c.RefreshMinutes, "refreshMinutes"));
            c.RemindMinutes = Math.Max(5, J.Int(root, c.RemindMinutes, "remindMinutes"));
            c.ReRequestRemindMinutes = Math.Max(5, J.Int(root, c.ReRequestRemindMinutes, "reRequestRemindMinutes"));
            c.StaleDays = Math.Max(1, J.Int(root, c.StaleDays, "staleDays"));
            c.DraftStaleDays = Math.Max(1, J.Int(root, c.DraftStaleDays, "draftStaleDays"));
            c.NotifyBots = J.Bool(root, "notifyBots");

            if (J.Get(root, "workDays") != null)
            {
                c.WorkDays.Clear();
                foreach (object d in J.Arr(root, "workDays"))
                {
                    try { c.WorkDays.Add(Convert.ToInt32(d) % 7); }
                    catch (Exception) { }
                }
            }

            TimeSpan t;
            if (TimeSpan.TryParse(J.Str(root, "workStart"), out t)) c.WorkStart = t;
            if (TimeSpan.TryParse(J.Str(root, "workEnd"), out t)) c.WorkEnd = t;
            return c;
        }

        public bool IsWorkTime(DateTime local)
        {
            if (!WorkDays.Contains((int)local.DayOfWeek)) return false;
            TimeSpan now = local.TimeOfDay;
            return now >= WorkStart && now < WorkEnd;
        }
    }
}
