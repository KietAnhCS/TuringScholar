# Bat backend (Docker) roi mo giao dien Tauri.
#   npm start                                    # backend (Docker) + tauri dev
#   npm start -- -Backend none -Release          # chi mo ban da build
#   npm start -- -NoAssistant                    # khong bat tro ly giong noi (cong 8090)
# Giu tep nay thuan ASCII: Windows PowerShell 5.1 doc tep khong BOM theo bang ma ANSI.
[CmdletBinding()]
param(
    [ValidateSet('rust', 'none')][string]$Backend = 'rust',
    [switch]$Release,
    [switch]$NoAssistant
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# Duong dan tinh tu vi tri script: thu muc app co the doi ten.
$app = Split-Path -Parent $PSScriptRoot
$root = Split-Path -Parent (Split-Path -Parent $app)

function Assert-Command([string]$Name, [string]$Hint) {
    if (-not (Get-Command $Name -ErrorAction SilentlyContinue)) { throw "$Name not found. $Hint" }
}

# Tro ly giong noi chay trong cua so rieng, nap model mat 1-2 phut. Thieu no thi app van mo.
function Start-Assistant {
    $python = if ($env:COCCOC_PYTHON) { $env:COCCOC_PYTHON } else { Join-Path $env:USERPROFILE 'lifemate-venv\Scripts\python.exe' }
    if (-not (Test-Path -LiteralPath $python)) {
        Write-Host "[ASSISTANT] Python not found: $python. The microphone will not work." -ForegroundColor Yellow
        return
    }
    $env:PYTHONUTF8 = '1'
    # Tim theo nghia (cong 8091), chay bang CPU. Thieu no thi backend chi tim theo tu khoa.
    if (-not (Get-NetTCPConnection -LocalPort 8091 -State Listen -ErrorAction SilentlyContinue)) {
        Start-Process -FilePath $python -ArgumentList 'ml\semantic\serve.py' -WorkingDirectory $root -WindowStyle Minimized
    }
    if (Get-NetTCPConnection -LocalPort 8090 -State Listen -ErrorAction SilentlyContinue) {
        Write-Host '[ASSISTANT] Port 8090 is already in use; not starting another one.'
        return
    }
    Start-Process -FilePath $python -ArgumentList 'laptop\search_server.py' -WorkingDirectory (Join-Path $root 'services\assistant') -WindowStyle Minimized
    Write-Host '[ASSISTANT] Loading in a minimized window; the microphone works after 1-2 minutes.'
}

try {
    Assert-Command 'npm.cmd' 'Install Node.js.'

    if ($Backend -eq 'rust') {
        & powershell.exe -NoProfile -ExecutionPolicy Bypass -File (Join-Path $root 'scripts\start-backend.ps1') -ProjectRoot $root
        if ($LASTEXITCODE -ne 0) { throw 'The backend did not start.' }
    }

    if (-not $NoAssistant) { Start-Assistant }

    Push-Location -LiteralPath $app
    try {
        if (-not (Test-Path 'node_modules\@tauri-apps\cli')) {
            & npm.cmd install --no-audit --no-fund
            if ($LASTEXITCODE -ne 0) { throw 'npm install failed.' }
        }
        if ($Release) {
            $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $app 'src-tauri\target' }
            $exe = Join-Path $target 'release\vnsearch-browser.exe'
            if (-not (Test-Path -LiteralPath $exe)) { throw "Missing $exe. Run: npm run app:build" }
            Start-Process -FilePath $exe
        } else {
            Assert-Command 'cargo.exe' 'Install Rust from https://rustup.rs'
            & npm.cmd run app
            if ($LASTEXITCODE -ne 0) { throw 'tauri dev failed.' }
        }
    } finally { Pop-Location }
    exit 0
} catch {
    Write-Host "[ERROR] $($_.Exception.Message)" -ForegroundColor Red
    exit 1
}
