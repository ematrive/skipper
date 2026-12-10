//! The Laravel apps of a server (more than one on the same machine): list, choice, `{app:nome}`.
use connector_lib::model::{app_name_from_path, ConnectionConfig, LaravelAppDef, ServerConfig};
use connector_lib::mcp::files::{contains, Workspace};
use connector_lib::mcp::all_apps;
use connector_lib::sinlog::multicmd::expand_named;

fn res(path: Option<&str>) -> ConnectionConfig {
    let mut c: ConnectionConfig = serde_json::from_str(r#"{"name":"db","kind":"mysql"}"#).unwrap();
    c.app_path = path.map(Into::into);
    c
}

fn globex() -> ServerConfig {
    ServerConfig {
        name: "globex".into(),
        app_path: Some("/home/dev/sinlog/current/".into()),
        apps: vec![LaravelAppDef { name: "".into(), path: "/home/dev/magazzino/current".into() }, LaravelAppDef { name: "Doppia".into(), path: "/home/dev/sinlog/current".into() }],
        ..Default::default()
    }
}

#[test]
fn default_list_and_resources() {
    let apps = globex().laravel_apps(&[res(None), res(Some("/var/www/altro")), res(Some("/home/dev/magazzino/current/"))]);
    let got: Vec<(&str, &str)> = apps.iter().map(|a| (a.name.as_str(), a.path.as_str())).collect();
    assert_eq!(got, vec![("sinlog", "/home/dev/sinlog/current"), ("magazzino", "/home/dev/magazzino/current"), ("altro", "/var/www/altro")]);
}

#[test]
fn resolve_only_the_server_apps() {
    let s = globex();
    assert_eq!(s.resolve_app(&[], None).unwrap().as_deref(), Some("/home/dev/sinlog/current"));
    assert_eq!(s.resolve_app(&[], Some("Magazzino")).unwrap().as_deref(), Some("/home/dev/magazzino/current"));
    assert_eq!(s.resolve_app(&[], Some("/home/dev/magazzino/current/")).unwrap().as_deref(), Some("/home/dev/magazzino/current"));
    assert!(s.resolve_app(&[], Some("/etc")).is_err());
    assert_eq!(ServerConfig::default().resolve_app(&[], None).unwrap(), None);
}

#[test]
fn old_server_without_apps() {
    let s: ServerConfig = serde_json::from_str(r#"{"id":"s","name":"x","appPath":"/var/www/sinlog"}"#).unwrap();
    assert!(s.apps.is_empty());
    assert_eq!(app_name_from_path("/var/www/sinlog/public"), "sinlog");
}

#[test]
fn named_app_in_commands() {
    let apps = globex().laravel_apps(&[]);
    assert_eq!(expand_named("tail {app:Magazzino}/storage/logs/laravel.log && ls {app:sinlog}", &apps).unwrap(), "tail /home/dev/magazzino/current/storage/logs/laravel.log && ls /home/dev/sinlog/current");
    assert!(expand_named("ls {app:altro}", &apps).is_err());
    assert_eq!(expand_named("echo {app:", &apps).unwrap(), "echo {app:");
}

#[test]
fn files_of_each_app() {
    let w = Workspace { configured: "/home/s/magazzino/current".into(), root: "/home/s/magazzino/releases/7".into(), ..Default::default() };
    assert!(contains(&w, "/home/s/magazzino/current/app/X.php"));
    assert!(contains(&w, "/home/s/magazzino/releases/7/app/X.php"));
    assert!(!contains(&w, "/home/s/magazzino/currentx/app/X.php"));
    assert!(!contains(&w, "/home/s/sinlog/current/app/X.php"));
    assert!(all_apps(Some(" * ")) && !all_apps(Some("magazzino")) && !all_apps(None));
}
