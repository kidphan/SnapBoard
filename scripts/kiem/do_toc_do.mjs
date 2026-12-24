// Do do tre va bo nho tren ban phat hanh. Dung: node scripts/kiem/do_toc_do.mjs <exe> <thu muc tam>
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { host, start, until, wait } from './may.mjs';
const [, , exe, workArg] = process.argv, work = path.resolve(workArg);
fs.rmSync(work, { recursive: true, force: true }); fs.mkdirSync(work, { recursive: true });
const form = await host(work), app = await start({ exe, work });
const script = "$all=Get-CimInstance Win32_Process; $app=($all | ? { $_.Name -eq 'snapboard.exe' }).ProcessId; $web=$all | ? { $_.Name -eq 'msedgewebview2.exe' -and $_.CommandLine -match 'vn.itbtools.snapboard' }; $rows=$web | % { $p=Get-Process -Id $_.ProcessId; $t=if ($_.CommandLine -match '--type=([a-z-]+)') { $Matches[1] } else { 'chinh' }; '{0} {1:N0}/{2:N0}' -f $t, ($p.PrivateMemorySize64/1MB), ($p.WorkingSet64/1MB) }; $s=Get-Process -Id $app; 'rieng/dang dung MB: app {0:N0}/{1:N0} | {2}' -f ($s.PrivateMemorySize64/1MB), ($s.WorkingSet64/1MB), ($rows -join ' | ')";
const middle = (list) => list.sort((a, b) => a - b)[list.length >> 1];
try {
  const [capture, board] = await Promise.all([app.page('capture'), app.page('board')]);
  await board.invoke('hide_board'); await form.say('len_truoc');
  const memory = (when) => console.log(`Bo nho ${when}:`, execFileSync('powershell.exe', ['-NoProfile', '-Command', script], { encoding: 'utf8' }).trim());
  await wait(1500); memory('luc vua mo');
  // Goc so sanh: rieng viec gui lenh qua cua so mau mat bao lau
  const empty = []; for (let i = 0; i < 5; i++) { const t = performance.now(); await form.say('dang_truoc'); empty.push(performance.now() - t); }
  const run = async (keys, page, close) => {
    const times = [];
    for (let i = 0; i < 6; i++) {
      const t = performance.now(); await form.say(`phim ${keys}`); await until(() => page.visible(), keys); times.push(performance.now() - t);
      await wait(120); await close(); await until(async () => !(await page.visible()), 'dong'); await wait(200);
    }
    return Math.round(middle(times) - middle(empty));
  };
  console.log('phim -> lop chup hien (4K):', await run('Ctrl+Alt+F9', capture, () => capture.key('Escape', 'Escape', 0, 27)), 'ms');
  console.log('phim -> bang hien:', await run('Ctrl+Backquote', board, () => board.key('Escape', 'Escape', 0, 27)), 'ms');
  await form.say('phim Ctrl+PrintScreen'); await until(() => capture.visible(), 'chup');
  await until(() => capture.run("return document.querySelector('#saved').textContent === 'Đã tự lưu'"), 'luu');
  await capture.drag(300, 300, 900, 600);
  const t = performance.now(); await capture.key('Enter', 'Enter', 0, 13); await until(async () => !(await capture.visible()), 'copy');
  console.log('Copy ca man 4K co ghi chu:', Math.round(performance.now() - t), 'ms');
  await wait(4000);
  memory('sau khi chup');
} finally { app.stop(); await form.stop(); }
