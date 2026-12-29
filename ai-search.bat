@echo off
REM ai-search.bat          bat dich vu tim theo nghia (cong 8091)
REM ai-search.bat update   tinh vector cho bai moi sau khi crawl
setlocal
cd /d "%~dp0"
if not defined COCCOC_PYTHON set "COCCOC_PYTHON=%USERPROFILE%\lifemate-venv\Scripts\python.exe"
if not exist "%COCCOC_PYTHON%" (echo [ERROR] Khong thay Python: %COCCOC_PYTHON% & exit /b 1)
set PYTHONUTF8=1
if /i "%~1"=="update" (
    "%COCCOC_PYTHON%" ml\semantic\embed.py corpus --corpus services\search\data\scholar\documents.json --out services\search\data\scholar
) else (
    "%COCCOC_PYTHON%" ml\semantic\serve.py
)
endlocal & exit /b %errorlevel%
