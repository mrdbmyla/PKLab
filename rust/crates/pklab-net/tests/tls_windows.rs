#![cfg(windows)]

use std::process::Command;

const CHILD: &str = "PKLAB_TLS_TEST_CHILD";

#[test]
fn windows_checks_certificates_itself_when_the_listed_roots_are_incomplete() {
    if std::env::var_os(CHILD).is_some() {
        pklab_net::net::tls().unwrap();
        return;
    }
    let folder = tempfile::tempdir().unwrap();
    let status = Command::new(std::env::current_exe().unwrap())
        .env(CHILD, "1")
        .env("SSL_CERT_FILE", folder.path().join("missing.pem"))
        .env_remove("SSL_CERT_DIR")
        .status()
        .unwrap();
    assert!(status.success());
}
