use std::{
    fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
};

use config::{Error, load_settings, read_regular_file, read_secret};
use serde::Deserialize;

fn rejected<T>(result: Result<T, Error>, class: &str, field: &str) {
    let Err(error) = result else {
        panic!("unexpected success")
    };
    assert_eq!((error.class(), error.field()), (class, field));
    assert_eq!(error.to_string(), format!("{class} ({field})"));
    assert!(!format!("{error:#?}").contains("private"));
    assert!(std::error::Error::source(&error).is_none());
}

#[test]
fn secrets_keep_spaces_and_remove_at_most_one_line_ending() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("private-path");
    let read = || read_secret(&path, "database.password_file");
    rejected(read(), "open_failed", "database.password_file");
    let content = " \tprivate+%?&=value\t ";
    for ending in ["", "\n", "\r\n"] {
        fs::write(&path, format!("{content}{ending}")).unwrap();
        let secret = read().unwrap();
        assert_eq!(secret.expose(), content);
        assert!(!format!("{secret:?}").contains("private"));
    }
    for invalid in [
        "",
        " \t\r\n",
        "private\r",
        "private\n\n",
        "private\nvalue",
        "private\rvalue",
        "private\0value",
    ] {
        fs::write(&path, invalid).unwrap();
        rejected(read(), "invalid_secret", "database.password_file");
    }
    fs::write(&path, [0xff]).unwrap();
    rejected(read(), "invalid_secret", "database.password_file");
    fs::write(&path, "x".repeat(1 << 20)).unwrap();
    assert_eq!(read().unwrap().expose().len(), 1 << 20);
    fs::write(&path, "x".repeat(1 << 20) + "\n").unwrap();
    rejected(read(), "too_large", "database.password_file");
}

#[test]
fn settings_reject_duplicates_and_ignored_fields_even_in_nested_structs() {
    #[derive(Deserialize)]
    struct Settings {
        database: Option<Database>,
    }
    #[derive(Deserialize)]
    struct Database {
        password_file: PathBuf,
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("private.toml");
    let read = || load_settings::<Settings>(&path);
    let valid = "[database]\npassword_file = 'private'";
    fs::write(&path, valid).unwrap();
    assert_eq!(
        read().unwrap().database.unwrap().password_file,
        Path::new("private")
    );
    for invalid in [
        "".to_owned(),
        "# private".to_owned(),
        "database = ['private']".to_owned(),
        valid.replace("database", "Database"),
        valid.replace("password_file", "paſſword_file"),
        format!("{valid}\nPassword_file = 'private'"),
        format!("{valid}\npassword_file = 'private'"),
        format!("{valid}\n[server]\nlisten = 'private'"),
        format!("{valid}\nprivate = "),
    ] {
        fs::write(&path, invalid).unwrap();
        rejected(read(), "invalid_config", "document");
    }
}

#[test]
fn typed_toml_scalars_keep_their_shape() {
    #[derive(Deserialize)]
    struct Settings {
        date: toml::value::Datetime,
        label: String,
    }

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("private-settings");
    let read = || load_settings::<Settings>(&path);
    fs::write(&path, "date = 2026-01-01\nlabel = 'day'").unwrap();
    let settings = read().unwrap();
    assert_eq!(settings.date.to_string(), "2026-01-01");
    assert_eq!(settings.label, "day");
    fs::write(&path, "date = 2026-01-01\nlabel = 2026-01-01").unwrap();
    rejected(read(), "invalid_config", "document");
}

#[test]
fn arrays_preserve_element_types_and_named_fields_inside_enum_variants() {
    #[derive(Deserialize)]
    struct Settings {
        sizes: [u8; 2],
        endpoints: Vec<Endpoint>,
        mode: Mode,
    }

    #[derive(Deserialize)]
    struct Endpoint {
        address: String,
    }

    #[derive(Deserialize)]
    enum Mode {
        Local,
        Remote { endpoint: Endpoint },
    }

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("private-settings");
    let read = || load_settings::<Settings>(&path);
    let input = "sizes = [1, 2]\nendpoints = [{address = 'first'}, {address = 'second'}]\n";
    fs::write(&path, format!("{input}mode = 'Local'")).unwrap();
    let local = read().unwrap();
    assert_eq!(local.sizes, [1, 2]);
    assert!(matches!(local.mode, Mode::Local));
    assert_eq!(local.endpoints.len(), 2);
    assert_eq!(local.endpoints[1].address, "second");
    let remote = format!("{input}[mode.Remote.endpoint]\naddress = 'private'");
    fs::write(&path, &remote).unwrap();
    let Mode::Remote { endpoint } = read().unwrap().mode else {
        panic!("expected remote settings");
    };
    assert_eq!(endpoint.address, "private");
    for bad in [
        remote.replace("{address = 'second'}", "['private']"),
        format!("{input}[mode.Remote]\nendpoint = ['private']"),
        format!("{input}[mode]\nRemote = [{{address = 'private'}}]"),
    ] {
        fs::write(&path, bad).unwrap();
        rejected(read(), "invalid_config", "document");
    }
}

#[test]
fn operator_links_are_checked_on_the_opened_file_and_limits_include_whitespace() {
    #[derive(Deserialize)]
    struct Settings {
        count: u32,
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("private-settings");
    let link = dir.path().join("private-link");
    symlink(&path, &link).unwrap();
    let read = || load_settings::<Settings>(&link);
    rejected(read(), "open_failed", "file");
    fs::write(&path, "").unwrap();
    rejected(read_regular_file(&link, 0, "input"), "read_failed", "input");
    let mut contents = b"count = 3".to_vec();
    contents.resize(1 << 20, b' ');
    fs::write(&path, &contents).unwrap();
    assert_eq!(read().unwrap().count, 3);
    contents.push(b' ');
    fs::write(&path, &contents).unwrap();
    rejected(read(), "too_large", "file");
    fs::write(&path, [0xff]).unwrap();
    rejected(read(), "invalid_utf8", "file");
}
