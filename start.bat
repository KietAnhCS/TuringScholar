@echo off
REM start.bat : backend Rust (Docker) + giao dien Tauri.
setlocal
cd /d "%~dp0apps\desktop"
if errorlevel 1 (echo [ERROR] Cannot open the apps\desktop directory. & goto :fail)
where npm.cmd >nul 2>nul
if errorlevel 1 (echo [ERROR] npm is missing. Install Node.js. & goto :fail)
call npm.cmd start
if errorlevel 1 goto :fail
endlocal
exit /b 0

:fail
echo.
echo [ERROR] Startup did not complete. Existing data and Docker volumes were kept.
if not defined CI pause
endlocal
exit /b 1
