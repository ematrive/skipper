import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
// @ts-expect-error type error without @types/node package
import process from "node:process";
import pkg from "./package.json" with { type: "json" };
const host = process.env.TAURI_DEV_HOST;

/**
 * noVNC 1.7 (desktop VNC) checks H.264 support with a top-level await in core/util/browser.js:
 * in the WKWebView of macOS the dynamic import of the chunk then resolves without the RFB class
 * («undefined is not a constructor»). The check finishes in the background instead (the export
 * is a live binding, read only when a video stream starts).
 */
const novncNoTopLevelAwait = {
  name: "novnc-no-top-level-await",
  enforce: "pre" as const,
  transform(code: string, id: string) {
    // Its logger from the same module instance, for the desktop view's connection details.
    if (id.includes("@novnc/novnc/core/rfb.js")) return { code: `${code}\nexport { initLogging as __initLogging } from "./util/logging.js";\n`, map: null };
    if (!id.includes("@novnc/novnc/core/util/browser.js")) return null;
    const from = "supportsWebCodecsH264Decode = await _checkWebCodecsH264DecodeSupport();";
    if (!code.includes(from)) throw new Error("noVNC: browser.js changed, check the top-level await patch in vite.config.ts");
    return { code: code.replace(from, "_checkWebCodecsH264DecodeSupport().then((v) => { supportsWebCodecsH264Decode = v; }, () => {});"), map: null };
  },
};

/**
 * prettier's PHP plugin is a UMD bundle that also requires `fs` and `path` (for Node, never used to
 * format): empty modules instead of Vite's «externalized for browser compatibility» warning.
 */
const phpNoNodeModules = {
  name: "php-no-node-modules",
  enforce: "pre" as const,
  resolveId(source: string, importer?: string) {
    return (source === "fs" || source === "path") && importer?.includes("@prettier/plugin-php") ? "\0php-empty-node" : null;
  },
  load(id: string) {
    return id === "\0php-empty-node" ? "export default {};" : null;
  },
};

/**
 * The RDP client (@devolutions/iron-remote-desktop-rdp, ~6 MB) has its WebAssembly inlined in one
 * JS file that cannot be split; it is loaded only when a remote desktop opens. Vite's limit is raised
 * past it and this keeps the 1000 kB warning for every other chunk.
 */
const CHUNK_LIMIT_KB = 1000;
const chunkSizeGuard = {
  name: "chunk-size-guard",
  apply: "build" as const,
  generateBundle(_: unknown, bundle: Record<string, { type: string; code?: string; fileName: string }>) {
    for (const c of Object.values(bundle)) {
      if (c.type !== "chunk" || c.fileName.includes("iron-remote-desktop-rdp")) continue;
      const kb = new TextEncoder().encode(c.code ?? "").length / 1000;
      if (kb > CHUNK_LIMIT_KB) this.warn(`${c.fileName}: ${Math.round(kb)} kB, oltre ${CHUNK_LIMIT_KB} kB (usa un import() dinamico)`);
    }
  },
} as { name: string; apply: "build"; generateBundle(this: { warn(m: string): void }, o: unknown, b: Record<string, { type: string; code?: string; fileName: string }>): void };

// https://vite.dev/config/
export default defineConfig(() => ({
  plugins: [novncNoTopLevelAwait, phpNoNodeModules, chunkSizeGuard, react(), tailwindcss()],
  // Not pre-bundled in development, so the patch above applies there too.
  optimizeDeps: { exclude: ["@novnc/novnc"] },
  define: {
    __APP_VERSION__: JSON.stringify(pkg.version),
  },
  // Desktop app loaded from disk: the startup chunk (React and the app shell, ~810 kB; keep CodeMirror out of it: lazyView) and prettier's
  // TypeScript plugin (~890 kB, loaded only to format TS) are fine; the heavy views are lazy (src/features/views.ts).
  // The RDP client is checked apart (chunkSizeGuard).
  build: { chunkSizeWarningLimit: 6500 },

  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  //
  // 1. prevent Vite from obscuring rust errors
  clearScreen: false,
  // 2. tauri expects a fixed port, fail if that port is not available
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      // 3. tell Vite to ignore watching `src-tauri`
      ignored: ["**/src-tauri/**"],
    },
  },
}));
