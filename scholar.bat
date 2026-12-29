@echo off
REM scholar.bat            : thu thap bai bao, xep hang, lap chi muc lai.
REM scholar.bat rank       : xep hang lai (sau khi tai file SCImago).
REM scholar.bat venue CVPR : tra hang mot tap chi hoac hoi nghi.
REM scholar.bat deadlines  : han nop bai sap toi.
setlocal
cd /d "%~dp0"
set PYTHONUTF8=1
python -m ml.scholar %*
if errorlevel 1 goto :fail
if /i "%~1"=="venue" goto :end
if /i "%~1"=="deadlines" goto :end
set "PY=%COCCOC_PYTHON%"
if not defined PY set "PY=%USERPROFILE%\lifemate-venv\Scripts\python.exe"
if exist "%PY%" (
    echo [VECTOR] Tao vector de tim bang tieng Viet...
    "%PY%" ml\semantic\embed.py corpus --corpus services\search\data\scholar\documents.json --out services\search\data\scholar
)
docker compose up -d --build backend
:end
endlocal
exit /b 0

:fail
echo [ERROR] Khong thu thap duoc. Du lieu cu van giu nguyen.
endlocal
exit /b 1
