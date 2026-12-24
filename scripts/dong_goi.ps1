# Dung ban phat hanh vao dist\SnapBoard va tao loi tat SnapBoard.lnk o goc du an. Phai thoat SnapBoard truoc (Windows khoa file exe).
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$out = Join-Path $root 'dist\SnapBoard'
$exe = Join-Path $out 'snapboard.exe'
if (Get-Process snapboard -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe }) { throw 'SnapBoard dang chay. Bam chuot phai bieu tuong o khay, chon Thoat, roi chay lai.' }
Push-Location $root
try { cargo build --release -p snapboard; if ($LASTEXITCODE) { throw 'Build loi' } } finally { Pop-Location }
New-Item -ItemType Directory -Force $out | Out-Null
Copy-Item (Join-Path $root 'target\release\snapboard.exe'), (Join-Path $root 'target\release\WebView2Loader.dll') $out -Force
$link = (New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path $root 'SnapBoard.lnk'))
$link.TargetPath = $exe; $link.WorkingDirectory = $out; $link.Description = 'Chup man hinh, ghi chu va kho clipboard'; $link.Save()
Get-ChildItem $out | Select-Object Name, @{ n = 'MB'; e = { [math]::Round($_.Length / 1MB, 1) } }
