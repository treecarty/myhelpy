Get-Process myhelpy -ErrorAction SilentlyContinue | Stop-Process -Force
Remove-Item -Recurse -Force (Join-Path $env:LOCALAPPDATA "MyHelpy") -ErrorAction SilentlyContinue
Remove-Item -Force (Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\MyHelpy.lnk") -ErrorAction SilentlyContinue
Remove-Item -Force (Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\Startup\MyHelpy.lnk") -ErrorAction SilentlyContinue
Write-Host "Removed. Settings are still in $env:APPDATA\myhelpy (delete that folder to remove them too)."
