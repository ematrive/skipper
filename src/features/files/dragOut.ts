/**
 * Dragging remote files out to the Finder: macOS needs real files when the drag starts, so
 * the selection is first downloaded into a temporary folder (`fs_drag_dir`), then a native
 * drag of those files is started (tauri-plugin-drag) while the mouse button is still down.
 */
import { Channel, invoke } from "@tauri-apps/api/core";

/** Part of the temporary folder paths: drops of these files back on the window are ignored. */
const MARK = "/connector-drag/";

export const isDragOutPath = (p: string) => p.replace(/\\/g, "/").includes(MARK);

/** Fresh temporary folder (old ones are removed by the backend). */
export const dragTempDir = () => invoke<string>("fs_drag_dir");

export function localJoin(dir: string, name: string): string {
  const sep = dir.includes("\\") && !dir.includes("/") ? "\\" : "/";
  return dir.endsWith(sep) ? dir + name : dir + sep + name;
}

/** Drag image: a document or folder with the number of items. */
function dragImage(count: number, folder: boolean): string {
  const c = document.createElement("canvas");
  c.width = c.height = 64;
  const g = c.getContext("2d");
  if (!g) return "";
  g.fillStyle = folder ? "#0284c7" : "#e4e4e7";
  g.strokeStyle = "#52525b";
  g.lineWidth = 2;
  if (folder) {
    g.beginPath();
    g.moveTo(6, 16);
    g.lineTo(24, 16);
    g.lineTo(29, 21);
    g.lineTo(58, 21);
    g.lineTo(58, 54);
    g.lineTo(6, 54);
    g.closePath();
    g.fill();
  } else {
    g.beginPath();
    g.moveTo(16, 6);
    g.lineTo(40, 6);
    g.lineTo(50, 16);
    g.lineTo(50, 58);
    g.lineTo(16, 58);
    g.closePath();
    g.fill();
    g.stroke();
  }
  if (count > 1) {
    g.fillStyle = "#dc2626";
    g.beginPath();
    g.arc(50, 14, 12, 0, Math.PI * 2);
    g.fill();
    g.fillStyle = "#fff";
    g.font = "bold 14px sans-serif";
    g.textAlign = "center";
    g.textBaseline = "middle";
    g.fillText(count > 99 ? "99+" : String(count), 50, 15);
  }
  return c.toDataURL("image/png");
}

/** Starts the native drag of local files (must run while the mouse button is held). */
export function startNativeDrag(paths: string[], folder: boolean): Promise<void> {
  const onEvent = new Channel<unknown>();
  return invoke("plugin:drag|start_drag", { item: paths, image: dragImage(paths.length, folder), options: { mode: "copy" }, onEvent });
}
