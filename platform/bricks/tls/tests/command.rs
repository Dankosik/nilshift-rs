use std::{
    env, fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::{self, Command},
    sync::mpsc,
    thread,
    time::Duration,
};

use config::{Error, Secret, load_settings, read_secret};
use serde::Deserialize;
use tls::{Roots, load_roots};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    ca_file: PathBuf,
    password_file: PathBuf,
}

fn prepare(path: &Path) -> Result<(Roots, Secret), Error> {
    let settings = load_settings::<Settings>(path)?;
    let roots = load_roots(&settings.ca_file, "database.ca_file")?;
    let password = read_secret(&settings.password_file, "database.password_file")?;
    Ok((roots, password))
}

#[test]
fn one_shot_command() {
    const CHILD: &str = "NILSHIFT_TEST_ONE_SHOT";
    if let Some(path) = env::var_os(CHILD) {
        match prepare(Path::new(&path)) {
            Ok(_) => println!("command started"),
            Err(error) => {
                eprintln!("{error}");
                process::exit(1);
            }
        }
        return;
    }

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("private-settings.toml");
    let ca = dir.path().join("private-ca.pem");
    let password = dir.path().join("private-password");
    let settings = "ca_file = 'private-ca.pem'\npassword_file = 'private-password'\n";
    let run = |expected: Option<&str>| {
        let reply = Command::new(env::current_exe().unwrap())
            .current_dir(dir.path())
            .env(CHILD, &path)
            .args(["--exact", "one_shot_command", "--nocapture"])
            .output()
            .unwrap();
        let stdout = String::from_utf8(reply.stdout).unwrap();
        let stderr = String::from_utf8(reply.stderr).unwrap();
        assert!(!stdout.contains("private"));
        assert!(!stderr.contains("private"));
        assert_eq!(reply.status.code(), Some(i32::from(expected.is_some())));
        assert_eq!(stdout.contains("command started"), expected.is_none());
        assert_eq!(stderr.trim(), expected.unwrap_or_default());
    };

    fs::write(&path, format!("{settings}ca_file = 'private-duplicate'")).unwrap();
    run(Some("invalid_config (document)"));
    fs::write(&path, settings).unwrap();
    fs::write(&ca, "private-bad-root").unwrap();
    run(Some("invalid_trust (database.ca_file)"));
    let identity = rcgen::generate_simple_self_signed(vec!["localhost".to_owned()]).unwrap();
    fs::write(&ca, identity.cert.pem()).unwrap();
    run(Some("open_failed (database.password_file)"));
    fs::write(&password, "private\nextra").unwrap();
    run(Some("invalid_secret (database.password_file)"));
    fs::write(&password, "private\n").unwrap();
    run(None);
}

#[test]
fn a_link_to_a_fifo_never_waits_for_a_writer_during_startup() {
    let dir = tempfile::tempdir().unwrap();
    let fifo = dir.path().join("private-pipe");
    let link = dir.path().join("private-link");
    assert!(
        Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success()
    );
    symlink(fifo, &link).unwrap();
    let (send, receive) = mpsc::channel();
    let task = thread::spawn(move || {
        let errors = [
            prepare(&link).err().unwrap().to_string(),
            load_roots(&link, "database.ca_file")
                .err()
                .unwrap()
                .to_string(),
            read_secret(&link, "database.password_file")
                .unwrap_err()
                .to_string(),
        ];
        send.send(errors).unwrap();
    });
    let errors = receive
        .recv_timeout(Duration::from_secs(2))
        .expect("blocked opening FIFO");
    task.join().unwrap();
    assert_eq!(
        errors,
        [
            "not_regular (file)",
            "not_regular (database.ca_file)",
            "not_regular (database.password_file)",
        ]
    );
}
