using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Windows.Forms;

namespace PrNudge
{
    /// <summary>관심 저장소의 열린 PR을 "누구 차례인지" 기준으로 묶어 보여주는 창.</summary>
    class DashboardForm : Form
    {
        readonly Engine engine;
        readonly ListView list = new ListView();
        readonly Label header = new Label();
        readonly Label footer = new Label();
        readonly Button refresh = new Button();
        readonly CheckBox onlyMine = new CheckBox();
        readonly ContextMenuStrip rowMenu = new ContextMenuStrip();
        readonly Font boldFont;

        static readonly string[] GroupTitles =
        {
            "내 리뷰가 필요함",
            "내 PR",
            "리뷰어를 기다리는 중",
            "작성자가 조치할 차례",
            "머지 가능",
            "Draft"
        };

        public DashboardForm(Engine engine)
        {
            this.engine = engine;
            Text = "pr-nudge";
            Font = SystemFonts.MessageBoxFont;
            boldFont = new Font(Font, FontStyle.Bold);
            StartPosition = FormStartPosition.CenterScreen;
            ClientSize = new Size(1080, 620);
            MinimumSize = new Size(640, 320);
            ShowInTaskbar = true;
            AutoScaleMode = AutoScaleMode.Dpi;

            Panel top = new Panel { Dock = DockStyle.Top, Height = 40, Padding = new Padding(8, 8, 8, 4) };
            refresh.Text = "새로고침";
            refresh.Dock = DockStyle.Right;
            refresh.Width = 90;
            refresh.Click += delegate { header.Text = "갱신 중…"; engine.RefreshNow(); };
            onlyMine.Text = "나와 관련된 것만";
            onlyMine.Dock = DockStyle.Right;
            onlyMine.Width = 140;
            onlyMine.CheckedChanged += delegate { Render(); };
            header.Dock = DockStyle.Fill;
            header.TextAlign = ContentAlignment.MiddleLeft;
            header.AutoEllipsis = true;
            top.Controls.Add(header);
            top.Controls.Add(onlyMine);
            top.Controls.Add(refresh);

            footer.Dock = DockStyle.Bottom;
            footer.Height = 44;
            footer.Padding = new Padding(8, 4, 8, 4);
            footer.AutoEllipsis = true;

            list.Dock = DockStyle.Fill;
            list.View = View.Details;
            list.FullRowSelect = true;
            list.HideSelection = false;
            list.MultiSelect = false;
            list.ShowGroups = true;
            list.ShowItemToolTips = true;
            list.BorderStyle = BorderStyle.None;
            list.Columns.Add("저장소", 170);
            list.Columns.Add("#", 55);
            list.Columns.Add("제목", 380);
            list.Columns.Add("작성자", 110);
            list.Columns.Add("상태", 270);
            list.Columns.Add("갱신", 70);
            foreach (string title in GroupTitles) list.Groups.Add(new ListViewGroup(title));
            list.ItemActivate += delegate { OpenSelected(); };
            list.ContextMenuStrip = rowMenu;

            rowMenu.Items.Add("브라우저에서 열기", null, delegate { OpenSelected(); });
            rowMenu.Items.Add("오늘은 그만 알림", null, delegate { SnoozeSelected(); });
            rowMenu.Items.Add("링크 복사", null, delegate { CopySelected(); });
            rowMenu.Opening += delegate(object s, System.ComponentModel.CancelEventArgs e)
            {
                PullRequest pr = Selected();
                if (pr == null) { e.Cancel = true; return; }
                rowMenu.Items[1].Enabled = pr.NeedsMe && !engine.IsSnoozed(pr.Key);
            };

            Controls.Add(list);
            Controls.Add(footer);
            Controls.Add(top);

            FormClosing += delegate(object s, FormClosingEventArgs e)
            {
                if (e.CloseReason != CloseReason.UserClosing) return;
                e.Cancel = true;   // 닫기는 숨김. 종료는 트레이 메뉴에서 한다.
                Hide();
                list.Items.Clear();
            };
            VisibleChanged += delegate { if (Visible) Render(); };
        }

        PullRequest Selected()
        {
            return list.SelectedItems.Count == 0 ? null : list.SelectedItems[0].Tag as PullRequest;
        }

        public static void Open(string url)
        {
            if (string.IsNullOrEmpty(url) || !url.StartsWith("https://", StringComparison.OrdinalIgnoreCase)) return;
            try { Process.Start(new ProcessStartInfo(url) { UseShellExecute = true }); }
            catch (Exception) { }
        }

        void OpenSelected()
        {
            PullRequest pr = Selected();
            if (pr != null) Open(pr.Url);
        }

        void SnoozeSelected()
        {
            PullRequest pr = Selected();
            if (pr == null) return;
            engine.Snooze(pr.Key);
            Render();
        }

        void CopySelected()
        {
            PullRequest pr = Selected();
            if (pr != null) Clipboard.SetText(pr.Url);
        }

        static int GroupIndex(PullRequest pr)
        {
            if (pr.Turn == Turn.NeedsMyReview) return 0;
            if (pr.Mine) return 1;
            switch (pr.Turn)
            {
                case Turn.WaitingReviewer: return 2;
                case Turn.AuthorAction: return 3;
                case Turn.ReadyToMerge: return 4;
                default: return 5;
            }
        }

        static bool InvolvesMe(PullRequest pr, string me)
        {
            if (pr.Mine || pr.NeedsMe) return true;
            foreach (Review r in pr.Reviews)
                if (string.Equals(r.Author, me, StringComparison.OrdinalIgnoreCase)) return true;
            return false;
        }

        /// <summary>창이 보일 때만 그린다. 숨겨져 있으면 아무 것도 하지 않는다.</summary>
        public void Render()
        {
            if (!Visible) return;
            Snapshot snap = engine.Current;
            DateTime now = DateTime.UtcNow;

            List<PullRequest> prs = new List<PullRequest>(snap.Prs);
            if (onlyMine.Checked) prs.RemoveAll(delegate(PullRequest p) { return !InvolvesMe(p, snap.Login); });
            prs.Sort(delegate(PullRequest a, PullRequest b)
            {
                int g = GroupIndex(a).CompareTo(GroupIndex(b));
                if (g != 0) return g;
                if (a.Turn == Turn.NeedsMyReview)   // 오래 기다린 요청이 위로
                    return (a.MyRequestSince ?? a.UpdatedAt).CompareTo(b.MyRequestSince ?? b.UpdatedAt);
                return b.UpdatedAt.CompareTo(a.UpdatedAt);
            });

            string keep = Selected() == null ? null : Selected().Key;
            list.BeginUpdate();
            list.Items.Clear();
            foreach (PullRequest pr in prs)
            {
                ListViewItem item = new ListViewItem(pr.Repo);
                item.SubItems.Add(pr.Number.ToString());
                item.SubItems.Add(pr.Title);
                item.SubItems.Add(pr.Author + (pr.Mine ? " (나)" : ""));
                item.SubItems.Add(pr.Status + (pr.NeedsMe && engine.IsSnoozed(pr.Key) ? " · 오늘 알림 끔" : ""));
                item.SubItems.Add(Fmt.Age(now - pr.UpdatedAt) + " 전");
                item.Group = list.Groups[GroupIndex(pr)];
                item.Tag = pr;
                item.ToolTipText = pr.Title;
                if (pr.Turn == Turn.NeedsMyReview) item.Font = boldFont;
                if (pr.Stale) item.ForeColor = SystemColors.GrayText;
                else if (pr.CiState == "FAILURE" || pr.CiState == "ERROR" || pr.Mergeable == "CONFLICTING")
                    item.ForeColor = Color.FromArgb(180, 40, 40);
                if (pr.Key == keep) item.Selected = true;
                list.Items.Add(item);
            }
            list.EndUpdate();

            header.Text = snap.UpdatedLocal.HasValue
                ? string.Format("{0} · 저장소 {1}개 · 열린 PR {2}건 · 내 리뷰 대기 {3}건 · {4:HH:mm} 갱신",
                    snap.Login, snap.RepoCount, snap.Prs.Count, snap.NeedsMeCount, snap.UpdatedLocal.Value)
                : "불러오는 중…";

            if (snap.Errors.Count > 0)
            {
                footer.ForeColor = Color.FromArgb(180, 40, 40);
                footer.Text = string.Join("\n", snap.Errors.ToArray());
            }
            else
            {
                footer.ForeColor = SystemColors.ControlText;
                footer.Text = "리뷰 대기 현황: " + ReviewerLoad(snap.Prs);
            }
        }

        /// <summary>리뷰어별로 몇 건을 쥐고 있는지. 한 사람에게 몰리는 것을 보기 위함.</summary>
        static string ReviewerLoad(List<PullRequest> prs)
        {
            Dictionary<string, int> load = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);
            foreach (PullRequest pr in prs)
            {
                if (pr.IsDraft) continue;
                foreach (PendingReviewer p in pr.Pending)
                {
                    int n;
                    load.TryGetValue(p.Name, out n);
                    load[p.Name] = n + 1;
                }
            }
            if (load.Count == 0) return "대기 중인 리뷰 요청 없음";

            List<KeyValuePair<string, int>> sorted = new List<KeyValuePair<string, int>>(load);
            sorted.Sort(delegate(KeyValuePair<string, int> a, KeyValuePair<string, int> b) { return b.Value.CompareTo(a.Value); });
            List<string> parts = new List<string>();
            foreach (KeyValuePair<string, int> kv in sorted) parts.Add(kv.Key + " " + kv.Value + "건");
            return string.Join(" · ", parts.ToArray());
        }
    }
}
