@echo off
REM stop.bat : tat giao dien Tauri + tro ly giong noi + backend Docker.
setlocal
cd /d "%~dp0"
taskkill /IM vnsearch-browser.exe >nul 2>nul
REM Tro ly (cong 8090): chi tat python dang chay search_server.py va guard.py canh no, khong dung toi python khac.
powershell -NoProfile -Command "Get-CimInstance Win32_Process -Filter \"Name='python.exe'\" | Where-Object { $_.CommandLine -match 'laptop[\\/]search_server\.py|ml[\\/]semantic[\\/]serve\.py' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }"
docker compose down
echo Da tat.
endlocal
