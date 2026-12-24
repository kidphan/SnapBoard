# Cua so mau: phu kin man hinh khi kiem thu (nen anh chup khong dinh noi dung rieng cua may) va la noi nhan lenh dan.
# Doc lenh tu <thu muc>\lenh.txt, tra loi vao <thu muc>\tra_loi.txt. Luc thoat tra lai clipboard cu.
param([string]$Dir)
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Win {
  [DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, UIntPtr e);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr v);
}
'@
[void][Win]::SetProcessDpiAwarenessContext([IntPtr](-4))
$cb = [System.Windows.Forms.Clipboard]
$old = if ($cb::ContainsText()) { @('text', $cb::GetText()) } elseif ($cb::ContainsFileDropList()) { @('files', $cb::GetFileDropList()) } elseif ($cb::ContainsImage()) { @('image', $cb::GetImage()) } else { @('none') }
$form = New-Object System.Windows.Forms.Form -Property @{ FormBorderStyle = 'None'; WindowState = 'Maximized'; BackColor = 'White'; Text = 'SnapBoard kiem thu'; KeyPreview = $true }
$form.Bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$form.Add_Paint({ param($s, $e)
  $g = $e.Graphics; $f = New-Object System.Drawing.Font 'Segoe UI', 20
  $g.FillRectangle([System.Drawing.Brushes]::SteelBlue, 200, 160, 900, 90)
  $g.DrawString('Báo giá bạt hiflex tháng 12', $f, [System.Drawing.Brushes]::White, 230, 180)
  0..7 | ForEach-Object { $g.DrawString("Khách hàng số $($_ + 1)   -   0903 555 0$_$_   -   $(($_ + 3) * 450).000 đ", $f, [System.Drawing.Brushes]::Black, 230, 290 + $_ * 60) } })
$box = New-Object System.Windows.Forms.TextBox -Property @{ Multiline = $true; Left = 1300; Top = 160; Width = 800; Height = 300; Font = (New-Object System.Drawing.Font 'Segoe UI', 14) }
$form.Controls.Add($box)
function Press([string]$keys) {
  $codes = @{ PrintScreen = 0x2C; Ctrl = 0x11; Backquote = 0xC0; Shift = 0x10; Alt = 0x12; F9 = 0x78 }
  $list = $keys -split '\+' | ForEach-Object { $codes[$_] }
  foreach ($k in $list) { [Win]::keybd_event($k, 0, $(if ($k -eq 0x2C) { 1 } else { 0 }), [UIntPtr]::Zero) }
  [array]::Reverse($list)
  foreach ($k in $list) { [Win]::keybd_event($k, 0, $(if ($k -eq 0x2C) { 3 } else { 2 }), [UIntPtr]::Zero) }
}
function Run([string]$line) {
  $name, $arg = $line -split ' ', 2
  switch ($name) {
    'phim' { Press $arg; 'ok' }
    'chu' { $cb::SetText($arg); 'ok' }
    'rieng_tu' { $d = New-Object System.Windows.Forms.DataObject; $d.SetText($arg); $d.SetData('ExcludeClipboardContentFromMonitorProcessing', (New-Object System.IO.MemoryStream (, [byte[]](1)))); $cb::SetDataObject($d, $true); 'ok' }
    'anh' { $b = New-Object System.Drawing.Bitmap 320, 200; $g = [System.Drawing.Graphics]::FromImage($b); $g.Clear([System.Drawing.Color]::OrangeRed); $cb::SetImage($b); 'ok' }
    'tep' { $l = New-Object System.Collections.Specialized.StringCollection; [void]$l.Add($arg); $cb::SetFileDropList($l); 'ok' }
    'o_chu' { $box.Text }
    'xoa_o' { $box.Clear(); 'ok' }
    'clipboard' { if ($cb::ContainsImage()) { $i = $cb::GetImage(); "anh $($i.Width)x$($i.Height) $($i.GetPixel(2, 2).ToArgb())" } elseif ($cb::ContainsText()) { "chu $($cb::GetText())" } else { 'khac' } }
    'len_truoc' { [Win]::keybd_event(0x12, 0, 0, [UIntPtr]::Zero); [Win]::keybd_event(0x12, 0, 2, [UIntPtr]::Zero); [void][Win]::SetForegroundWindow($form.Handle); $form.Activate(); [void]$box.Focus(); "$([Win]::GetForegroundWindow() -eq $form.Handle)" }
    'dang_truoc' { "$([Win]::GetForegroundWindow() -eq $form.Handle)" }
    'nen_nhieu' { # Mot phan ba man hinh la nhieu ngau nhien: kho nen hon ca anh chup that
      $w = $form.Width; $h = $form.Height; $b = New-Object System.Drawing.Bitmap $w, $h, ([System.Drawing.Imaging.PixelFormat]::Format32bppRgb)
      $r = New-Object System.Drawing.Rectangle 0, ([int]($h / 3)), $w, ([int]($h / 3))
      $g = [System.Drawing.Graphics]::FromImage($b); $g.Clear([System.Drawing.Color]::White)
      $d = $b.LockBits($r, 'WriteOnly', $b.PixelFormat); $n = New-Object byte[] ($d.Stride * $d.Height); (New-Object Random 1).NextBytes($n)
      [System.Runtime.InteropServices.Marshal]::Copy($n, 0, $d.Scan0, $n.Length); $b.UnlockBits($d)
      $form.BackgroundImage = $b; $form.Refresh(); 'ok' }
    'thoat' { $form.Close(); 'ok' }
  }
}
$timer = New-Object System.Windows.Forms.Timer -Property @{ Interval = 15 }
$timer.Add_Tick({
  $file = Join-Path $Dir 'lenh.txt'
  if (Test-Path $file) {
    $line = [IO.File]::ReadAllText($file); Remove-Item $file
    $reply = try { Run $line } catch { "LOI $_" }
    [IO.File]::WriteAllText((Join-Path $Dir 'tam.txt'), [string]$reply); Move-Item (Join-Path $Dir 'tam.txt') (Join-Path $Dir 'tra_loi.txt') -Force
  } })
$timer.Start()
# Khong treo tren may nguoi dung neu script kiem bi ngat giua chung.
$stop = New-Object System.Windows.Forms.Timer -Property @{ Interval = 90000 }; $stop.Add_Tick({ $form.Close() }); $stop.Start()
[void]$form.ShowDialog()
switch ($old[0]) { 'text' { $cb::SetText($old[1]) } 'files' { $cb::SetFileDropList($old[1]) } 'image' { $cb::SetImage($old[1]) } default { $cb::Clear() } }
