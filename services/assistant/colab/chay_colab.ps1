# Train trên Colab T4 ngay từ máy này, không cần mở trang Colab.
#   powershell -ExecutionPolicy Bypass -File colab\chay_colab.ps1 -Thu     thử 2 bước
#   powershell -ExecutionPolicy Bypass -File colab\chay_colab.ps1          train thật
# Lần đầu phải đăng nhập Google. Việc train chạy riêng trên máy Colab, nên rớt mạng vài phút không sao.
# Xong mỗi cấu hình, kết quả được tải về ket_qua_dang_do.zip. Colab ngắt giữa chừng thì chạy lại lệnh cũ để làm tiếp.
param([switch]$Thu, [switch]$ChiHoc, [int]$Epoch = 5, [string]$Phien, [string]$Colab = "$HOME\colab-venv\Scripts\colab.exe")

$env:PYTHONUTF8 = 1
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$name = if ($Phien) { $Phien } else { "trinh-duyet" }  # -Phien: dùng máy đang mở, đã cài sẵn
$data = Join-Path $PSScriptRoot "..\..\..\Datafinetuning\browser"
$partial = "$PSScriptRoot\ket_qua_dang_do.zip"
$files = @("$PSScriptRoot\train_lora.py", "$data\train\train.jsonl", "$data\train\train_tools_catalog.json", "$data\dev\dev.jsonl", "$data\test\test.jsonl")
foreach ($f in $files) { if (-not (Test-Path $f)) { throw "Chưa có $f. Duyệt mẫu rồi chạy: python colab\du_lieu.py chia" } }

function Invoke-Colab { & $Colab @args; if ($LASTEXITCODE -ne 0) { throw "colab $($args[0]) bị lỗi" } }

if (-not $Thu -and (Select-String -Path $files[1] -Pattern '"reviewed": false' -Quiet)) { throw "Dữ liệu còn là bản nháp. Duyệt mẫu rồi chạy: python colab\du_lieu.py chia" }

$start = Join-Path $env:TEMP "colab_start.py"
@"
import os, subprocess
if os.path.exists('/content/dang_do.zip'):
    import shutil
    shutil.unpack_archive('/content/dang_do.zip', '/content')
subprocess.Popen('python -u /content/train_lora.py --out /content/ket_qua --epochs $Epoch $(if ($Thu) { "--trial" }) $(if ($ChiHoc) { "--learn-only" }) > /content/train.log 2>&1; echo `$? > /content/train.exit', shell=True, start_new_session=True)
seen, kept = 0, 0
"@ | Set-Content $start -Encoding Ascii
$poll = Join-Path $env:TEMP "colab_poll.py"
@"
import glob, os, shutil
ended = open('/content/train.exit').read().strip() if os.path.exists('/content/train.exit') else ''
with open('/content/train.log', 'rb') as f:
    f.seek(seen)
    new = f.read()
new = new if ended else new[:new.rfind(b'\n') + 1]
seen += len(new)
print('\n'.join(x.split('\r')[-1] for x in new.decode('utf-8', 'replace').split('\n') if x.strip()))
parts = len(glob.glob('/content/ket_qua/fit_*.json') + glob.glob('/content/ket_qua/run_*.json') + glob.glob('/content/ket_qua/before_*.json'))
if parts > kept or ended:
    shutil.make_archive('/content/ket_qua', 'zip', '/content', 'ket_qua')
    kept = parts
    print('@@KEEP')
if ended:
    print('@@END ' + ended)
"@ | Set-Content $poll -Encoding Ascii

if (-not $Phien) { Invoke-Colab new -s $name --gpu T4 }
try {
    foreach ($f in $files) { Invoke-Colab upload -s $name $f "/content/$(Split-Path $f -Leaf)" }
    if (-not $Thu -and (Test-Path $partial)) {
        # Work done with other data or another script must not be mixed in.
        $newest = ($files | ForEach-Object { (Get-Item $_).LastWriteTime } | Measure-Object -Maximum).Maximum
        if ((Get-Item $partial).LastWriteTime -gt $newest) { "Làm tiếp từ $partial"; Invoke-Colab upload -s $name $partial /content/dang_do.zip }
        else { "Bỏ qua $partial vì dữ liệu hoặc script đã đổi sau đó" }
    }
    if (-not $Phien) { Invoke-Colab install -s $name transformers==5.17.0 peft==0.21.2 accelerate bitsandbytes matplotlib flash-linear-attention }
    Invoke-Colab exec -s $name -f $start --timeout 60
    $code, $failed = $null, 0
    while ($null -eq $code) {
        Start-Sleep 10
        $lines = @(& $Colab exec -s $name -f $poll --timeout 180)
        if ($LASTEXITCODE -ne 0) {
            $failed++
            "$(Get-Date -Format HH:mm:ss) không hỏi được máy Colab (lần $failed/30)"
            if ($failed -ge 30) { throw "Mất máy Colab. Chạy lại lệnh cũ để làm tiếp." }
            Start-Sleep 20
            continue
        }
        $failed = 0
        foreach ($line in $lines) {
            if ($line -match '^@@END (\d+)') { $code = [int]$Matches[1] }
            elseif ($line -match '^@@KEEP') { if (-not $Thu) { & $Colab download -s $name /content/ket_qua.zip $partial } }
            elseif ($line.Trim()) { $line }
        }
    }
    if ($code -ne 0) { throw "train_lora.py bị lỗi, mã $code" }
    $out = "$PSScriptRoot\ket_qua_$(Get-Date -Format yyyyMMdd_HHmm).zip"
    Invoke-Colab download -s $name /content/ket_qua.zip $out
    if (-not $Thu -and (Test-Path $partial)) { Remove-Item $partial }
    "Xong: $out"
} finally {
    & $Colab stop -s $name
}
