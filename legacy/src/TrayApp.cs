using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Runtime.InteropServices;
using System.Windows.Forms;
using Microsoft.Win32;

namespace PrNudge
{
    /// <summary>트레이 아이콘, 메뉴, Windows 알림을 담당한다.</summary>
    class TrayApp : ApplicationContext
    {
        const string RunKey = @"Software\Microsoft\Windows\CurrentVersion\Run";
        const string RunName = "pr-nudge";

        readonly Engine engine = new Engine();
        readonly NotifyIcon tray = new NotifyIcon();
        readonly DashboardForm dashboard;
        readonly ContextMenuStrip menu = new ContextMenuStrip();
        readonly Queue<Notice> queue = new Queue<Notice>();
        readonly Timer balloonTimer = new Timer();
        Notice showing;
        Icon currentIcon;

        [DllImport("user32.dll")]
        static extern bool DestroyIcon(IntPtr handle);

        public TrayApp(bool configCreated, bool showDashboard)
        {
            dashboard = new DashboardForm(engine);
            IntPtr force = dashboard.Handle;   // 백그라운드 스레드에서 BeginInvoke 하려면 핸들이 먼저 있어야 한다

            tray.ContextMenuStrip = menu;
            tray.Visible = true;
            tray.MouseClick += delegate(object s, MouseEventArgs e) { if (e.Button == MouseButtons.Left) ToggleDashboard(); };
            tray.BalloonTipClicked += delegate
            {
                Notice n = showing;
                showing = null;
                if (n != null) { if (n.Url != null) DashboardForm.Open(n.Url); else ShowDashboard(); }
                NextBalloon();
            };
            tray.BalloonTipClosed += delegate { showing = null; NextBalloon(); };
            menu.Opening += delegate { BuildMenu(); };

            // BalloonTipClosed가 오지 않는 경우에도 다음 알림으로 넘어가게 한다
            balloonTimer.Interval = 9000;
            balloonTimer.Tick += delegate { balloonTimer.Stop(); showing = null; NextBalloon(); };

            engine.Updated += delegate { Post(OnUpdated); };
            engine.Notify += delegate(Notice n) { Post(delegate { queue.Enqueue(n); NextBalloon(); }); };

            OnUpdated();
            engine.Start();

            if (configCreated)
            {
                queue.Enqueue(new Notice
                {
                    Title = "pr-nudge 시작",
                    Text = "트레이 아이콘을 우클릭해 '설정 파일 열기'에서 감시할 저장소를 추가하세요."
                });
                NextBalloon();
            }
            if (showDashboard) ShowDashboard();
        }

        void Post(Action action)
        {
            try { if (dashboard.IsHandleCreated) dashboard.BeginInvoke(action); }
            catch (InvalidOperationException) { }
        }

        void NextBalloon()
        {
            if (showing != null || queue.Count == 0) return;
            showing = queue.Dequeue();
            tray.BalloonTipTitle = Fmt.Clip(showing.Title, 62);
            tray.BalloonTipText = Fmt.Clip(string.IsNullOrEmpty(showing.Text) ? " " : showing.Text, 250);
            tray.BalloonTipIcon = ToolTipIcon.None;
            tray.ShowBalloonTip(8000);
            balloonTimer.Stop();
            balloonTimer.Start();
        }

        void OnUpdated()
        {
            Snapshot snap = engine.Current;
            int count = snap.NeedsMeCount;
            bool error = snap.Errors.Count > 0 && snap.Prs.Count == 0;

            Icon next = MakeIcon(count, error);
            tray.Icon = next;
            if (currentIcon != null) currentIcon.Dispose();
            currentIcon = next;

            string tip = !snap.UpdatedLocal.HasValue ? "pr-nudge · 불러오는 중"
                : "pr-nudge · 내 리뷰 대기 " + count + "건 · 열린 PR " + snap.Prs.Count + "건";
            tray.Text = Fmt.Clip(tip, 63);
            dashboard.Render();
        }

        static Icon MakeIcon(int count, bool error)
        {
            Size size = SystemInformation.SmallIconSize;
            using (Bitmap bmp = new Bitmap(size.Width, size.Height))
            using (Graphics g = Graphics.FromImage(bmp))
            {
                g.SmoothingMode = SmoothingMode.AntiAlias;
                g.TextRenderingHint = System.Drawing.Text.TextRenderingHint.AntiAlias;
                g.Clear(Color.Transparent);

                Color fill = error ? Color.FromArgb(120, 120, 120)
                    : count > 0 ? Color.FromArgb(207, 34, 46)
                    : Color.FromArgb(31, 136, 61);
                using (Brush b = new SolidBrush(fill)) g.FillEllipse(b, 0, 0, size.Width - 1, size.Height - 1);

                string text = error ? "!" : count > 9 ? "9+" : count > 0 ? count.ToString() : "✓";
                float px = size.Height * (text.Length > 1 ? 0.5f : 0.68f);
                using (Font f = new Font("Segoe UI", px, FontStyle.Bold, GraphicsUnit.Pixel))
                using (StringFormat sf = new StringFormat { Alignment = StringAlignment.Center, LineAlignment = StringAlignment.Center })
                    g.DrawString(text, f, Brushes.White, new RectangleF(0, 0, size.Width, size.Height), sf);

                IntPtr handle = bmp.GetHicon();
                try { using (Icon tmp = Icon.FromHandle(handle)) return (Icon)tmp.Clone(); }
                finally { DestroyIcon(handle); }
            }
        }

        void ShowDashboard()
        {
            if (!dashboard.Visible) dashboard.Show();
            if (dashboard.WindowState == FormWindowState.Minimized) dashboard.WindowState = FormWindowState.Normal;
            dashboard.Activate();
        }

        void ToggleDashboard()
        {
            if (dashboard.Visible && dashboard.WindowState != FormWindowState.Minimized) dashboard.Hide();
            else ShowDashboard();
        }

        void BuildMenu()
        {
            menu.Items.Clear();
            Snapshot snap = engine.Current;

            int shown = 0;
            foreach (PullRequest pr in snap.Prs)
            {
                if (!pr.NeedsMe) continue;
                if (shown == 10) break;
                string url = pr.Url;
                string label = (pr.ReRequested ? "↻ " : "") + pr.Key + "  " + Fmt.Clip(pr.Title, 50);
                menu.Items.Add(label.Replace("&", "&&"), null, delegate { DashboardForm.Open(url); });
                shown++;
            }
            if (shown == 0)
            {
                ToolStripItem none = menu.Items.Add("내 리뷰를 기다리는 PR 없음");
                none.Enabled = false;
            }
            menu.Items.Add(new ToolStripSeparator());

            menu.Items.Add("대시보드 열기", null, delegate { ShowDashboard(); });
            menu.Items.Add("지금 새로고침", null, delegate { engine.RefreshNow(); });
            menu.Items.Add("설정 파일 열기", null, delegate { Process.Start("notepad.exe", "\"" + Config.FilePath + "\""); });

            ToolStripMenuItem auto = new ToolStripMenuItem("Windows 시작 시 실행");
            auto.Checked = IsAutoStart();
            auto.Click += delegate { SetAutoStart(!IsAutoStart()); };
            menu.Items.Add(auto);

            menu.Items.Add(new ToolStripSeparator());
            menu.Items.Add("종료", null, delegate { Exit(); });
        }

        static bool IsAutoStart()
        {
            using (RegistryKey key = Registry.CurrentUser.OpenSubKey(RunKey, false))
                return key != null && key.GetValue(RunName) != null;
        }

        static void SetAutoStart(bool enabled)
        {
            using (RegistryKey key = Registry.CurrentUser.OpenSubKey(RunKey, true))
            {
                if (key == null) return;
                if (enabled) key.SetValue(RunName, "\"" + Application.ExecutablePath + "\"");
                else key.DeleteValue(RunName, false);
            }
        }

        void Exit()
        {
            engine.Stop();
            tray.Visible = false;
            tray.Dispose();
            ExitThread();
        }
    }
}
