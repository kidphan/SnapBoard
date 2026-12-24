// Kiem cac phan con lai: cai dat lan dau, keo lai vung, doi/sua/xoa ghi chu, form cum ghim, hoan tac, du lieu dai, mo lai app.
// Dung: node scripts/kiem/man_phu.mjs <exe> <thu muc tam>
import fs from 'node:fs';
import path from 'node:path';
import { host, report, start, until, wait } from './may.mjs';

const [, , exe, workArg] = process.argv;
const work = path.resolve(workArg); fs.rmSync(work, { recursive: true, force: true }); fs.mkdirSync(work, { recursive: true });
const { check, done } = report();
const form = await host(work);
let app = await start({ exe, work, settings: null });
try {
  // --- Lan chay dau ---
  const setup = await app.page('settings');
  await setup.size(640, 1180); await until(() => setup.run("return document.querySelector('#image-dir').textContent"), 'nap cai dat');
  const notice = await setup.run("return document.querySelector('#blocked').hidden ? '' : document.querySelector('#blocked p').textContent");
  check('lan dau mo Cai dat va bao phim PrtSc', notice.includes('Snipping Tool'), notice.slice(0, 60));
  await setup.shot('1_cai_dat_lan_dau');
  // Doi phim tat bang cach bam that
  await setup.run("document.querySelector('[data-hotkey=hotkey_region]').click()"); await wait(150);
  await setup.key('F9', 'F9', 3, 120);
  await until(() => setup.run("return document.querySelector('[data-hotkey=hotkey_region]').textContent === 'CtrlAltF9'"), 'nhan phim moi');
  check('doi phim tat', await setup.run("return document.querySelector('#blocked').hidden"));
  const before = await setup.invoke('get_settings');
  await setup.invoke('set_settings', { settings: { ...before.settings, sync_dir: app.drive } });
  await setup.run("window.dispatchEvent(new Event('focus'))");
  await until(() => setup.run("return document.querySelector('#sync-state').textContent === 'Đã đồng bộ'"), 'dong bo xong', 8000);
  await setup.shot('2_cai_dat_da_dong_bo');
  await setup.size(420, 900, 1.5); await wait(100);
  check('Cai dat hep khong tran ngang', await setup.run('return document.documentElement.scrollWidth <= innerWidth'));
  await setup.shot('3_cai_dat_hep');

  // --- Chup, keo lai vung, sua ghi chu ---
  const [capture, board] = await Promise.all([app.page('capture'), app.page('board')]);
  await form.say('len_truoc'); await form.say('phim Ctrl+Alt+F9'); await until(() => capture.visible(), 'lop chup'); await wait(150);
  const dpr = await capture.run('return devicePixelRatio'), px = (v) => v / dpr;
  const saved = (what) => until(() => capture.run("return document.querySelector('#saved').textContent === 'Đã tự lưu'"), what);
  await capture.drag(px(300), px(300), px(900), px(700)); await saved('luu vung dau');
  await capture.key('n', 'KeyN'); await capture.click(px(500), px(500));
  await capture.drag(px(300), px(300), px(200), px(160)); await wait(50); await saved('luu sau khi keo goc');
  let [shot] = await board.invoke('list_shots');
  check('keo goc doi vung chup', shot.width === 700 && shot.height === 540, `${shot.width}x${shot.height}`);
  await capture.key('t', 'KeyT'); await capture.click(px(520), px(260)); await wait(60); await capture.type('Dòng một'); await capture.key('Escape', 'Escape', 0, 27);
  await capture.key('v', 'KeyV'); await capture.drag(px(560), px(280), px(640), px(600)); await wait(50);   // doi chu
  await capture.click(px(500), px(500)); await wait(50); await capture.run("document.querySelector('[data-color=\"#fbbf24\"]').click()"); // doi mau so buoc
  await saved('luu ghi chu'); await capture.shot('4_doi_va_sua');
  await capture.key('Escape', 'Escape', 0, 27); await until(async () => !(await capture.visible()), 'dong');
  await board.invoke('edit_shot', { id: shot.id }); await until(() => capture.visible(), 'mo lai'); await wait(150);
  await capture.shot('5_mo_lai_dung_vi_tri');
  await capture.key('Delete', 'Delete', 0, 46); await capture.key('Escape', 'Escape', 0, 27); await until(async () => !(await capture.visible()), 'dong');
  // Huy giua chung khong de lai file
  const count = (await board.invoke('list_shots')).length;
  await form.say('len_truoc'); await form.say('phim Ctrl+Alt+F9'); await until(() => capture.visible(), 'lop chup'); await capture.key('Escape', 'Escape', 0, 27);
  await until(async () => !(await capture.visible()), 'Esc thoat');
  check('Esc khi chua chon vung thi khong luu', (await board.invoke('list_shots')).length === count);
  // Khoanh xong bam Esc ngay, luc anh goc co the chua ghi xong
  await form.say('len_truoc'); await form.say('phim Ctrl+Alt+F9'); await until(() => capture.visible(), 'lop chup'); await wait(150);
  await capture.drag(px(400), px(200), px(1000), px(500)); await capture.key('Escape', 'Escape', 0, 27);
  await until(async () => !(await capture.visible()), 'dong nhanh');
  const [quick] = await board.invoke('list_shots');
  check('dong ngay sau khi khoanh thi anh van luu', quick.width === 600 && quick.height === 300, `${quick.width}x${quick.height}`);
  await until(() => fs.existsSync(path.join(app.drive, 'SnapBoard/anh', quick.file)), 'anh dong nhanh van len Drive', 9000);
  check('anh dong nhanh van len Drive', true);
  // Ca man hinh
  await form.say('phim Ctrl+PrintScreen'); await until(() => capture.visible(), 'chup ca man'); await saved('luu ca man'); await wait(80);
  await capture.shot('6_ca_man_hinh');
  [shot] = await board.invoke('list_shots');
  check('chup ca man hinh dung diem anh', shot.width === 3840 && shot.height === 2160, `${shot.width}x${shot.height}`);
  await capture.key('Escape', 'Escape', 0, 27); await until(async () => !(await capture.visible()), 'dong');

  // --- Bang voi du lieu dai ---
  for (const text of ['x'.repeat(4000), 'Công ty TNHH Một Thành Viên Thương Mại Dịch Vụ Quảng Cáo In Ấn Nguyễn Thị Phương Thảo', '<img src=x onerror=alert(1)>', '1.284.500.000 ₫', 'https://img.example.com/bao-gia/2026/12/bat-hiflex-3x2m.html', 'Dòng 1\nDòng 2\nDòng 3']) { await form.say(`chu ${text.replaceAll('\n', '\r\n')}`); await wait(170); }
  await form.say('len_truoc'); await form.say('phim Ctrl+Backquote'); await until(() => board.visible(), 'bang'); await wait(250);
  check('danh sach dai khong tran ngang', await board.run('return document.documentElement.scrollWidth <= innerWidth && document.querySelector("#items").scrollWidth <= document.querySelector("#items").clientWidth'));
  check('noi dung copy khong thanh HTML', (await board.run('return document.querySelectorAll("#items img[src=x]").length')) === 0);
  await board.shot('7_du_lieu_dai');
  await board.type('khongcogi'); await wait(150); await board.shot('8_khong_thay');
  await board.key('Escape', 'Escape', 0, 27); await wait(150);
  const rows = () => board.run("return document.querySelectorAll('[role=option]').length");
  const total = await rows();
  await board.key('Delete', 'Delete', 0, 46); await wait(200);
  check('Delete xoa mot muc', (await rows()) === total - 1);
  await board.shot('9_hoan_tac');
  await board.run("document.querySelector('#toast button').click()"); await wait(200);
  check('Hoan tac lay lai duoc', (await rows()) === total);
  await board.key('p', 'KeyP', 2); await wait(250); await board.shot('10_ghim_cum');
  await form.say('len_truoc'); await wait(150);
  check('dang dien form thi bang khong tu dong', await board.visible());
  await form.say('phim Ctrl+Backquote'); await wait(250); await form.say('phim Ctrl+Backquote'); await until(async () => !(await board.visible()), 'phim tat an bang');
  await form.say('phim Ctrl+Backquote'); await until(() => board.visible(), 'mo lai bang'); await wait(200); await form.say('len_truoc'); await wait(200);
  check('an roi mo lai thi form con nguyen', (await board.visible()) && await board.run("return !document.querySelector('#editor').hidden && document.querySelector('#content').value.length > 0"));
  await board.run("document.querySelector('#group').value='Mẫu trả lời'; document.querySelector('#editor').requestSubmit()"); await wait(300);
  check('ghim tu clipboard thanh cum', (await board.invoke('list_snippets', { query: 'mau tra loi' })).length === 1);
  await board.run("document.querySelector('#add').click()"); await wait(200);
  await board.run("document.querySelector('#editor').requestSubmit()"); await wait(150);
  check('noi dung trong thi bao loi, khong luu', await board.run("return !document.querySelector('.error').hidden"));
  await board.invoke('hide_board');

  // --- Doi thu muc anh ---
  const moved = path.join(work, 'anh moi'), { settings } = await setup.invoke('get_settings');
  await setup.invoke('set_settings', { settings: { ...settings, image_dir: moved } });
  const shots = await board.invoke('list_shots');
  check('doi thu muc thi anh cu di theo', shots.every((s) => fs.existsSync(path.join(moved, s.file)) && !fs.existsSync(path.join(settings.image_dir, s.file))), `${shots.length} anh`);
  for (const [name, page] of Object.entries(app.pages)) check(`khong co loi JS o ${name}`, page.errors.length === 0, page.errors.join(' | '));

  // --- Mo lai app ---
  const old = { clips: (await board.invoke('list_clips', { query: '' })).length, snippets: 1, shots: shots.length };
  app.stop(); await wait(900);
  app = await start({ exe, work, settings: null });
  const again = await app.page('board');
  const now = { clips: (await again.invoke('list_clips', { query: '' })).length, snippets: (await again.invoke('list_snippets', { query: '' })).length, shots: (await again.invoke('list_shots')).length };
  check('mo lai app con nguyen du lieu', JSON.stringify(now) === JSON.stringify(old), JSON.stringify(now));
} catch (error) { check(error.message, false); for (const [n, p] of Object.entries(app.pages)) { if (p.errors.length) console.log(n, p.errors); await p.shot(`loi_${n}`).catch(() => {}); } }
finally { app.stop(); await form.stop(); }
done();
