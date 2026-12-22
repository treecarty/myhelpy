# Builds and installs MyHelpy for the current user (no admin needed).
#   powershell -ExecutionPolicy Bypass -File .\install.ps1            install + Start menu entry
#   powershell -ExecutionPolicy Bypass -File .\install.ps1 -Startup   also start with Windows
param([switch]$Startup)
$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot

cargo build --release
if ($LASTEXITCODE -ne 0) { throw "cargo build failed (see the README for what to install first)" }

$dir = Join-Path $env:LOCALAPPDATA "MyHelpy"
Get-Process myhelpy -ErrorAction SilentlyContinue | Stop-Process -Force
New-Item -ItemType Directory -Force $dir | Out-Null
Copy-Item "target\release\myhelpy.exe" $dir -Force
Copy-Item "packaging\myhelpy.ico" $dir -Force

function New-Shortcut($path) {
    $ws = New-Object -ComObject WScript.Shell
    $lnk = $ws.CreateShortcut($path)
    $lnk.TargetPath = Join-Path $dir "myhelpy.exe"
    $lnk.WorkingDirectory = $dir
    $lnk.IconLocation = Join-Path $dir "myhelpy.ico"
    $lnk.Save()
}

New-Shortcut (Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\MyHelpy.lnk")
if ($Startup) {
    New-Shortcut (Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\Startup\MyHelpy.lnk")
}

Write-Host "Installed to $dir. Open 'MyHelpy' from the Start menu."
