#![cfg(windows)]
use std::fs;
use switcher_core::{crypto, Store};
#[test]
fn password_change_and_recovery() {
    let t = tempfile::tempdir().unwrap();
    let s = Store::open(t.path()).unwrap();
    let dir = t.path().join("profiles/steam/sample");
    fs::create_dir_all(&dir).unwrap();
    let f = dir.join("account.txt.dpapi");
    fs::write(&f, crypto::protect(b"test").unwrap()).unwrap();
    s.set_password(Some("first")).unwrap();
    s.lock();
    assert!(crypto::unprotect(&fs::read(&f).unwrap()).is_err());
    assert!(s.unlock("first").unwrap());
    s.set_password(Some("second")).unwrap();
    s.lock();
    assert!(!s.unlock("first").unwrap());
    assert!(s.unlock("second").unwrap());
    assert_eq!(crypto::unprotect(&fs::read(&f).unwrap()).unwrap(), b"test");
    s.set_password(None).unwrap();
    assert!(!s.has_password());
    assert_eq!(crypto::unprotect(&fs::read(&f).unwrap()).unwrap(), b"test");
}
