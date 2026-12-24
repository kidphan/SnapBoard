// Kiem ca luong that: phim tat -> khoanh vung -> ghi chu -> Copy; copy -> bang chon nhanh -> dan; dong bo.
// Dung: node scripts/kiem/luong_chinh.mjs <exe> <thu muc tam>
import fs from 'node:fs';
import path from 'node:path';
import { host, report, start, until, wait } from './may.mjs';

const [, , exe, workArg] = process.argv;
const work = path.resolve(workArg); fs.rmSync(work, { recursive: true, force: true }); fs.mkdirSync(work, { recursive: true });
const { check, done } = report();
const form = await host(work), app = await start({ exe, work });
try {
  const [capture, board] = await Promise.all([app.page('capture'), app.page('board')]);
  const { hotkey_errors: errors } = await board.invoke('get_settings');
  check('dang ky du ba phim tat', Object.keys(errors).length === 0, JSON.stringify(errors));
  await board.invoke('hide_board');
  check('cua so mau dung truoc', (await form.say('len_truoc')) === 'True');

  // --- Chup ---
  await form.say('phim Ctrl+Alt+F9');
  const shown = await until(() => capture.visible(), 'lop chup hien');
  check('phim tat mo lop chup', true, `${shown.ms} ms ke ca do tre cua script`);
  await wait(150); await capture.shot('1_chon_vung');
  const dpr = await capture.run('return devicePixelRatio');
  check('man hinh that, dung ti le', dpr === 1.5, `dpr ${dpr}, canvas ${await capture.run("return document.querySelector('#stage').width + 'x' + document.querySelector('#stage').height")}`);
  const px = (v) => v / dpr;
  await capture.drag(px(190), px(150), px(1190), px(800));
  await until(() => capture.run("return document.querySelector('#saved').textContent === 'Đã tự lưu'"), 'tu luu sau khi tha chuot');
  const [first] = await board.invoke('list_shots');
  const file = path.join(app.home, 'anh', first.file);
  check('tha chuot la co file', fs.existsSync(file), `${first.width}x${first.height}`);
  check('dung kich thuoc vung chon', first.width === 1000 && first.height === 650);
  const before = fs.statSync(file).size;

  // --- Ghi chu ---
  await capture.drag(px(900), px(620), px(560), px(330));                                                  // mui ten
  await capture.key('r', 'KeyR'); await capture.drag(px(215), px(400), px(1000), px(460));                  // khung
  await capture.key('n', 'KeyN'); await capture.click(px(1100), px(310)); await capture.click(px(1100), px(370)); // hai so buoc
  await capture.key('b', 'KeyB'); await capture.drag(px(460), px(520), px(720), px(580));                   // che mo
  await capture.key('t', 'KeyT'); await capture.click(px(800), px(640)); await wait(60);
  await capture.type('Gọi lại khách này trước 5 giờ'); await wait(60);
  await capture.shot('2_dang_go_chu');
  await capture.key('Escape', 'Escape', 0, 27);
  await capture.key('z', 'KeyZ', 2); await capture.key('y', 'KeyY', 2);
  await until(() => capture.run("return document.querySelector('#saved').textContent === 'Đã tự lưu'"), 'tu luu ghi chu');
  await capture.shot('3_ghi_chu');
  check('ghi chu tu luu vao file', fs.statSync(file).size !== before);
  await wait(2600);
  check('dang ghi chu thi chua len Drive', !fs.existsSync(path.join(app.drive, 'SnapBoard/anh', first.file)));
  await capture.key('Enter', 'Enter', 0, 13);
  await until(async () => !(await capture.visible()), 'dong lop chup');
  const pasted = await form.say('clipboard');
  check('Enter copy anh vao clipboard', pasted.startsWith('anh 1000x650'), pasted);
  check('tra lai app cu', (await form.say('dang_truoc')) === 'True');

  // --- Clipboard ---
  const clips = () => board.invoke('list_clips', { query: '' });
  const newest = async (test, what) => (await until(async () => { const [c] = await clips(); return c && test(c) && c; }, what)).value;
  await form.say('chu Kính gửi anh Đặng, em báo giá bạt 3x2 m');
  const text = await newest((c) => c.preview.startsWith('Kính gửi'), 'ghi chu vua copy');
  check('ghi lai chu vua copy', true, `nguon: ${text.source}`);
  check('anh cua chinh SnapBoard khong vao lich su', (await clips()).every((c) => c.kind !== 'image'));
  await form.say('anh'); await newest((c) => c.kind === 'image' && c.width === 320, 'ghi anh vua copy');
  await form.say(`tep ${file}`); await newest((c) => c.kind === 'files', 'ghi tep vua copy');
  const count = (await clips()).length;
  await form.say('rieng_tu MatKhau123'); await wait(400);
  check('bo qua noi dung rieng tu', (await clips()).length === count);

  // --- Bang chon nhanh va dan ---
  await board.invoke('save_snippet', { id: null, title: 'Số tài khoản', group: 'Báo giá', content: 'VCB 0071 000 999\nPHAN VAN A' });
  await form.say('len_truoc'); await form.say('xoa_o');
  await form.say('phim Ctrl+Backquote');
  const open = await until(() => board.visible(), 'bang hien');
  check('Ctrl+` mo bang', true, `${open.ms} ms`);
  await wait(250); await board.shot('4_clipboard');
  await board.type('bao gia bat'); await wait(150);
  check('tim khong dau', (await board.run("return document.querySelectorAll('[role=option]').length")) === 1);
  await board.key('Enter', 'Enter', 0, 13);
  await until(async () => (await form.say('o_chu')).startsWith('Kính gửi anh Đặng'), 'dan vao app cu');
  check('Enter dan vao app cu', true);
  await until(async () => !(await board.visible()), 'bang tu dong');
  await form.say('xoa_o'); await form.say('phim Ctrl+Backquote'); await until(() => board.visible(), 'bang hien lai');
  await board.key('Tab', 'Tab', 0, 9); await wait(200); await board.shot('5_cum_ghim');
  await board.key('1', 'Digit1', 2);
  await until(async () => (await form.say('o_chu')).includes('0071 000 999'), 'dan cum ghim');
  check('Ctrl+1 dan cum ghim', true);

  // --- Dong bo ---
  await until(() => fs.existsSync(path.join(app.drive, 'SnapBoard/anh', first.file)), 'anh len Drive sau khi dong', 9000);
  const devices = fs.readdirSync(path.join(app.drive, 'SnapBoard/thiet_bi'));
  await until(() => fs.readFileSync(path.join(app.drive, 'SnapBoard/thiet_bi', devices[0]), 'utf8').includes('0071 000 999'), 'cum ghim len Drive', 9000);
  const everything = fs.readFileSync(path.join(app.drive, 'SnapBoard/thiet_bi', devices[0]), 'utf8');
  check('anh va cum ghim len Drive', true);
  check('lich su clipboard khong len Drive', !everything.includes('Kính gửi'));

  // --- Sua tiep ---
  await form.say('phim Ctrl+Backquote'); await until(() => board.visible(), 'bang hien');
  await board.run("document.querySelector('[data-tab=shots]').click()"); await wait(400); await board.shot('6_anh_chup');
  await board.key('e', 'KeyE', 2);
  await until(() => capture.visible(), 'mo lai anh de sua'); await wait(200); await capture.shot('7_sua_tiep');
  const marks = await capture.run("return document.querySelector('#undo').disabled");
  check('mo lai anh cu', marks === true);
  await capture.key('v', 'KeyV'); await capture.key('Escape', 'Escape', 0, 27);
  await until(async () => !(await capture.visible()), 'dong');
  for (const [name, page] of Object.entries(app.pages)) check(`khong co loi JS o ${name}`, page.errors.length === 0, page.errors.join(' | '));
} catch (error) { check(error.message, false); for (const [n, p] of Object.entries(app.pages)) { if (p.errors.length) console.log(n, p.errors); await p.shot(`loi_${n}`).catch(() => {}); } }
finally { app.stop(); await form.stop(); }
done();
