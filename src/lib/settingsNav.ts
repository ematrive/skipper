/**
 * Opening Impostazioni at a category (from a menu bar widget's menu). Kept out of SettingsView,
 * which is loaded only when the page opens.
 */
let pending: string | null = null;
export const SETTINGS_GOTO_EVENT = "connector:settings-goto";

export function gotoSettingsCat(id: string) {
  pending = id;
  window.dispatchEvent(new CustomEvent(SETTINGS_GOTO_EVENT));
}

/** The category asked, once. */
export function takeSettingsCat(): string | null {
  const id = pending;
  pending = null;
  return id;
}
