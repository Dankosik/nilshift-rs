use migrate::{Check, Error, File, Plan};

const INITIAL: File = File {
    filename: "00001_initial.sql",
    sql: "SELECT 1",
};
const CHECK: Check = Check {
    name: "items.primary_key",
    sql: "SELECT true",
};

#[test]
fn plan_orders_positive_distinct_versions_even_across_gaps() {
    let later = File {
        filename: "00007_later.sql",
        sql: "-- reserved",
    };
    let plan = Plan::new("migrate", &[later, INITIAL], &[CHECK]).unwrap();
    assert_eq!(
        plan.filenames().collect::<Vec<_>>(),
        ["00001_initial.sql", "00007_later.sql"]
    );
    assert_eq!(
        plan.check_names().collect::<Vec<_>>(),
        ["app_indexes", "items.primary_key"]
    );
}

#[test]
fn malformed_sources_are_rejected_before_connection_without_echoing_input() {
    for owner in ["", "a\nprivate", "owner_with_role", "1owner"] {
        assert!(matches!(
            Plan::new(owner, &[INITIAL], &[CHECK]),
            Err(Error::Sources)
        ));
    }
    for filename in [
        "00000_zero.sql",
        "00001_duplicate.sql",
        "2_short.sql",
        "00002_a.down.sql",
        "00002_../private.sql",
        "00002_2.sql",
        "00002_.sql",
    ] {
        let next = File {
            filename,
            ..INITIAL
        };
        assert!(matches!(
            Plan::new("migrate", &[INITIAL, next], &[CHECK]),
            Err(Error::Sources)
        ));
    }
    assert!(matches!(
        Plan::new("migrate", &[], &[CHECK]),
        Err(Error::Sources)
    ));
    let invalid = File {
        sql: " ",
        ..INITIAL
    };
    assert!(matches!(
        Plan::new("migrate", &[invalid], &[CHECK]),
        Err(Error::Sources)
    ));
    for name in [
        "app_indexes",
        "items.primary_key",
        "private\nsecret",
        "x..y",
        "x.",
    ] {
        let next = Check { name, ..CHECK };
        assert!(matches!(
            Plan::new("migrate", &[INITIAL], &[CHECK, next]),
            Err(Error::Sources)
        ));
    }
    let empty = Check { sql: " ", ..CHECK };
    assert!(matches!(
        Plan::new("migrate", &[INITIAL], &[empty]),
        Err(Error::Sources)
    ));
}

#[test]
fn plan_admits_a_declared_concurrent_index() {
    let index = File {
        filename: "00002_lookup.sql",
        sql: "-- no-transaction\nCREATE INDEX CONCURRENTLY IF NOT EXISTS lookup ON app.items(id)",
    };
    let plan = Plan::new("migrate", &[INITIAL, index], &[CHECK]).unwrap();
    assert_eq!(plan.filenames().last(), Some("00002_lookup.sql"));
}
