<#
실제 앱을 연습 모드로 상황마다 켜서, 켜지고 멈추지 않는지 확인한다.

  pwsh scripts/smoke.ps1 -Exe <pr-nudge.exe 경로>

상황마다 앱을 켜 두고 1초마다 그 앱의 모든 창에 응답을 요청한다. 2초 안에 답하지 않는 창이
있으면 "멈춤"으로 본다. 평소 쓰는 PR Nudge가 켜져 있어도 된다(연습 모드는 따로 돈다).
화면에 "[연습]" 창과 알림이 잠깐 나타난다.
#>
param(
    [Parameter(Mandatory = $true)][string]$Exe,
    # 일부 상황만 볼 때. 쉼표로 나눠 적는다(예: many,request). 비우면 전부 본다.
    [string]$Only = ''
)

$ErrorActionPreference = 'Stop'

Add-Type @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
public static class Smoke {
    delegate bool EnumProc(IntPtr hwnd, IntPtr lParam);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc cb, IntPtr lParam);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll")] static extern IntPtr SendMessageTimeout(IntPtr hwnd, uint msg, IntPtr w, IntPtr l, uint flags, uint timeout, out IntPtr result);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);

    public static List<IntPtr> Windows(uint pid) {
        var found = new List<IntPtr>();
        EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); if (p == pid) found.Add(h); return true; }, IntPtr.Zero);
        return found;
    }
    public static int Visible(uint pid) {
        int n = 0;
        foreach (var h in Windows(pid)) if (IsWindowVisible(h)) n++;
        return n;
    }
    // 답하지 않는 창의 수. WM_NULL은 아무 일도 하지 않으므로 창이 살아 있으면 바로 답한다.
    public static int Hung(uint pid, uint timeoutMs) {
        int hung = 0;
        foreach (var h in Windows(pid)) {
            IntPtr r;
            // SMTO_ABORTIFHUNG(2) | SMTO_BLOCK(1)
            if (SendMessageTimeout(h, 0, IntPtr.Zero, IntPtr.Zero, 3, timeoutMs, out r) == IntPtr.Zero) hung++;
        }
        return hung;
    }
}
'@

# 상황과 지켜볼 시간(초). 각 상황에서 일어날 일이 다 일어날 만큼 둔다.
$plan = [ordered]@{ many = 10; request = 16; remind = 10; mine = 30; afterhours = 46; login = 20; error = 50 }
$state = Join-Path $env:TEMP 'pr-nudge-practice\state.json'
$failed = @()
$wanted = @($Only -split ',' | ForEach-Object { $_.Trim() } | Where-Object { $_ })
$unknown = @($wanted | Where-Object { -not $plan.Contains($_) })
if ($unknown.Count -gt 0) {
    Write-Host "없는 상황: $($unknown -join ', ')"
    exit 2
}

foreach ($id in $plan.Keys) {
    if ($wanted.Count -gt 0 -and $wanted -notcontains $id) { continue }
    $seconds = $plan[$id]
    $p = Start-Process -FilePath $Exe -ArgumentList "--practice=$id" -PassThru
    $problem = $null
    $sawWindow = $false
    for ($t = 1; $t -le $seconds; $t++) {
        Start-Sleep -Seconds 1
        $p.Refresh()
        if ($p.HasExited) { $problem = "${t}초에 꺼짐 (종료 코드 $($p.ExitCode))"; break }
        if ([Smoke]::Hung([uint32]$p.Id, 2000) -gt 0) { $problem = "${t}초에 멈춤 (응답 없는 창 있음)"; break }
        if ([Smoke]::Visible([uint32]$p.Id) -gt 0) { $sawWindow = $true }
    }
    if (-not $problem -and -not $sawWindow) { $problem = '창이 한 번도 보이지 않음' }
    if (-not $problem -and -not (Test-Path $state)) { $problem = '엔진이 한 번도 조회하지 않음 (state.json 없음)' }
    if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force }
    $p.WaitForExit()

    if ($problem) {
        $failed += $id
        Write-Host ("FAIL  {0,-11} {1}" -f $id, $problem)
    } else {
        Write-Host ("ok    {0,-11} {1}초 동안 멈추지 않음" -f $id, $seconds)
    }
}

if ($failed.Count -gt 0) {
    Write-Host "실패: $($failed -join ', ')"
    exit 1
}
Write-Host '모든 상황에서 멈추지 않았습니다.'
