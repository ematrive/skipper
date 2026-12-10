/** Terminal colour schemes (Impostazioni → Terminale): full 16-colour ANSI palettes. */
import type { ITheme } from "@xterm/xterm";

/** Follows the app: these two when the scheme is «Automatico». */
export const AUTO_DARK: ITheme = {
  background: "#18181b",
  foreground: "#e4e4e7",
  cursor: "#38bdf8",
  selectionBackground: "#38bdf855",
  black: "#27272a",
  red: "#f87171",
  green: "#4ade80",
  yellow: "#facc15",
  blue: "#60a5fa",
  magenta: "#c084fc",
  cyan: "#22d3ee",
  white: "#d4d4d8",
  brightBlack: "#71717a",
  brightRed: "#fca5a5",
  brightGreen: "#86efac",
  brightYellow: "#fde047",
  brightBlue: "#93c5fd",
  brightMagenta: "#d8b4fe",
  brightCyan: "#67e8f9",
  brightWhite: "#fafafa",
};
export const AUTO_LIGHT: ITheme = {
  background: "#ffffff",
  foreground: "#27272a",
  cursor: "#0284c7",
  selectionBackground: "#0284c733",
  black: "#3f3f46",
  red: "#dc2626",
  green: "#16a34a",
  yellow: "#a16207",
  blue: "#2563eb",
  magenta: "#9333ea",
  cyan: "#0e7490",
  white: "#a1a1aa",
  brightBlack: "#71717a",
  brightRed: "#ef4444",
  brightGreen: "#22c55e",
  brightYellow: "#ca8a04",
  brightBlue: "#3b82f6",
  brightMagenta: "#a855f7",
  brightCyan: "#0891b2",
  brightWhite: "#52525b",
};

const ansi = (bg: string, fg: string, cursor: string, sel: string, c: string[]): ITheme => ({
  background: bg,
  foreground: fg,
  cursor,
  selectionBackground: sel,
  black: c[0],
  red: c[1],
  green: c[2],
  yellow: c[3],
  blue: c[4],
  magenta: c[5],
  cyan: c[6],
  white: c[7],
  brightBlack: c[8],
  brightRed: c[9],
  brightGreen: c[10],
  brightYellow: c[11],
  brightBlue: c[12],
  brightMagenta: c[13],
  brightCyan: c[14],
  brightWhite: c[15],
});

export const TERM_THEMES: Record<string, { label: string; dark: boolean; theme: ITheme }> = {
  "solarized-dark": {
    label: "Solarized scuro",
    dark: true,
    theme: ansi("#002b36", "#839496", "#93a1a1", "#073642cc", ["#073642", "#dc322f", "#859900", "#b58900", "#268bd2", "#d33682", "#2aa198", "#eee8d5", "#586e75", "#cb4b16", "#859900", "#b58900", "#268bd2", "#6c71c4", "#2aa198", "#fdf6e3"]),
  },
  "solarized-light": {
    label: "Solarized chiaro",
    dark: false,
    theme: ansi("#fdf6e3", "#657b83", "#586e75", "#eee8d5cc", ["#073642", "#dc322f", "#859900", "#b58900", "#268bd2", "#d33682", "#2aa198", "#eee8d5", "#586e75", "#cb4b16", "#859900", "#b58900", "#268bd2", "#6c71c4", "#2aa198", "#002b36"]),
  },
  dracula: {
    label: "Dracula",
    dark: true,
    theme: ansi("#282a36", "#f8f8f2", "#f8f8f2", "#44475a", ["#21222c", "#ff5555", "#50fa7b", "#f1fa8c", "#bd93f9", "#ff79c6", "#8be9fd", "#f8f8f2", "#6272a4", "#ff6e6e", "#69ff94", "#ffffa5", "#d6acff", "#ff92df", "#a4ffff", "#ffffff"]),
  },
  "one-dark": {
    label: "One Dark",
    dark: true,
    theme: ansi("#282c34", "#abb2bf", "#528bff", "#3e4451", ["#282c34", "#e06c75", "#98c379", "#e5c07b", "#61afef", "#c678dd", "#56b6c2", "#abb2bf", "#5c6370", "#e06c75", "#98c379", "#e5c07b", "#61afef", "#c678dd", "#56b6c2", "#ffffff"]),
  },
  nord: {
    label: "Nord",
    dark: true,
    theme: ansi("#2e3440", "#d8dee9", "#d8dee9", "#434c5ecc", ["#3b4252", "#bf616a", "#a3be8c", "#ebcb8b", "#81a1c1", "#b48ead", "#88c0d0", "#e5e9f0", "#4c566a", "#bf616a", "#a3be8c", "#ebcb8b", "#81a1c1", "#b48ead", "#8fbcbb", "#eceff4"]),
  },
  "github-light": {
    label: "GitHub chiaro",
    dark: false,
    theme: ansi("#ffffff", "#1f2328", "#0969da", "#0969da33", ["#24292f", "#cf222e", "#116329", "#4d2d00", "#0969da", "#8250df", "#1b7c83", "#6e7781", "#57606a", "#a40e26", "#1a7f37", "#633c01", "#218bff", "#a475f9", "#3192aa", "#8c959f"]),
  },
  "github-dark": {
    label: "GitHub scuro",
    dark: true,
    theme: ansi("#0d1117", "#e6edf3", "#2f81f7", "#264f78", ["#484f58", "#ff7b72", "#3fb950", "#d29922", "#58a6ff", "#bc8cff", "#39c5cf", "#b1bac4", "#6e7681", "#ffa198", "#56d364", "#e3b341", "#79c0ff", "#d2a8ff", "#56d4dd", "#ffffff"]),
  },
};

/** Scheme for the current settings and app theme. */
export function termTheme(key: string, appDark: boolean): ITheme {
  return TERM_THEMES[key]?.theme ?? (appDark ? AUTO_DARK : AUTO_LIGHT);
}
