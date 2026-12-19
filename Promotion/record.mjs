// terminal-code 宣传视频 · Playwright 逐帧截图
// 用法：
//   node record.mjs              # 渲染 1800 帧（60fps × 180s）到 frames/
//   node record.mjs 100 200      # 只渲染第 100..200 帧
//   node record.mjs --check 60   # 只检查第 60 帧，用于快速验证
//
// 前置：npm i playwright  （或 pnpm add playwright）
// 需要浏览器：npx playwright install chromium
import { chromium } from 'playwright';
import { mkdirSync, existsSync } from 'fs';
import path from 'path';

const FPS = 60;
const DUR = 180;
const TOTAL = FPS * DUR;          // 1800
const OUT = 'frames';
const VIEW_W = 1920, VIEW_H = 1080;
const URL_BASE = process.env.VIDEO_URL || 'http://127.0.0.1:8188/video.html';

// 参数：起始帧、结束帧
let f0 = 0, f1 = TOTAL;
let checkOnly = false, checkFrame = null;
for (let i = 2; i < process.argv.length; i++) {
  const a = process.argv[i];
  if (a === '--check') { checkOnly = true; checkFrame = parseInt(process.argv[++i], 10); }
  else if (!f1 && /^\d+$/.test(a)) { f0 = parseInt(a, 10); }
  else if (/^\d+$/.test(a)) { f1 = parseInt(a, 10); }
}

mkdirSync(OUT, { recursive: true });

const browser = await chromium.launch();
const page = await browser.newPage({
  viewport: { width: VIEW_W, height: VIEW_H },
  deviceScaleFactor: 1,
});

async function snap(frameIdx) {
  const t = frameIdx / FPS;
  const url = URL_BASE + '?t=' + t.toFixed(3);
  await page.goto(url, { waitUntil: 'networkidle' });
  // 等一帧稳定
  await page.waitForTimeout(60);
  const file = path.join(OUT, String(frameIdx).padStart(5, '0') + '.png');
  await page.screenshot({ path: file });
  return t;
}

if (checkOnly) {
  const t = await snap(checkFrame);
  console.log('frame ' + checkFrame + ' @ t=' + t.toFixed(3) + 's -> ' + path.join(OUT, String(checkFrame).padStart(5,'0')+'.png'));
} else {
  const fEnd = Math.min(f1, TOTAL);
  console.log('rendering frames ' + f0 + '..' + fEnd + ' (' + (fEnd - f0) + ' frames)');
  for (let f = f0; f <= fEnd; f++) {
    await snap(f);
    if (f % 300 === 0) console.log('  ' + f + '/' + fEnd + '  (t=' + (f/FPS).toFixed(0) + 's)');
  }
  console.log('done. ' + (fEnd - f0 + 1) + ' frames -> ' + OUT);
}

await browser.close();
