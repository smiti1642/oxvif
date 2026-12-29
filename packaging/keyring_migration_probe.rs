//! Opt-in native compatibility probe. Uses only a unique synthetic account.
//!
//! `old` is keyring 3.6.3, which the CLI used up to 0.19.0. `new` is the
//! credential store of the CLI in this checkout.
use std::time::{SystemTime, UNIX_EPOCH};

use oxvif_cli::{CredentialStore, SystemCredentialStore};

struct Cleanup<'a>(&'a keyring3::Entry, &'a str);
impl Drop for Cleanup<'_> {
    fn drop(&mut self) {
        let _ = self.0.delete_credential();
        let _ = SystemCredentialStore.delete(self.1);
    }
}

/// What the store of this checkout holds for `account`.
fn new_value(account: &str, stage: &'static str) -> Result<Option<String>, &'static str> {
    match SystemCredentialStore.get(account) {
        Ok(secret) => Ok(secret.map(|secret| secret.expose_secret().to_owned())),
        Err(_) => Err(stage),
    }
}

fn run() -> Result<(), &'static str> {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "clock")?
        .as_nanos();
    let account = format!("migration-probe/{}/{nonce}", std::process::id());
    // Production identity layout, with a fresh synthetic reference only.
    let old = keyring3::Entry::new("oxvif", &account).map_err(|_| "old entry")?;
    let new = SystemCredentialStore;
    if !matches!(old.get_password(), Err(keyring3::Error::NoEntry))
        || new_value(&account, "new read of a fresh account")?.is_some()
    {
        return Err("fresh account must be absent in both versions");
    }
    let _cleanup = Cleanup(&old, &account);
    old.set_password("synthetic-old-測試")
        .map_err(|_| "old write")?;
    if new_value(&account, "new read of old entry")?.as_deref() != Some("synthetic-old-測試") {
        return Err("old to new value mismatch");
    }
    new.set(&account, "synthetic-new-更新")
        .map_err(|_| "new update")?;
    if old.get_password().map_err(|_| "old rollback read")? != "synthetic-new-更新" {
        return Err("new to old value mismatch");
    }
    new.delete(&account).map_err(|_| "new delete")?;
    if !matches!(old.get_password(), Err(keyring3::Error::NoEntry)) {
        return Err("new deletion not visible to old");
    }
    new.set(&account, "synthetic-new-created")
        .map_err(|_| "new create")?;
    if old.get_password().map_err(|_| "old read of new entry")? != "synthetic-new-created" {
        return Err("new creation not visible to old");
    }
    // An update by the old version must change the entry the new one made,
    // not add a second entry beside it.
    old.set_password("synthetic-old-again")
        .map_err(|_| "old update of new entry")?;
    if new_value(&account, "new read after old update")?.as_deref() != Some("synthetic-old-again") {
        return Err("old update not visible to new");
    }
    old.delete_credential().map_err(|_| "old delete")?;
    if new_value(&account, "new read after old delete")?.is_some()
        || !matches!(old.get_password(), Err(keyring3::Error::NoEntry))
    {
        return Err("cleanup verification");
    }
    Ok(())
}

fn main() {
    match run() {
        Ok(()) => println!(
            "PASS: keyring 3.6.3 <-> credential store of this checkout; native create/read/update/rollback/delete; synthetic account removed"
        ),
        Err(stage) => {
            eprintln!(
                "FAIL: native migration stage: {stage}; raw backend errors and values suppressed"
            );
            std::process::exit(1);
        }
    }
}
