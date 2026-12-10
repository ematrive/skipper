/**
 * «Barra dei menu»: the widgets of this Mac (CPU, memoria, rete, disco, batteria, Claude) shown next to
 * Skipper's icon. Kept by the backend, which draws them (src-tauri/src/menubar.rs).
 */
import { invoke } from "@tauri-apps/api/core";

export type WidgetKind = "cpu" | "mem" | "net" | "disk" | "bat" | "claude";

export interface MenubarWidget {
  kind: WidgetKind;
  enabled: boolean;
  /** The small graph or icon. */
  graph: boolean;
  /** The name in small type («CPU»; for the network the ▲▼ before the numbers). At least one of the three is on. */
  name: boolean;
  /** The number. */
  value: boolean;
  /** Percent over which (under which, for the battery) the widget turns red; null: never. */
  threshold: number | null;
}

export interface MenubarSettings {
  /** In the order they appear, left to right. */
  widgets: MenubarWidget[];
  intervalS: number;
  palette: MenubarPalette;
  /** «Qualità della rete»: a ping every 10 s to the router and to 1.1.1.1. Off by default. */
  netQuality: boolean;
  /** The public address in the network panel (api.ipify.org, with the panel open). */
  publicIp: boolean;
}

/** «auto»: Skipper reads if the menu bar is light or dark; «off»: black and white. */
export type MenubarPalette = "auto" | "light" | "dark" | "off";

export interface MenubarState {
  settings: MenubarSettings;
  /** The widgets exist here (macOS). */
  available: boolean;
  /** What went wrong showing them (a widget not created, colors not available). */
  problems: string[];
  /** Where each widget is in the menu bar, as macOS reports it. */
  placed: string[];
}

export const WIDGET_LABELS: Record<WidgetKind, { label: string; hint: string; threshold?: string }> = {
  cpu: { label: "CPU", hint: "Grafico degli ultimi secondi e percentuale; nel pannello l'ultima ora (utente e sistema), ogni core, il carico e le app che usano più CPU", threshold: "Rosso oltre il" },
  mem: { label: "Memoria", hint: "Memoria usata come in Monitoraggio Attività; nel pannello l'ultima ora, pressione, swap e le app più pesanti", threshold: "Rosso oltre il" },
  net: { label: "Rete", hint: "Velocità in arrivo e in uscita; nel pannello l'ultima ora con i picchi, il traffico della sessione e gli indirizzi delle interfacce (NetBird compreso)" },
  disk: { label: "Disco", hint: "Spazio libero del disco di avvio; nel pannello lettura e scrittura nell'ultima ora e tutti i volumi", threshold: "Rosso oltre il" },
  bat: { label: "Batteria", hint: "Carica e autonomia; non compare sui Mac senza batteria", threshold: "Rosso sotto il" },
  claude: { label: "Claude", hint: "Limiti dell'abbonamento Claude (sessione di 5 ore e settimana) letti da /usage di Claude Code, che deve essere installato e collegato su questo Mac; nel pannello anche l'attività e lo stato dei servizi Anthropic. Oltre la soglia una notifica", threshold: "Avviso oltre il" },
};

/** Saved settings, for every box showing them (Barra dei menu and Attività in background are on the same page). */
export const MENUBAR_SAVED_EVENT = "connector:menubar-saved";

export const menubarApi = {
  get: () => invoke<MenubarState>("menubar_settings"),
  set: async (settings: MenubarSettings) => {
    const st = await invoke<MenubarState>("menubar_set_settings", { settings });
    window.dispatchEvent(new CustomEvent<MenubarState>(MENUBAR_SAVED_EVENT, { detail: st }));
    return st;
  },
};

/** Event from a widget's panel: where to go in Skipper. */
export const MENUBAR_OPEN_EVENT = "menubar:open";
export type MenubarTarget = "procs" | "disk" | "host" | "conns" | "blocks" | "settings" | "background";
