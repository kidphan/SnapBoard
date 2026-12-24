// Ve net ghi chu. Toa do va kich thuoc tinh bang diem anh cua anh goc, nen man hinh va file luu ra giong het nhau.
export const COLORS = [
  { name: 'Đỏ', value: '#e11d48', ink: '#fff' },
  { name: 'Vàng', value: '#fbbf24', ink: '#1c1917' },
  { name: 'Xanh lá', value: '#15803d', ink: '#fff' },
  { name: 'Xanh dương', value: '#2563eb', ink: '#fff' },
  { name: 'Đen', value: '#18181b', ink: '#fff' },
];
const LINE = [3, 5, 8], FONT = [14, 18, 26], RADIUS = [12, 15, 21];
export const inkOf = (color) => COLORS.find((c) => c.value === color)?.ink ?? '#fff';
export const fontSize = (mark) => FONT[mark.size - 1] * mark.unit;
const lineWidth = (mark) => LINE[mark.size - 1] * mark.unit;
const radius = (mark) => RADIUS[mark.size - 1] * mark.unit;
const fontOf = (px) => `600 ${px}px "Segoe UI Variable Text", "Segoe UI", sans-serif`;
const measure = document.createElement('canvas').getContext('2d');

export function boundsOf(mark) {
  if (mark.type === 'arrow') {
    const pad = lineWidth(mark) * 2;
    return { x: Math.min(mark.x, mark.x2) - pad, y: Math.min(mark.y, mark.y2) - pad, w: Math.abs(mark.x2 - mark.x) + pad * 2, h: Math.abs(mark.y2 - mark.y) + pad * 2 };
  }
  if (mark.type === 'step') { const r = radius(mark); return { x: mark.x - r, y: mark.y - r, w: r * 2, h: r * 2 }; }
  if (mark.type === 'text') {
    const px = fontSize(mark), lines = mark.text.split('\n');
    measure.font = fontOf(px);
    return { x: mark.x, y: mark.y, w: Math.max(px, ...lines.map((l) => measure.measureText(l).width)) + px, h: lines.length * px * 1.35 + px * 0.6 };
  }
  return { x: mark.x, y: mark.y, w: mark.w, h: mark.h };
}

export function hit(mark, x, y, slack) {
  const b = boundsOf(mark);
  if (x < b.x - slack || y < b.y - slack || x > b.x + b.w + slack || y > b.y + b.h + slack) return false;
  if (mark.type === 'arrow') {
    const dx = mark.x2 - mark.x, dy = mark.y2 - mark.y;
    const t = Math.max(0, Math.min(1, ((x - mark.x) * dx + (y - mark.y) * dy) / (dx * dx + dy * dy || 1)));
    return Math.hypot(x - mark.x - t * dx, y - mark.y - t * dy) <= lineWidth(mark) * 2 + slack;
  }
  if (mark.type === 'box') {
    const edge = lineWidth(mark) + slack;
    return Math.min(x - b.x, b.x + b.w - x, y - b.y, b.y + b.h - y) <= edge;
  }
  return true;
}

export function move(mark, dx, dy) {
  mark.x += dx; mark.y += dy;
  if (mark.type === 'arrow') { mark.x2 += dx; mark.y2 += dy; }
}

/** Che mo truoc, roi moi toi cac net khac, de vung che khong phu len mui ten hay chu. */
export function drawMarks(ctx, source, marks) {
  let step = 0;
  for (const mark of marks) if (mark.type === 'blur') drawBlur(ctx, source, mark);
  for (const mark of marks) {
    if (mark.type === 'arrow') drawArrow(ctx, mark);
    else if (mark.type === 'box') drawBox(ctx, mark);
    else if (mark.type === 'text') drawText(ctx, mark);
    else if (mark.type === 'step') drawStep(ctx, mark, ++step);
  }
}

/** Moi o vuong chi con mot mau trung binh, nen chi tiet ben duoi mat that chu khong chi nhoe di. */
function drawBlur(ctx, source, { x, y, w, h, unit }) {
  if (w < 1 || h < 1) return;
  const block = 14 * unit, small = document.createElement('canvas');
  small.width = Math.max(1, Math.round(w / block)); small.height = Math.max(1, Math.round(h / block));
  const mini = small.getContext('2d');
  mini.imageSmoothingQuality = 'high';
  mini.drawImage(source, x, y, w, h, 0, 0, small.width, small.height);
  ctx.save();
  ctx.imageSmoothingEnabled = false;
  ctx.drawImage(small, x, y, w, h);
  ctx.restore();
}

/** Vien trang mong quanh net, de net thay ro tren moi nen. */
function outlined(ctx, mark, trace, fill) {
  const width = lineWidth(mark);
  ctx.save();
  ctx.lineJoin = ctx.lineCap = 'round';
  for (const [color, extra] of [['#fffffff2', 2 * mark.unit], [mark.color, 0]]) {
    ctx.strokeStyle = ctx.fillStyle = color;
    ctx.lineWidth = width + extra * 2;
    trace();
    if (fill) fill(extra * 2);
  }
  ctx.restore();
}

function drawArrow(ctx, mark) {
  const { x, y, x2, y2 } = mark, length = Math.hypot(x2 - x, y2 - y), width = lineWidth(mark);
  if (length < 1) return;
  const angle = Math.atan2(y2 - y, x2 - x), head = Math.min(width * 4.2, length * 0.7), side = head * 0.52;
  const at = (along, across) => [x2 - Math.cos(angle) * along - Math.sin(angle) * across, y2 - Math.sin(angle) * along + Math.cos(angle) * across];
  outlined(ctx, mark, () => {
    ctx.beginPath(); ctx.moveTo(x, y); ctx.lineTo(...at(head * 0.8, 0)); ctx.stroke();
  }, (extra) => {
    ctx.beginPath(); ctx.moveTo(x2, y2); ctx.lineTo(...at(head, side)); ctx.lineTo(...at(head * 0.78, 0)); ctx.lineTo(...at(head, -side)); ctx.closePath();
    ctx.lineWidth = width * 0.4 + extra; ctx.stroke(); ctx.fill();
  });
}

function drawBox(ctx, mark) {
  outlined(ctx, mark, () => { ctx.beginPath(); ctx.roundRect(mark.x, mark.y, mark.w, mark.h, 4 * mark.unit); ctx.stroke(); });
}

function drawText(ctx, mark) {
  const px = fontSize(mark), b = boundsOf(mark);
  ctx.save();
  ctx.fillStyle = mark.color;
  ctx.beginPath(); ctx.roundRect(b.x, b.y, b.w, b.h, 6 * mark.unit); ctx.fill();
  ctx.fillStyle = inkOf(mark.color); ctx.font = fontOf(px); ctx.textBaseline = 'middle';
  mark.text.split('\n').forEach((line, i) => ctx.fillText(line, b.x + px * 0.5, b.y + px * 0.3 + (i + 0.5) * px * 1.35));
  ctx.restore();
}

function drawStep(ctx, mark, number) {
  const r = radius(mark);
  ctx.save();
  ctx.fillStyle = mark.color; ctx.strokeStyle = '#fff'; ctx.lineWidth = 2 * mark.unit;
  ctx.beginPath(); ctx.arc(mark.x, mark.y, r, 0, Math.PI * 2); ctx.fill(); ctx.stroke();
  ctx.fillStyle = inkOf(mark.color); ctx.font = fontOf(r * (number > 9 ? 1 : 1.2)); ctx.textAlign = 'center'; ctx.textBaseline = 'middle';
  ctx.fillText(number, mark.x, mark.y + r * 0.06);
  ctx.restore();
}
