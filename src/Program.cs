using System;
using System.Net;
using System.Text;
using System.Threading;
using System.Windows.Forms;

namespace PrNudge
{
    static class Program
    {
        [STAThread]
        static int Main(string[] args)
        {
            ServicePointManager.SecurityProtocol = SecurityProtocolType.Tls12;
            bool configCreated = Config.EnsureFile();

            if (args.Length > 0 && args[0] == "--once") return PrintOnce();

            bool isFirst;
            using (Mutex mutex = new Mutex(true, "pr-nudge-single-instance", out isFirst))
            {
                if (!isFirst) return 0;   // 이미 실행 중
                Application.EnableVisualStyles();
                Application.SetCompatibleTextRenderingDefault(false);
                bool show = args.Length > 0 && args[0] == "--show";   // 대시보드를 연 채로 시작
                Application.Run(new TrayApp(configCreated, show));
            }
            return 0;
        }

        /// <summary>한 번 조회해 표준 출력에 요약을 쓴다. 트레이 없이 상태만 확인할 때 쓴다.</summary>
        static int PrintOnce()
        {
            // 창 프로그램이라 콘솔이 없다. 리다이렉트된 표준 출력에 UTF-8로 직접 쓴다.
            System.IO.StreamWriter stdout = new System.IO.StreamWriter(Console.OpenStandardOutput(), new UTF8Encoding(false));
            stdout.AutoFlush = true;
            Console.SetOut(stdout);
            try
            {
                Snapshot snap = new Engine().RunOnce();
                Console.WriteLine("{0} · 저장소 {1}개 · 열린 PR {2}건 · 내 리뷰 대기 {3}건",
                    snap.Login, snap.RepoCount, snap.Prs.Count, snap.NeedsMeCount);
                foreach (PullRequest pr in snap.Prs)
                    Console.WriteLine("[{0}] {1} | {2} | {3} | {4}", pr.Turn, pr.Key, pr.Author, pr.Status, Fmt.Clip(pr.Title, 60));
                foreach (string err in snap.Errors) Console.WriteLine("오류: " + err);
                return snap.Errors.Count == 0 ? 0 : 1;
            }
            catch (Exception ex)
            {
                Console.WriteLine("오류: " + ex.Message);
                return 1;
            }
        }
    }
}
