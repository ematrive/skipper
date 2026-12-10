//! Docker panel against dev/sshd (fake docker CLI in dev/sshd/fake-bin, used without sudo as by a
//! member of the docker group). Needs dev/setup.sh and CONNECTOR_IT=1.
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use connector_lib::model::*;
use connector_lib::sinlog::{docker, host};
use connector_lib::ssh::{HostKeyPolicy, SshPool, SshTarget};
use tokio_util::sync::CancellationToken;

fn enabled() -> bool {
    std::env::var("CONNECTOR_IT").is_ok()
}

fn target() -> SshTarget {
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519");
    SshTarget { config: SshConfig { host: "127.0.0.1".into(), port: 2222, user: "dev".into(), auth: SshAuth::Key { path: key.to_string_lossy().into_owned() } }, secret: None, forward_agent: false }
}

#[tokio::test]
async fn docker_panel() {
    if !enabled() {
        return;
    }
    let pool = SshPool::new(Some(std::env::temp_dir().join(format!("kh-{}", uuid::Uuid::new_v4()))), HostKeyPolicy::AcceptNew);
    let s = pool.get(&target()).await.unwrap();
    s.exec("rm -f /var/lib/fake-docker/*").await.unwrap();
    let run = connector_lib::sinlog::runner::Runner::Ssh(s.clone());

    let info = docker::probe(&run).await.unwrap();
    assert_eq!((info.installed, info.version.as_deref(), info.compose.as_deref(), info.error.as_deref()), (true, Some("29.8.2"), Some("5.6.0"), None));

    // The Host overview carries the summary.
    let o = host::overview(&pool, &target()).await.unwrap();
    let sum = o.docker.expect("docker summary");
    assert_eq!((sum.total, sum.running, sum.unhealthy, sum.exited), (4, 3, 1, 1), "{sum:?}");
    // What the monitor alerts on: the unhealthy worker and the db stopped by OOM.
    assert_eq!(sum.problems, ["shop-worker-1 unhealthy", "shop-db-1 fermato per memoria esaurita (OOM)"]);
    let (level, notes) = connector_lib::sinlog::health::assess(&connector_lib::sinlog::multi::host_check(&pool, &target()).await);
    assert_eq!(level, connector_lib::sinlog::health::Level::Bad);
    assert!(notes.iter().any(|n| n.starts_with("Docker: shop-worker-1 unhealthy")), "{notes:?}");

    let d = docker::overview(&run, true).await.unwrap();
    assert_eq!(d.error, None);
    let names: Vec<&str> = d.containers.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["shop-db-1", "shop-web-1", "shop-worker-1", "portainer"], "project first, then the rest");
    let worker = d.containers.iter().find(|c| c.name == "shop-worker-1").unwrap();
    assert_eq!((worker.project.as_deref(), worker.service.as_deref(), worker.health.as_deref(), worker.restart_count), (Some("shop"), Some("worker"), Some("unhealthy"), Some(4)));
    let db = d.containers.iter().find(|c| c.name == "shop-db-1").unwrap();
    assert!(db.oom_killed && db.exit_code == Some(137) && db.restart_policy.as_deref() == Some("on-failure"), "{db:?}");
    assert_eq!(d.df.len(), 4);
    assert!(docker::overview(&run, false).await.unwrap().df.is_empty(), "no df on periodic refreshes");
    // Volume prune is refused on Docker < 23 (it would delete named volumes there).
    s.exec("echo 20.10.24 > /var/lib/fake-docker/version").await.unwrap();
    assert!(docker::prune(&run, "volume", false).await.unwrap_err().to_string().contains("Docker 20.10.24"));
    s.exec("rm /var/lib/fake-docker/version").await.unwrap();

    let i = docker::inspect(&run, "shop-web-1").await.unwrap();
    assert_eq!(i["Name"], "/shop-web-1");
    assert!(docker::inspect(&run, "nessuno").await.is_err());

    // Actions: a project is the list of its containers; rm refuses running ones.
    let shop: Vec<String> = d.containers.iter().filter(|c| c.project.as_deref() == Some("shop")).map(|c| c.id.clone()).collect();
    docker::action(&run, &shop, "stop").await.unwrap();
    let d = docker::overview(&run, false).await.unwrap();
    assert!(d.containers.iter().filter(|c| c.project.is_some()).all(|c| c.state == "exited"));
    docker::action(&run, &["shop-web-1".into()], "start").await.unwrap();
    let e = docker::action(&run, &["portainer".into()], "rm").await.unwrap_err().to_string();
    assert!(e.contains("container is running"), "{e}");
    assert!(docker::action(&run, &["portainer".into()], "exec").await.is_err());
    let log = s.exec("cat /var/lib/fake-docker/actions.log").await.unwrap().stdout;
    assert_eq!(log, "stop shop-db-1\nstop shop-web-1\nstop shop-worker-1\nstart shop-web-1\n");

    // Images, volumes, networks: who uses them; rm refuses what is in use; prune.
    let r = docker::resources(&run).await.unwrap();
    assert_eq!(r.error, None);
    let nginx = r.images.iter().find(|i| i.repository == "nginx").unwrap();
    assert_eq!(nginx.used_by, ["shop-web-1"]);
    assert!(r.images.last().unwrap().dangling);
    let data = r.volumes.iter().find(|v| v.name == "shop_data").unwrap();
    assert_eq!((data.project.as_deref(), data.used_by.clone()), (Some("shop"), vec!["shop-db-1".to_string()]));
    assert!(r.volumes.last().unwrap().anonymous);
    assert_eq!(r.networks.iter().find(|n| n.name == "shop_default").unwrap().used_by.len(), 3);
    assert!(docker::remove(&run, "volume", &["shop_data".into()]).await.unwrap_err().to_string().contains("in use"));
    assert!(docker::remove(&run, "network", &["shop_default".into()]).await.is_err());
    docker::remove(&run, "network", &["old_net".into()]).await.unwrap();
    assert_eq!(docker::reclaimed(&docker::prune(&run, "image", false).await.unwrap()).as_deref(), Some("150MB"));
    docker::prune(&run, "volume", false).await.unwrap();
    let r = docker::resources(&run).await.unwrap();
    assert!(!r.images.iter().any(|i| i.dangling) && !r.volumes.iter().any(|v| v.anonymous) && !r.networks.iter().any(|n| n.name == "old_net"));
    let sizes = docker::volume_sizes(&run).await.unwrap();
    assert_eq!(sizes.get("shop_data").map(String::as_str), Some("1.2GB"));
    s.exec("rm -f /var/lib/fake-docker/gone-* /var/lib/fake-docker/actions.log").await.unwrap();

    // Live stats: frames of the running containers (web and worker now, portainer).
    let frames: Arc<Mutex<Vec<docker::StatFrame>>> = Default::default();
    let f2 = frames.clone();
    let cancel = CancellationToken::new();
    let task = tokio::spawn(docker::stream_stats(connector_lib::sinlog::runner::Runner::Ssh(s.clone()), cancel.clone(), move |f| {
        f2.lock().unwrap().push(f);
        true
    }));
    tokio::time::sleep(std::time::Duration::from_millis(1600)).await;
    cancel.cancel();
    task.await.unwrap().unwrap();
    let frames = frames.lock().unwrap().clone();
    assert!(frames.len() >= 2, "{frames:?}");
    let names: Vec<&str> = frames[1].rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["shop-web-1", "portainer"], "{frames:?}");
    assert_eq!((frames[1].rows[0].cpu, frames[1].rows[0].net_rx, frames[1].rows[0].id.len()), (2.5, 200_000, 12));

    // Agents: the last lines, optionally filtered.
    let l = docker::logs_snapshot(&run, "shop-web-1", 3, Some("30m"), None).await.unwrap();
    assert_eq!(l.lines().count(), 3, "{l}");
    let g = docker::logs_snapshot(&run, "shop-web-1", 2, None, Some("RIGA 4")).await.unwrap();
    assert_eq!(g.lines().count(), 2, "{g}");
    assert!(g.trim_end().ends_with("riga 49999"), "{g}");
    assert!(docker::logs_snapshot(&run, "shop-web-1", 3, Some("1h; rm -rf /"), None).await.is_err());
    assert!(docker::logs_snapshot(&run, "nessuno", 3, None, None).await.is_err());

    // Live log through the same streaming as the journal.
    let cmd = host::log_command(&host::LogSource::Docker { container: "shop-web-1".into() }, None, 20).unwrap();
    let got: Arc<Mutex<Vec<String>>> = Default::default();
    let g = got.clone();
    let cancel = CancellationToken::new();
    let task = tokio::spawn(host::stream_logs(connector_lib::sinlog::runner::Runner::Ssh(s.clone()), cmd, cancel.clone(), move |l| {
        g.lock().unwrap().extend(l);
        true
    }));
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    cancel.cancel();
    task.await.unwrap().unwrap();
    let lines = got.lock().unwrap().clone();
    assert!(lines.iter().any(|l| l.ends_with("shop-web-1 riga 20")), "{lines:?}");
    assert!(lines.iter().any(|l| l.ends_with("dal vivo")), "{lines:?}");
}
