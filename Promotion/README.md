# terminal-code 宣传页

`terminal-code` 的局域网宣传页，放在 `Promotion/` 目录下。

## 文件

| 文件 | 说明 |
| --- | --- |
| `index.html` | 宣传页主页面（One Dark 终端美学，单文件 HTML） |
| `style.css` | 样式：终端配色、卡片、终端模拟界面、响应式 |
| `app.js` | 轻量交互：导航背景、打字机命令行、进入视口淡入 |
| `serve.js` | 局域网静态服务器（纯 Node，零依赖） |

## 启动（局域网访问）

```powershell
cd E:\DevingApps\TerminalCode\Promotion
node serve.js            # 默认端口 8188
node serve.js 9000       # 自定义端口
```

启动后会在终端打印本机与局域网访问地址：

```
本机访问   http://localhost:8188
局域网访问 http://192.168.31.62:8188   ← 局域网内其他设备用这个
```

> 局域网内其他电脑 / 手机连同一个 Wi-Fi，直接打开 `http://192.168.31.62:8188` 即可。
> 若无法访问，检查 Windows 防火墙是否放行 Node.js（或端口 8188）。

## 说明

- 服务器绑定 `0.0.0.0`，对局域网开放；仅提供静态文件，无后端逻辑。
- 关掉终端（Ctrl+C）即停止服务，不会常驻后台。
- 若未启动服务器，直接用浏览器打开 `index.html` 文件也能预览（但无法局域网访问，因为 `file://` 不走网络）。
