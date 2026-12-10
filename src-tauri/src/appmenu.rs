//! Skipper's macOS menu bar: Skipper · File · Modifica · Vista · Vai · Finestra · Aiuto.
//!
//! A shortcut in a native menu is taken by macOS before the page, everywhere (web pages, editors,
//! terminals): only the keys Skipper already uses everywhere have one here (⌘, ⌘⇧N ⌘⇧H ⌘\
//! ⌘⌥← ⌘⌥→ F1, and ⌥⇧⌘V «Incolla e mantieni lo stile», as in every Mac app; ⌘A «Seleziona tutto»
//! is handed to the interface first, which gives it to the editor or to the keyboard's owner). ⌘K ⌘B ⌘J stay with the page (in a site's field they are the site's: link, bold),
//! ⌘= ⌘− ⌘0 with File, the editor and Desktop remoto (their own zoom): those items have no key.
//!
//! Without «Close Window ⌘W», so ⌘W reaches the page (in Testi it closes the tab, as in Sublime
//! Text). Each choice goes to the window in front as `menu:action` (the interface does it);
//! «Nuova finestra» is done here (windows.rs).

use tauri::menu::{AboutMetadata, Menu, MenuItem, PredefinedMenuItem as P, Submenu};
use tauri::{AppHandle, Emitter, Manager, Wry};

pub const ACTION_EVENT: &str = "menu:action";
const WINDOW_MENU: &str = "window-menu";
const HELP_MENU: &str = "help-menu";
const PREFIX: &str = "act:";

fn item(h: &AppHandle, action: &str, text: &str, key: Option<&str>) -> tauri::Result<MenuItem<Wry>> {
    MenuItem::with_id(h, format!("{PREFIX}{action}"), text, true, key)
}

/// Built on every platform so it is type-checked, used on macOS only.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn build(h: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let info = h.package_info();
    let about = AboutMetadata { name: Some(info.name.clone()), version: Some(info.version.to_string()), copyright: h.config().bundle.copyright.clone(), ..Default::default() };
    let app_menu = Submenu::with_items(
        h,
        info.name.clone(),
        true,
        &[
            &P::about(h, Some("Informazioni su Skipper"), Some(about))?,
            &P::separator(h)?,
            &item(h, "settings", "Impostazioni…", Some("CmdOrCtrl+,"))?,
            &item(h, "check-update", "Cerca aggiornamenti…", None)?,
            &P::separator(h)?,
            &P::services(h, Some("Servizi"))?,
            &P::separator(h)?,
            &P::hide(h, Some("Nascondi Skipper"))?,
            &P::hide_others(h, Some("Nascondi altre"))?,
            &P::show_all(h, Some("Mostra tutte"))?,
            &P::separator(h)?,
            &P::quit(h, Some("Esci da Skipper"))?,
        ],
    )?;
    let file = Submenu::with_items(
        h,
        "File",
        true,
        &[
            &MenuItem::with_id(h, "new-window", "Nuova finestra", true, Some("CmdOrCtrl+Shift+N"))?,
            &P::separator(h)?,
            &item(h, "new-server", "Nuovo server…", None)?,
            &item(h, "new-resource", "Nuova risorsa sul server in primo piano…", None)?,
            &item(h, "new-web", "Nuova pagina web…", None)?,
            &P::separator(h)?,
            &item(h, "new-note", "Nuova nota", None)?,
            &item(h, "new-text", "Nuovo testo", None)?,
        ],
    )?;
    let edit = Submenu::with_items(
        h,
        "Modifica",
        true,
        &[
            &P::undo(h, Some("Annulla"))?,
            &P::redo(h, Some("Ripeti"))?,
            &P::separator(h)?,
            &P::cut(h, Some("Taglia"))?,
            &P::copy(h, Some("Copia"))?,
            &P::paste(h, Some("Incolla"))?,
            &item(h, "paste-plain", "Incolla e mantieni lo stile", Some("CmdOrCtrl+Alt+Shift+V"))?,
            &item(h, "select-all", "Seleziona tutto", Some("CmdOrCtrl+A"))?,
            &P::separator(h)?,
            &item(h, "palette", "Cerca e apri… (⌘K)", None)?,
        ],
    )?;
    let theme = Submenu::with_items(h, "Tema", true, &[&item(h, "theme-light", "Chiaro", None)?, &item(h, "theme-dark", "Scuro", None)?, &item(h, "theme-system", "Come il Mac", None)?])?;
    let view = Submenu::with_items(
        h,
        "Vista",
        true,
        &[
            &item(h, "sidebar", "Mostra o nascondi la barra laterale (⌘B)", None)?,
            &item(h, "assistant", "Assistente (⌘J)", None)?,
            &P::separator(h)?,
            &theme,
            &P::separator(h)?,
            &item(h, "zoom-in", "Ingrandisci", None)?,
            &item(h, "zoom-out", "Rimpicciolisci", None)?,
            &item(h, "zoom-reset", "Dimensione normale", None)?,
            &P::separator(h)?,
            &P::fullscreen(h, Some("Schermo intero"))?,
        ],
    )?;
    let go = Submenu::with_items(
        h,
        "Vai",
        true,
        &[
            &item(h, "home", "Home", Some("CmdOrCtrl+Shift+H"))?,
            &item(h, "back", "Indietro (⌘[)", None)?,
            &P::separator(h)?,
            &item(h, "dashboard", "Dashboard", None)?,
            &item(h, "local", "Questo Mac", None)?,
            &item(h, "notes", "Note", None)?,
            &item(h, "passwords", "Password", None)?,
            &P::separator(h)?,
            &item(h, "other-side", "Altro lato della vista affiancata", Some("CmdOrCtrl+\\"))?,
            &item(h, "tab-prev", "Linguetta precedente a destra", Some("CmdOrCtrl+Alt+Left"))?,
            &item(h, "tab-next", "Linguetta successiva a destra", Some("CmdOrCtrl+Alt+Right"))?,
        ],
    )?;
    let window = Submenu::with_id_and_items(h, WINDOW_MENU, "Finestra", true, &[&P::minimize(h, Some("Contrai"))?, &P::maximize(h, Some("Ridimensiona"))?, &P::separator(h)?])?;
    let help = Submenu::with_id_and_items(
        h,
        HELP_MENU,
        "Aiuto",
        true,
        &[
            &item(h, "help", "Guida di Skipper", Some("F1"))?,
            &item(h, "whats-new", "Novità", None)?,
            &item(h, "tour", "Tutorial delle novità", None)?,
            &P::separator(h)?,
            &item(h, "export-log", "Esporta i log di diagnostica…", None)?,
        ],
    )?;
    Menu::with_items(h, &[&app_menu, &file, &edit, &view, &go, &window, &help])
}

/// After the menu is installed (not before: macOS needs the menus of the menu bar in place):
/// «Finestra» gets the list of the open windows, «Aiuto» the search of the menus.
#[cfg(target_os = "macos")]
pub fn register_special(app: &AppHandle) {
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(menu) = app2.menu() else { return };
        if let Some(tauri::menu::MenuItemKind::Submenu(s)) = menu.get(WINDOW_MENU) {
            let _ = s.set_as_windows_menu_for_nsapp();
        }
        if let Some(tauri::menu::MenuItemKind::Submenu(s)) = menu.get(HELP_MENU) {
            let _ = s.set_as_help_menu_for_nsapp();
        }
        log::debug!("menu: Finestra e Aiuto registrati presso macOS");
    });
}

/// A choice in the menu: «Nuova finestra» here, the others to the window in front (the main one
/// if none is: brought forward).
pub fn on_event(app: &AppHandle, id: &str) {
    if id == "new-window" {
        if let Err(e) = crate::windows::new_window(app) {
            log::warn!("nuova finestra non aperta: {e}");
        }
        return;
    }
    let Some(action) = id.strip_prefix(PREFIX) else { return };
    // `windows()`, not `webview_windows()`: a window with web pages beside (child webviews) is no
    // longer a «webview window» for Tauri, and ⌘A went to AppKit's `selectAll:` as if no window were in front.
    let front = app.windows().into_values().find(|w| crate::windows::is_app_window(w.label()) && w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false));
    // ⌘A in a window that is not Skipper's (an open/save dialog): to its field, as before.
    #[cfg(target_os = "macos")]
    if action == "select-all" && front.is_none() {
        return send_action(app, objc2::sel!(selectAll:), "seleziona tutto");
    }
    let target = match front {
        Some(w) => w.label().to_string(),
        None => {
            crate::monitor::show_main(app);
            crate::windows::MAIN.to_string()
        }
    };
    log::debug!("menu: {action} → {target}");
    let _ = app.emit_to(target.as_str(), ACTION_EVENT, action);
    // The keyboard may be in a web page: bringing the window forward would take it away.
    if action == "paste-plain" || action == "select-all" {
        return;
    }
    let _ = app.get_window(&target).map(|w| w.set_focus());
}

/// «Incolla e mantieni lo stile» where the keyboard is: a web page (its WKWebView), a field of
/// Skipper, the terminal. AppKit's `pasteAsPlainText:` to the first responder, as Safari's menu
/// does. The editors (CodeMirror) are done by the interface (its paste would be re-indented).
#[tauri::command]
pub fn paste_plain_native(app: AppHandle) {
    #[cfg(target_os = "macos")]
    send_action(&app, objc2::sel!(pasteAsPlainText:), "incolla e mantieni lo stile");
    #[cfg(not(target_os = "macos"))]
    let _ = app;
}

/// «Seleziona tutto» (⌘A) where the keyboard is and nobody in the interface took it: a web page,
/// a field, text. Not the predefined item: its `selectAll:` reaches CodeMirror as a native
/// selection of the drawn lines only (the editors are done by the interface, `lib/selectAll.ts`).
#[tauri::command]
pub fn select_all_native(app: AppHandle) {
    #[cfg(target_os = "macos")]
    send_action(&app, objc2::sel!(selectAll:), "seleziona tutto");
    #[cfg(not(target_os = "macos"))]
    let _ = app;
}

/// An AppKit action to the first responder, as a menu item with that selector does.
#[cfg(target_os = "macos")]
fn send_action(app: &AppHandle, action: objc2::runtime::Sel, what: &'static str) {
    let _ = app.run_on_main_thread(move || {
        use objc2::runtime::AnyObject;
        use objc2::{msg_send, MainThreadMarker};
        use objc2_app_kit::NSApplication;
        let Some(mtm) = MainThreadMarker::new() else { return };
        let ns = NSApplication::sharedApplication(mtm);
        let none: Option<&AnyObject> = None;
        let done: bool = unsafe { msg_send![&*ns, sendAction: action, to: none, from: none] };
        if !done {
            log::debug!("menu: {what}, nessuno lo accetta");
        }
    });
}
