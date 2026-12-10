/** The part of noVNC's RFB (@novnc/novnc, no types of its own) used by the desktop view. */
declare module "@novnc/novnc" {
  /** noVNC's logger, exported by the patch in vite.config.ts: the level binds console.* as they are then. */
  export function __initLogging(level?: "debug" | "info" | "warn" | "error" | "none"): void;
  export default class RFB extends EventTarget {
    constructor(target: HTMLElement, urlOrChannel: string | WebSocket, options?: { wsProtocols?: string[]; shared?: boolean; credentials?: { username?: string; password?: string } });
    scaleViewport: boolean;
    clipViewport: boolean;
    resizeSession: boolean;
    viewOnly: boolean;
    background: string;
    focusOnClick: boolean;
    disconnect(): void;
    sendCredentials(c: { username?: string; password?: string; target?: string }): void;
    sendCtrlAltDel(): void;
    clipboardPasteFrom(text: string): void;
    focus(): void;
    approveServer(): void;
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    addEventListener(type: string, listener: (e: CustomEvent<any>) => void): void;
  }
}

