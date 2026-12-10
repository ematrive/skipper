//! The vault with a real keychain (Secret Service): a secret saved the old way (one keychain item)
//! moves into the vault the first time it is read; new secrets go only into the vault; the key is
//! the only new keychain item. Skipped without a keychain (see docs/tecnico/sviluppo.md).
use connector_lib::{secrets, vault};

#[tokio::test]
async fn old_items_move_into_the_vault() {
    let probe = keyring::Entry::new(secrets::SERVICE, &format!("probe-{}", uuid::Uuid::new_v4())).unwrap();
    if let Err(e) = probe.set_password("x") {
        eprintln!("nessun portachiavi ({e}): test saltato");
        return;
    }
    let _ = probe.delete_credential();
    let dir = std::env::temp_dir().join(format!("vault-it-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let id = format!("it-{}", uuid::Uuid::new_v4());
    // Saved by an older Connector: one item per secret.
    let old = keyring::Entry::new(secrets::SERVICE, &format!("{id}:ssh")).unwrap();
    old.set_password("vecchia").unwrap();

    vault::init(&dir);
    assert_eq!(secrets::get(&id, "ssh").await.unwrap().as_deref(), Some("vecchia"), "read from the old item");
    secrets::set(&id, "db", "nuova").await.unwrap();
    assert!(matches!(keyring::Entry::new(secrets::SERVICE, &format!("{id}:db")).unwrap().get_password(), Err(keyring::Error::NoEntry)), "new secrets only in the vault");
    assert_eq!(secrets::get(&id, "manca").await.unwrap(), None);

    // The file holds all three facts; the old item is not needed any more.
    old.delete_credential().unwrap();
    let raw = std::fs::read_to_string(dir.join("secrets.vault")).unwrap();
    assert!(!raw.contains("vecchia") && !raw.contains("nuova"), "encrypted");
    let key = keyring::Entry::new(secrets::SERVICE, "vault:key").unwrap().get_password().unwrap();
    let v = vault::Vault::open(dir.join("secrets.vault"), connector_lib::team::crypto::TeamKey::from_b64(&key).unwrap()).unwrap();
    assert_eq!(v.lookup(&format!("{id}:ssh")), vault::Lookup::Found("vecchia".into()));
    assert_eq!(v.lookup(&format!("{id}:db")), vault::Lookup::Found("nuova".into()));
    assert_eq!(v.lookup(&format!("{id}:manca")), vault::Lookup::Absent, "missing ones are remembered too");
    let _ = std::fs::remove_dir_all(&dir);
}
