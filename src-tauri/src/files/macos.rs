//! The Finder's actions in the right-click menu of the Mac's files («Questo Mac» → File): «Apri con»
//! (apps that can open a file, with their icons), «Mostra nel Finder», «Anteprima rapida»,
//! «Duplica» and «Comprimi». Only for the local file system: the paths are the Mac's.
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;

use serde::Serialize;
use tokio::process::Command;

use crate::error::{AppError, CmdResult};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenWithApp {
    pub name: String,
    /// The .app bundle.
    pub path: String,
    /// `data:image/png;base64,…`, when the icon could be converted.
    pub icon: Option<String>,
    /// The app a double click in the Finder uses.
    pub default: bool,
}

/// `open`, `ditto`, `cp`…: an error with what the command wrote, in Italian when it is ours.
async fn run(cmd: &mut Command, what: &str) -> CmdResult<()> {
    let out = cmd.stdin(Stdio::null()).output().await.map_err(|e| AppError::other(format!("{what}: {e}")))?;
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
    Err(AppError::other(if err.is_empty() { format!("{what}: non riuscito") } else { format!("{what}: {err}") }))
}

fn check_paths(paths: &[String]) -> CmdResult<()> {
    if paths.is_empty() {
        return Err(AppError::other("nessun file"));
    }
    if let Some(p) = paths.iter().find(|p| !p.starts_with('/')) {
        return Err(AppError::other(format!("percorso non valido: {p}")));
    }
    Ok(())
}

/// The apps that can open `path`, the default one first, then by name.
#[tauri::command]
pub async fn local_open_with_apps(path: String) -> CmdResult<Vec<OpenWithApp>> {
    check_paths(std::slice::from_ref(&path))?;
    tauri::async_runtime::spawn_blocking(move || apps_for(&path)).await.map_err(|e| AppError::other(e.to_string()))
}

#[cfg(target_os = "macos")]
fn apps_for(path: &str) -> Vec<OpenWithApp> {
    use objc2::runtime::NSObjectProtocol;
    use objc2::sel;
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::{NSFileManager, NSString, NSURL};

    objc2::rc::autoreleasepool(|_| {
        let ws = NSWorkspace::sharedWorkspace();
        let url = NSURL::fileURLWithPath(&NSString::from_str(path));
        let default_url = ws.URLForApplicationToOpenURL(&url);
        let default = default_url.as_ref().and_then(|u| u.path()).map(|p| p.to_string());
        // The full list is macOS 12+; on macOS 11 only the default app.
        let urls: Vec<_> = if ws.respondsToSelector(sel!(URLsForApplicationsToOpenURL:)) { ws.URLsForApplicationsToOpenURL(&url).iter().collect() } else { default_url.into_iter().collect() };
        let fm = NSFileManager::defaultManager();
        let mut apps: Vec<OpenWithApp> = Vec::new();
        for u in urls {
            let Some(p) = u.path().map(|p| p.to_string()) else { continue };
            if apps.iter().any(|a| a.path == p) {
                continue;
            }
            let name = fm.displayNameAtPath(&NSString::from_str(&p)).to_string();
            let name = name.strip_suffix(".app").unwrap_or(&name).to_string();
            apps.push(OpenWithApp { default: default.as_deref() == Some(p.as_str()), icon: icon_of(&p), name, path: p });
        }
        sort_apps(&mut apps);
        apps
    })
}

#[cfg(not(target_os = "macos"))]
fn apps_for(_path: &str) -> Vec<OpenWithApp> {
    Vec::new()
}

#[cfg(any(target_os = "macos", test))]
fn sort_apps(apps: &mut [OpenWithApp]) {
    apps.sort_by(|a, b| b.default.cmp(&a.default).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
}

/// The app's icon as a small PNG (the representation closest to 64 px, for the Retina menu),
/// remembered for the next menus.
#[cfg(target_os = "macos")]
fn icon_of(app: &str) -> Option<String> {
    use base64::Engine;
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSWorkspace};
    use objc2_foundation::{NSDictionary, NSString};

    static CACHE: Mutex<Vec<(String, Option<String>)>> = Mutex::new(Vec::new());
    if let Some((_, icon)) = CACHE.lock().ok()?.iter().find(|(p, _)| p == app) {
        return icon.clone();
    }
    let icon = objc2::rc::autoreleasepool(|_| {
        let img = NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(app));
        let tiff = img.TIFFRepresentation()?;
        let reps = NSBitmapImageRep::imageRepsWithData(&tiff);
        let rep = reps.iter().filter_map(|r| r.downcast::<NSBitmapImageRep>().ok()).min_by_key(|r| (r.pixelsWide() - 64).abs())?;
        let png = unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }?;
        Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png.to_vec())))
    });
    if let Ok(mut c) = CACHE.lock() {
        c.push((app.to_string(), icon.clone()));
    }
    icon
}

/// Opens the files with the default app, or with `app` (a .app bundle or an app's name).
#[tauri::command]
pub async fn local_open(paths: Vec<String>, app: Option<String>) -> CmdResult<()> {
    check_paths(&paths)?;
    let mut cmd = Command::new("open");
    if let Some(app) = app.filter(|a| !a.is_empty()) {
        cmd.arg("-a").arg(app);
    }
    // No «--»: every path starts with «/» (check_paths), so none looks like an option.
    run(cmd.args(&paths), "Apertura").await
}

/// Shows the items selected in a Finder window (`open -R` takes several, unlike the opener plugin).
#[tauri::command]
pub async fn local_reveal(paths: Vec<String>) -> CmdResult<()> {
    check_paths(&paths)?;
    run(Command::new("open").arg("-R").args(&paths), "Mostra nel Finder").await
}

/// The Quick Look of the Finder, in its own window (`qlmanage -p`); a new preview closes the previous one.
#[tauri::command]
pub async fn local_quicklook(path: String) -> CmdResult<()> {
    check_paths(std::slice::from_ref(&path))?;
    static LAST: Mutex<Option<std::process::Child>> = Mutex::new(None);
    let child = std::process::Command::new("qlmanage")
        .arg("-p")
        .arg(&path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| AppError::other(format!("Anteprima rapida: {e}")))?;
    if let Ok(mut last) = LAST.lock()
        && let Some(mut old) = last.replace(child)
    {
        let _ = old.kill();
        let _ = old.wait();
    }
    Ok(())
}

/// Splits «nome.ext» into («nome», «.ext»); folders, dotfiles and names without a dot have no extension.
fn split_ext(name: &str, dir: bool) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if !dir && i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    }
}

/// The first free name in `dir`: «stem suffix ext», then «stem suffix 2 ext»… (`suffix` may be empty:
/// then «stem ext», «stem 2 ext»).
fn free_name(dir: &Path, stem: &str, suffix: &str, ext: &str) -> PathBuf {
    let base = if suffix.is_empty() { stem.to_string() } else { format!("{stem} {suffix}") };
    let mut n = 1;
    loop {
        let name = if n == 1 { format!("{base}{ext}") } else { format!("{base} {n}{ext}") };
        let p = dir.join(name);
        if std::fs::symlink_metadata(&p).is_err() {
            return p;
        }
        n += 1;
    }
}

fn parent_and_name(path: &str) -> CmdResult<(PathBuf, String)> {
    let p = Path::new(path);
    let dir = p.parent().ok_or_else(|| AppError::other(format!("percorso non valido: {path}")))?.to_path_buf();
    let name = p.file_name().ok_or_else(|| AppError::other(format!("percorso non valido: {path}")))?.to_string_lossy().into_owned();
    Ok((dir, name))
}

/// «Duplica» like the Finder: «nome copia.ext», «nome copia 2.ext»… next to the original, an APFS
/// clone when possible (`cp -c`). Returns the new paths.
#[tauri::command]
pub async fn local_duplicate(paths: Vec<String>) -> CmdResult<Vec<String>> {
    check_paths(&paths)?;
    let mut out = Vec::new();
    for path in &paths {
        let (dir, name) = parent_and_name(path)?;
        let is_dir = std::fs::symlink_metadata(path).map(|m| m.is_dir()).map_err(|e| AppError::other(format!("{path}: {e}")))?;
        let (stem, ext) = split_ext(&name, is_dir);
        let to = free_name(&dir, stem, "copia", ext);
        let mut cmd = Command::new("cp");
        if cfg!(target_os = "macos") {
            cmd.arg("-c");
        }
        run(cmd.arg("-pR").arg("--").arg(path).arg(&to), &format!("Duplica «{name}»")).await?;
        out.push(to.to_string_lossy().into_owned());
    }
    Ok(out)
}

/// «Comprimi» like the Finder: one item → «nome.zip», several → «Archivio.zip» in their folder
/// (all from the same folder, the one the browser shows). Returns the archive's path.
#[tauri::command]
pub async fn local_compress(paths: Vec<String>) -> CmdResult<String> {
    check_paths(&paths)?;
    let (dir, first) = parent_and_name(&paths[0])?;
    if paths.len() == 1 {
        let to = free_name(&dir, &first, "", ".zip");
        let mut cmd = Command::new("ditto");
        cmd.args(["-c", "-k", "--sequesterRsrc"]);
        // A folder goes in the archive with its name (as the Finder does), not only its content.
        if Path::new(&paths[0]).is_dir() {
            cmd.arg("--keepParent");
        }
        run(cmd.arg(&paths[0]).arg(&to), &format!("Comprimi «{first}»")).await?;
        return Ok(to.to_string_lossy().into_owned());
    }
    let mut names = Vec::new();
    for p in &paths {
        let (d, n) = parent_and_name(p)?;
        if d != dir {
            return Err(AppError::other("Comprimi: gli elementi devono stare nella stessa cartella"));
        }
        names.push(format!("./{n}"));
    }
    let to = free_name(&dir, "Archivio", "", ".zip");
    run(Command::new("zip").current_dir(&dir).args(["-r", "-y", "-q"]).arg(&to).args(&names), "Comprimi").await?;
    Ok(to.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions() {
        assert_eq!(split_ext("a.txt", false), ("a", ".txt"));
        assert_eq!(split_ext("a.tar.gz", false), ("a.tar", ".gz"));
        assert_eq!(split_ext(".env", false), (".env", ""));
        assert_eq!(split_ext("Makefile", false), ("Makefile", ""));
        assert_eq!(split_ext("cartella.d", true), ("cartella.d", ""));
    }

    #[test]
    fn free_names() {
        let dir = std::env::temp_dir().join(format!("skipper-free-name-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(free_name(&dir, "a", "copia", ".txt"), dir.join("a copia.txt"));
        std::fs::write(dir.join("a copia.txt"), "").unwrap();
        assert_eq!(free_name(&dir, "a", "copia", ".txt"), dir.join("a copia 2.txt"));
        std::fs::write(dir.join("a copia 2.txt"), "").unwrap();
        assert_eq!(free_name(&dir, "a", "copia", ".txt"), dir.join("a copia 3.txt"));
        assert_eq!(free_name(&dir, "Archivio", "", ".zip"), dir.join("Archivio.zip"));
        std::fs::write(dir.join("Archivio.zip"), "").unwrap();
        assert_eq!(free_name(&dir, "Archivio", "", ".zip"), dir.join("Archivio 2.zip"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn default_first() {
        let app = |name: &str, default| OpenWithApp { name: name.into(), path: format!("/Applications/{name}.app"), icon: None, default };
        let mut apps = vec![app("TextEdit", false), app("anteprima", false), app("Visual Studio Code", true)];
        sort_apps(&mut apps);
        assert_eq!(apps.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["Visual Studio Code", "anteprima", "TextEdit"]);
    }
}
