// Draws page.html in Electron with software rasterisation (as CodeTracer's story-parity harness
// does) and writes a PNG plus every character's position (Range rects) as JSON.
//   node capture.mjs <dir holding page.html as index.html and fonts/> <out.png> <scale>
import { createRequire } from "node:module";
import { createServer } from "node:http";
import { readFileSync, writeFileSync, mkdtempSync, existsSync } from "node:fs";
import { join, extname } from "node:path";
import { tmpdir } from "node:os";
import { execFileSync } from "node:child_process";
const require = createRequire(import.meta.url);
const { _electron } = require("playwright");
const [www, out, scale] = [process.argv[2], process.argv[3], Number(process.argv[4] || "1")];
const T = {".html":"text/html",".ttf":"font/ttf",".woff2":"font/woff2"};
const server = createServer((q, r) => { const f = join(www, new URL(q.url,"http://x").pathname);
  if (!existsSync(f)) { r.writeHead(404); r.end(); return; }
  r.writeHead(200, {"content-type": T[extname(f)] || "application/octet-stream"}); r.end(readFileSync(f)); });
await new Promise(ok => server.listen(0, "127.0.0.1", ok));
const url = `http://127.0.0.1:${server.address().port}/index.html`;
const appDir = mkdtempSync(join(tmpdir(), "ztx-electron-"));
writeFileSync(join(appDir, "package.json"), JSON.stringify({ name: "ztx", main: "main.js" }));
writeFileSync(join(appDir, "main.js"), `const { app, BrowserWindow } = require("electron");
app.whenReady().then(() => { const w = new BrowserWindow({ width: 640, height: 80, useContentSize: true, frame: false, resizable: false, backgroundColor: "#000000", show: true }); w.loadURL(${JSON.stringify(url)}); });`);
const electron = execFileSync("bash", ["-c", "command -v electron"]).toString().trim();
const app = await _electron.launch({ executablePath: electron, args: [appDir, "--no-sandbox", "--disable-gpu", "--disable-gpu-compositing", "--disable-dev-shm-usage", `--force-device-scale-factor=${scale}`] });
const page = await app.firstWindow();
await page.waitForLoadState("load");
await page.evaluate(() => document.fonts.ready);
await page.evaluate(() => new Promise(ok => requestAnimationFrame(() => requestAnimationFrame(ok))));
const info = await page.evaluate(() => ({ ver: navigator.userAgent, fonts: [...document.fonts].map(f => f.family + ":" + f.status),
  lines: [...document.querySelectorAll("div")].map(d => { const t = d.firstChild; const xs = [];
    for (let i = 0; i < t.length; i++) { const r = document.createRange(); r.setStart(t, i); r.setEnd(t, i + 1); const b = r.getBoundingClientRect(); xs.push([t.data[i], b.x, b.y, b.width, b.height]); }
    return { cls: d.className, xs }; }) }));
writeFileSync(out.replace(/\.png$/, ".json"), JSON.stringify(info));
await page.screenshot({ path: out, scale: "device" });
await app.close(); server.close(); process.exit(0);
