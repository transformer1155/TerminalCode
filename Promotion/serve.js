// terminal-code 宣传页 · 局域网静态服务器（纯 Node，零依赖）
// 用法：  node serve.js [端口]
// 默认端口 8188；浏览器打开 http://本机IP:端口
'use strict';

const http = require('http');
const fs = require('fs');
const path = require('path');
const os = require('os');

const PORT = parseInt(process.argv[2] || '8188', 10);
const ROOT = __dirname;

// 允许访问的文件白名单（防止任意读取）
const MIME = {
  '.html': 'text/html; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.js': 'application/javascript; charset=utf-8',
  '.png': 'image/png',
  '.jpg': 'image/jpeg',
  '.jpeg': 'image/jpeg',
  '.svg': 'image/svg+xml',
  '.ico': 'image/x-icon',
  '.webp': 'image/webp',
  '.json': 'application/json; charset=utf-8',
};

// 本机所有 IPv4 局域网地址
function lanIPs() {
  const out = [];
  const ifaces = os.networkInterfaces();
  for (const name of Object.keys(ifaces)) {
    for (const iface of ifaces[name] || []) {
      if (iface.family === 'IPv4' && !iface.internal) out.push(iface.address);
    }
  }
  return out;
}

const server = http.createServer((req, res) => {
  let urlPath = decodeURIComponent((req.url || '/').split('?')[0]);
  if (urlPath === '/') urlPath = '/index.html';

  // 规整为 ROOT 内的绝对路径并做越界防护
  const filePath = path.join(ROOT, path.normalize(urlPath));
  if (!filePath.startsWith(ROOT)) {
    res.writeHead(403); res.end('Forbidden'); return;
  }

  fs.stat(filePath, (err, st) => {
    if (err || !st.isFile()) {
      res.writeHead(404, { 'Content-Type': 'text/plain; charset=utf-8' });
      res.end('404 Not Found');
      return;
    }
    const ext = path.extname(filePath).toLowerCase();
    const type = MIME[ext] || 'application/octet-stream';
    res.writeHead(200, { 'Content-Type': type });
    fs.createReadStream(filePath).pipe(res);
  });
});

server.listen(PORT, '0.0.0.0', () => {
  console.log('');
  console.log('  ❯_  terminal-code 宣传页已启动');
  console.log('  ' + '-'.repeat(46));
  const ips = lanIPs();
  console.log('   本机访问   http://localhost:' + PORT);
  ips.forEach((ip, i) => {
    if (i === 0) console.log('   局域网访问 http://' + ip + ':' + PORT);
    else console.log('              http://' + ip + ':' + PORT);
  });
  if (ips.length === 0) console.log('   （未检测到局域网地址，请用本机 IP 访问）');
  console.log('  ' + '-'.repeat(46));
  console.log('  按 Ctrl+C 停止');
  console.log('');
});
