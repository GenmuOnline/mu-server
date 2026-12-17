use std::io::Read;
use std::net::SocketAddr;
use std::process::ExitStatus;

use sqlx::PgPool;

use crate::program::{
    DATABASE_VARIABLE, Running, Scratch, ask_for_the_list, config_text, start_on, start_with_env, type_into, url_of,
    wait_for_exit,
};

struct Finished {
    status: ExitStatus,
    screen: String,
    log: String,
}

fn with_log(address: SocketAddr, log_folder: &std::path::Path) -> String {
    format!(
        "{}\n[log]\nlevel = \"trace\"\ndirectory = \"{}\"\n",
        config_text(address),
        log_folder.display()
    )
}

fn run_session(name: &str, database_url: &str, typed: &str) -> (Running, Finished) {
    let logs = Scratch::path_of(name).join("logs");
    let mut running = start_on(name, database_url, |address| with_log(address, &logs));
    type_into(&mut running, typed);
    type_into(&mut running, "quit\n");
    let status = wait_for_exit(&mut running);
    let finished = Finished {
        status,
        screen: read_all(running.child.stdout.as_mut().expect("piped stdout")),
        log: read_all(running.child.stderr.as_mut().expect("piped stderr")) + &log_file(&logs),
    };
    (running, finished)
}

fn read_all(source: &mut impl Read) -> String {
    let mut text = String::new();
    source.read_to_string(&mut text).expect("read the output");
    text
}

fn log_file(folder: &std::path::Path) -> String {
    let files = std::fs::read_dir(folder).map(|files| files.flatten().collect::<Vec<_>>());
    files
        .unwrap_or_default()
        .iter()
        .filter_map(|file| std::fs::read_to_string(file.path()).ok())
        .collect()
}

#[sqlx::test]
async fn the_password_never_reaches_the_log_or_the_screen(pool: PgPool) {
    let typed = "account create Tester\nsecretpw1\n4242424\naccount password Tester\nsecretpw2\n";

    let (_running, finished) = run_session("accounts-secret", &url_of(&pool), typed);

    assert!(finished.status.success());
    assert!(
        finished.log.contains("listening"),
        "the log is not being read: {}",
        finished.log
    );
    assert!(
        finished.screen.contains("account `Tester` created"),
        "{}",
        finished.screen
    );
    assert!(
        finished.screen.contains("password of `Tester` changed"),
        "{}",
        finished.screen
    );
    for secret in ["secretpw1", "secretpw2", "4242424"] {
        assert!(!finished.screen.contains(secret), "the screen shows {secret}");
        assert!(!finished.log.contains(secret), "the log shows {secret}");
    }
    let hashes = sqlx::query_scalar!("SELECT password_hash FROM accounts")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert!(hashes.iter().all(|hash| hash.starts_with("$argon2id$")));
}

#[test]
fn says_the_database_does_not_answer_and_keeps_serving() {
    let mut running = start_with_env(
        "accounts-no-answer",
        &[(DATABASE_VARIABLE, "postgres://nobody@127.0.0.1:1/mu")],
        |address| {
            with_log(address, &Scratch::path_of("accounts-no-answer").join("logs"))
                .replace("obfuscation = true", "obfuscation = false")
                .replace("[database]\n", "[database]\nacquire_seconds = 1\n")
        },
    );
    type_into(&mut running, "account show Tester\n");
    let list = vec![0xC2, 0x00, 0x07, 0xF4, 0x06, 0x00, 0x00];

    let served = ask_for_the_list(running.address, list.len());
    type_into(&mut running, "quit\n");
    let status = wait_for_exit(&mut running);
    let screen = read_all(running.child.stdout.as_mut().expect("piped stdout"));

    assert_eq!(served, list);
    assert!(status.success());
    assert!(screen.contains("the database does not answer"), "{screen}");
}
