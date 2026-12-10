// Regenerates every app icon (macOS .icns, Windows .ico, PNGs) from src-tauri/icons/icon.svg.
//   pnpm icons        (first time: pnpm exec playwright install chromium)
import { chromium } from "playwright";
import { readFileSync, writeFileSync, mkdtempSync, rmSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const svg = readFileSync(path.join(root, "src-tauri/icons/icon.svg"), "utf8");
const tmp = mkdtempSync(path.join(tmpdir(), "connector-icon-"));
const png = path.join(tmp, "icon-1024.png");

// Render the SVG at 1024×1024 with a transparent background.
const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 1024, height: 1024 }, deviceScaleFactor: 1 });
await page.setContent(`<html><body style="margin:0;background:transparent">${svg}</body></html>`);
writeFileSync(png, await page.screenshot({ omitBackground: true, clip: { x: 0, y: 0, width: 1024, height: 1024 } }));
await browser.close();

// `tauri icon` writes all the sizes into src-tauri/icons.
execFileSync("pnpm", ["exec", "tauri", "icon", png, "-o", path.join(root, "src-tauri/icons")], { stdio: "inherit", cwd: root });
rmSync(tmp, { recursive: true, force: true });
// Desktop only: drop the mobile icon sets that `tauri icon` always creates.
for (const d of ["android", "ios"]) rmSync(path.join(root, "src-tauri/icons", d), { recursive: true, force: true });
