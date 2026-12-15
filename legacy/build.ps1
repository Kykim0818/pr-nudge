# Builds with the C# compiler that ships with Windows (.NET Framework 4.x). No SDK install needed.
# This file is kept ASCII-only so Windows PowerShell 5.1 reads it the same with or without a BOM.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$csc = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
if (-not (Test-Path $csc)) { throw "C# compiler not found: $csc" }

$out = Join-Path $root 'bin'
New-Item -ItemType Directory -Force $out | Out-Null

& $csc /nologo /target:winexe /optimize+ /platform:anycpu /codepage:65001 `
    "/out:$out\pr-nudge.exe" `
    "/win32manifest:$root\app.manifest" `
    /r:System.dll /r:System.Core.dll /r:System.Drawing.dll /r:System.Windows.Forms.dll /r:System.Web.Extensions.dll `
    "$root\src\*.cs"
if ($LASTEXITCODE -ne 0) { throw "Build failed" }

Write-Host "Built: $out\pr-nudge.exe"
