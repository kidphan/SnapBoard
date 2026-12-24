# Dung ban phat hanh vao dist\SnapBoard va tao loi tat SnapBoard.lnk o goc du an. Phai thoat SnapBoard truoc (Windows khoa file exe).
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$out = Join-Path $root 'dist\SnapBoard'
$exe = Join-Path $out 'snapboard.exe'
if (Get-Process snapboard -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe }) { throw 'SnapBoard dang chay. Bam chuot phai bieu tuong o khay, chon Thoat, roi chay lai.' }
Push-Location $root
try { cargo build --release -p snapboard; if ($LASTEXITCODE) { throw 'Build loi' } } finally { Pop-Location }
New-Item -ItemType Directory -Force $out | Out-Null
# Ban 0.1 (WebView2) duoc cat sang dist\SnapBoard_0.1 de can thi mo lai; hai ban dung chung du lieu.
$old = Join-Path $root 'dist\SnapBoard_0.1'
if ((Test-Path (Join-Path $out 'WebView2Loader.dll')) -and -not (Test-Path $old)) {
  New-Item -ItemType Directory $old | Out-Null
  Move-Item (Join-Path $out 'WebView2Loader.dll'), $exe $old
}
Copy-Item (Join-Path $root 'target\release\snapboard.exe') $out -Force
$link = (New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path $root 'SnapBoard.lnk'))
$link.TargetPath = $exe; $link.WorkingDirectory = $out; $link.Description = 'Chup man hinh, ghi chu va kho clipboard'; $link.Save()
Get-ChildItem $out | Select-Object Name, @{ n = 'MB'; e = { [math]::Round($_.Length / 1MB, 1) } }
