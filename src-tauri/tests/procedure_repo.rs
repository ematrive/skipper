//! The procedures' clone follows the branch of the settings (local git only, no servers).
use std::process::Command;

use connector_lib::manager::AppState;
use connector_lib::procedures::repo::{self, RepoSettings};
use connector_lib::ssh::{HostKeyPolicy, SshPool};
use connector_lib::store::Store;

fn git(dir: &std::path::Path, args: &[&str]) {
    let out = Command::new("git").args(["-c", "user.email=t@t", "-c", "user.name=t", "-c", "init.defaultBranch=main"]).args(args).current_dir(dir).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

#[tokio::test]
async fn clone_follows_the_branch_of_the_settings() {
    let tmp = std::env::temp_dir().join(format!("connector-prepo-{}", uuid::Uuid::new_v4()));
    let (origin, work, clone) = (tmp.join("origin.git"), tmp.join("work"), tmp.join("clone"));
    std::fs::create_dir_all(&work).unwrap();
    git(&tmp, &["init", "-q", "--bare", origin.to_str().unwrap()]);
    git(&work, &["init", "-q"]);
    std::fs::create_dir_all(work.join("procedure")).unwrap();
    std::fs::write(work.join("procedure/README.md"), "main").unwrap();
    git(&work, &["add", "."]);
    git(&work, &["commit", "-qm", "main"]);
    git(&work, &["push", "-q", origin.to_str().unwrap(), "main"]);

    let store = Store::open(&tmp.join("app.db")).await.unwrap();
    let state = AppState::new(store, SshPool::new(Some(tmp.join("kh")), HostKeyPolicy::AcceptNew));
    let mut s = RepoSettings { url: origin.to_string_lossy().into_owned(), branch: "main".into(), subdir: "procedure".into(), dir: Some(clone.to_string_lossy().into_owned()) };
    repo::save_settings(&state, &s).await.unwrap();
    let st = repo::sync(&state).await.unwrap();
    assert_eq!((st.branch.as_deref(), st.error.as_deref()), (Some("main"), None));

    // A branch pushed after the clone: choosing it in the settings switches the clone.
    git(&work, &["switch", "-qc", "procedure-api"]);
    std::fs::write(work.join("procedure/README.md"), "api").unwrap();
    git(&work, &["commit", "-qam", "api"]);
    git(&work, &["push", "-q", origin.to_str().unwrap(), "procedure-api"]);
    s.branch = "procedure-api".into();
    repo::save_settings(&state, &s).await.unwrap();
    let st = repo::sync(&state).await.unwrap();
    assert_eq!((st.branch.as_deref(), st.error.as_deref()), (Some("procedure-api"), None));
    assert_eq!(std::fs::read_to_string(clone.join("procedure/README.md")).unwrap(), "api");

    // And back.
    s.branch = "main".into();
    repo::save_settings(&state, &s).await.unwrap();
    let st = repo::sync(&state).await.unwrap();
    assert_eq!(st.branch.as_deref(), Some("main"));
    assert_eq!(std::fs::read_to_string(clone.join("procedure/README.md")).unwrap(), "main");

    // A branch that doesn't exist: an error, the clone stays where it was.
    s.branch = "non-esiste".into();
    repo::save_settings(&state, &s).await.unwrap();
    let st = repo::sync(&state).await.unwrap();
    assert!(st.error.is_some() && st.branch.as_deref() == Some("main"), "{st:?}");
    std::fs::remove_dir_all(&tmp).ok();
}

fn proc_text(id: &str) -> String {
    format!("format = 1\nid = \"{id}\"\ntitle = \"T {id}\"\n[[steps]]\ncommand = \"echo {id}\"\n")
}

/// Procedures in nested folders: listed with their folder, found by id, moved with `git mv`.
#[tokio::test]
async fn folders_list_create_move() {
    let tmp = std::env::temp_dir().join(format!("connector-pfold-{}", uuid::Uuid::new_v4()));
    let (origin, work, clone) = (tmp.join("origin.git"), tmp.join("work"), tmp.join("clone"));
    std::fs::create_dir_all(work.join("procedure/sinlog-v6/utenti")).unwrap();
    git(&tmp, &["init", "-q", "--bare", origin.to_str().unwrap()]);
    git(&work, &["init", "-q"]);
    std::fs::write(work.join("procedure/radice.toml"), proc_text("radice")).unwrap();
    std::fs::write(work.join("procedure/sinlog-v6/utenti/utente.toml"), proc_text("utente")).unwrap();
    git(&work, &["add", "."]);
    git(&work, &["commit", "-qm", "init"]);
    git(&work, &["push", "-q", origin.to_str().unwrap(), "main"]);

    let store = Store::open(&tmp.join("app.db")).await.unwrap();
    let state = AppState::new(store, SshPool::new(Some(tmp.join("kh")), HostKeyPolicy::AcceptNew));
    let s = RepoSettings { url: origin.to_string_lossy().into_owned(), branch: "main".into(), subdir: "procedure".into(), dir: Some(clone.to_string_lossy().into_owned()) };
    repo::save_settings(&state, &s).await.unwrap();
    assert!(repo::sync(&state).await.unwrap().error.is_none());

    let l = repo::list(&state).await.unwrap();
    let got: Vec<(String, String)> = l.iter().map(|f| (f.folder.clone(), f.id.clone())).collect();
    assert_eq!(got, [("".into(), "radice".into()), ("sinlog-v6/utenti".into(), "utente".into())]);
    assert!(repo::read(&state, "utente").await.unwrap().contains("T utente"));

    // A new procedure in a new folder; the same id elsewhere is refused.
    repo::write(&state, &proc_text("macchina"), None, Some("sinlog-v6/macchine")).await.unwrap();
    assert!(clone.join("procedure/sinlog-v6/macchine/macchina.toml").exists());
    assert!(repo::write(&state, &proc_text("macchina"), None, Some("altro")).await.unwrap_err().to_string().contains("esiste già"));
    assert!(repo::write(&state, &proc_text("x"), None, Some("../fuori")).await.is_err());
    assert!(repo::check_folder("Sinlog V6").is_err() && repo::check_folder("/a/b/").unwrap() == "a/b");
    // Edited in place: stays in its folder.
    repo::write(&state, &proc_text("utente").replace("T utente", "Utente 2"), Some("utente"), None).await.unwrap();
    assert!(std::fs::read_to_string(clone.join("procedure/sinlog-v6/utenti/utente.toml")).unwrap().contains("Utente 2"));

    // Moved: git sees a rename, the folder left empty goes.
    assert_eq!(repo::move_to(&state, "utente", "sinlog-v6").await.unwrap(), "sinlog-v6");
    assert!(clone.join("procedure/sinlog-v6/utente.toml").exists() && !clone.join("procedure/sinlog-v6/utenti").exists());
    let st = Command::new("git").args(["status", "--porcelain"]).current_dir(&clone).output().unwrap();
    let st = String::from_utf8_lossy(&st.stdout);
    assert!(st.lines().any(|l| l.starts_with('R') && l.ends_with("procedure/sinlog-v6/utenti/utente.toml -> procedure/sinlog-v6/utente.toml")), "{st}");
    // An untracked file is moved too (plain mv), to the top.
    repo::move_to(&state, "macchina", "").await.unwrap();
    assert!(clone.join("procedure/macchina.toml").exists() && !clone.join("procedure/sinlog-v6/macchine").exists());

    // Same id in two folders: both files say so.
    std::fs::create_dir_all(clone.join("procedure/doppio")).unwrap();
    std::fs::write(clone.join("procedure/doppio/radice.toml"), proc_text("radice")).unwrap();
    let l = repo::list(&state).await.unwrap();
    assert_eq!(l.iter().filter(|f| f.id == "radice" && f.parsed.as_ref().is_err_and(|e| e.to_string().contains("più cartelle"))).count(), 2);

    repo::delete(&state, "utente").await.unwrap();
    assert!(!clone.join("procedure/sinlog-v6").exists(), "empty folder removed");
    std::fs::remove_dir_all(&tmp).ok();
}
