use std::fs;

use crate::support::TestHome;

#[cfg(unix)]
#[test]
fn kiri_leaves_its_directory_and_log_to_the_owner_alone() {
    use std::os::unix::fs::PermissionsExt;

    use crate::support::LineClient;

    let home = TestHome::new();
    let mode_of =
        |path: std::path::PathBuf| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    fs::create_dir_all(home.log_path().parent().unwrap()).unwrap();
    fs::write(home.log_path(), "").unwrap();
    fs::set_permissions(home.log_path(), fs::Permissions::from_mode(0o644)).unwrap();
    fs::set_permissions(home.kiri_dir(), fs::Permissions::from_mode(0o755)).unwrap();

    let mut client = LineClient::start(home.kiri(&[]));
    client.read_until("> ");

    assert_eq!(mode_of(home.kiri_dir()), 0o700);
    assert_eq!(mode_of(home.log_path()), 0o600);
    client.end();
}

#[test]
fn a_kiri_path_that_cannot_be_secured_stops_kiri() {
    let home = TestHome::new();
    fs::write(home.kiri_dir(), "").unwrap();

    let output = home.kiri(&[]).output().unwrap();

    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    let expected = format!("Could not secure {}: ", home.kiri_dir().display());
    assert!(stderr.contains(&expected), "{stderr}");
}
