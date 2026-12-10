//! Service actions and unit files against dev/sshd (fake systemctl, sudo for dev with the
//! password `devpw`). Needs dev/setup.sh and CONNECTOR_IT=1.
use std::path::PathBuf;

use connector_lib::error::AppError;
use connector_lib::model::*;
use connector_lib::sinlog::units::{self, SudoCache};
use connector_lib::ssh::{HostKeyPolicy, SshPool, SshTarget};

fn enabled() -> bool {
    std::env::var("CONNECTOR_IT").is_ok()
}

fn ssh() -> SshConfig {
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519");
    SshConfig { host: "127.0.0.1".into(), port: 2222, user: "dev".into(), auth: SshAuth::Key { path: key.to_string_lossy().into_owned() } }
}

#[tokio::test]
async fn service_actions_and_unit_files() {
    if !enabled() {
        return;
    }
    let pool = SshPool::new(Some(std::env::temp_dir().join(format!("kh-{}", uuid::Uuid::new_v4()))), HostKeyPolicy::AcceptNew);
    let s = pool.get(&SshTarget { config: ssh(), secret: None, forward_agent: false }).await.unwrap();
    let cache = SudoCache::default();
    // Clean slate for repeated runs.
    let _ = units::sudo_run(&cache, "srv", &s, "rm -rf /etc/systemd/system/mysql.service.d /var/lib/fake-systemd/*.state /etc/systemd/system/*.bak; touch /var/lib/fake-systemd/reloaded", Some("devpw"), false, "test").await.unwrap();
    cache.forget("srv");

    // sudo wants the password; a wrong one is refused; the right one is remembered.
    let stop = units::action_script("mysql.service", "stop").unwrap();
    assert!(matches!(units::sudo_run(&cache, "srv", &s, &stop, None, false, "test").await, Err(AppError::SudoPassword { wrong: false, .. })));
    assert!(matches!(units::sudo_run(&cache, "srv", &s, &stop, Some("sbagliata"), false, "test").await, Err(AppError::SudoPassword { wrong: true, .. })));
    let o = units::sudo_run(&cache, "srv", &s, &stop, Some("devpw"), false, "test").await.unwrap();
    assert_eq!(o.exit_code, Some(0), "{o:?}");
    assert_eq!(units::state(&s, "mysql.service").await.unwrap().active, "inactive");
    let start = units::action_script("mysql.service", "start").unwrap();
    let o = units::sudo_run(&cache, "srv", &s, &start, None, false, "test").await.unwrap();
    assert_eq!(o.exit_code, Some(0), "remembered password: {o:?}");
    assert_eq!(units::state(&s, "mysql.service").await.unwrap().active, "active");

    // A package unit: read, then an override written with a backup-free first save and daemon-reload.
    let f = units::unit_file(&s, "mysql.service").await.unwrap();
    assert_eq!(f.path, "/lib/systemd/system/mysql.service");
    assert!(f.packaged && f.content.contains("ExecStart=/usr/sbin/mysqld") && f.dropins.is_empty() && !f.need_reload, "{f:?}");
    units::writable("mysql.service", &f.override_path, &f.path).unwrap();
    let tmp = units::upload_tmp(&s, "[Service]\nLimitNOFILE=65535\n").await.unwrap();
    let script = units::save_script("mysql.service", &f.override_path, &tmp, true, "t1").unwrap();
    let o = units::sudo_run(&cache, "srv", &s, &script, None, false, "test").await.unwrap();
    assert_eq!(o.exit_code, Some(0), "{o:?}");
    assert_eq!(units::backup_of(&o.stdout), None);
    let f = units::unit_file(&s, "mysql.service").await.unwrap();
    assert_eq!(f.dropins.len(), 1);
    assert_eq!(f.dropins[0].content, "[Service]\nLimitNOFILE=65535\n");
    assert!(!f.need_reload, "daemon-reload ran");
    let log = s.exec("cat /var/lib/fake-systemd/actions.log").await.unwrap().stdout;
    assert!(log.trim_end().ends_with("daemon-reload\nrestart mysql.service"), "{log}");
    assert!(s.exec(&format!("test -e {tmp}")).await.unwrap().exit_code != Some(0), "temporary file removed");

    // Saving again keeps a backup of the previous version.
    let tmp = units::upload_tmp(&s, "[Service]\nLimitNOFILE=1024\n").await.unwrap();
    let o = units::sudo_run(&cache, "srv", &s, &units::save_script("mysql.service", &f.override_path, &tmp, false, "t2").unwrap(), None, false, "test").await.unwrap();
    let bak = units::backup_of(&o.stdout).unwrap();
    assert_eq!(bak, "/etc/systemd/system/mysql.service.d/override.conf.skipper-t2.bak");
    assert!(s.exec(&format!("cat {bak}")).await.unwrap().stdout.contains("65535"));

    // A file changed behind systemd's back is flagged until daemon-reload.
    units::sudo_run(&cache, "srv", &s, "sleep 1; touch /etc/systemd/system/sinlog-core-mqtt.service", None, false, "test").await.unwrap();
    assert!(units::unit_file(&s, "sinlog-core-mqtt.service").await.unwrap().need_reload);
    units::sudo_run(&cache, "srv", &s, "systemctl daemon-reload", None, false, "test").await.unwrap();
    assert!(!units::unit_file(&s, "sinlog-core-mqtt.service").await.unwrap().need_reload);
}

/// A remembered sudo password: used without typing (Touch ID is a no-op off macOS), dropped when
/// it stops working. Needs a keychain (Secret Service): skipped without one.
#[tokio::test]
async fn remembered_sudo_password() {
    if !enabled() {
        return;
    }
    let server = format!("it-sudo-{}", uuid::Uuid::new_v4());
    if let Err(e) = connector_lib::secrets::set(&server, "probe", "x").await {
        eprintln!("nessun portachiavi ({e:#}): test saltato");
        return;
    }
    let _ = connector_lib::secrets::delete(&server, "probe").await;
    let pool = SshPool::new(Some(std::env::temp_dir().join(format!("kh-{}", uuid::Uuid::new_v4()))), HostKeyPolicy::AcceptNew);
    let s = pool.get(&SshTarget { config: ssh(), secret: None, forward_agent: false }).await.unwrap();
    let cache = SudoCache::default();
    let status = units::action_script("redis-server.service", "restart").unwrap();

    // Typed once with «remember»: saved.
    units::sudo_run(&cache, &server, &s, &status, Some("devpw"), true, "test").await.unwrap();
    assert!(units::sudo_saved(&server).await);
    // Without the 15-minute cache it is still used, no typing.
    cache.forget(&server);
    let o = units::sudo_run(&cache, &server, &s, &status, None, false, "test").await.unwrap();
    assert_eq!(o.exit_code, Some(0), "{o:?}");
    // Changed on the server: the saved one is dropped and the user is asked again.
    connector_lib::secrets::set(&server, units::SUDO_SECRET, "vecchia").await.unwrap();
    cache.forget(&server);
    assert!(matches!(units::sudo_run(&cache, &server, &s, &status, None, false, "test").await, Err(AppError::SudoPassword { wrong: true, .. })));
    assert!(!units::sudo_saved(&server).await);
    // Not remembered without the box.
    units::sudo_run(&cache, &server, &s, &status, Some("devpw"), false, "test").await.unwrap();
    assert!(!units::sudo_saved(&server).await);
}
