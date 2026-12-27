use std::fmt::Debug;
use std::io::Write;
use std::sync::{Arc, Mutex};

use tracing::field::{Field, Visit};
use tracing::instrument::WithSubscriber;
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Metadata, Subscriber};

use super::*;
use crate::presence::{PresenceSession, Resume};
use crate::staff_command::StaffCommand;
use crate::world_thread::{ConnectionIdentity, WorldHandle};

#[derive(Clone, Default)]
struct Capture(Arc<Mutex<Vec<(String, String)>>>, Option<Arc<Mutex<std::fs::File>>>);

struct AuditFile(std::path::PathBuf);

impl AuditFile {
    fn new() -> TestResult<(Self, Capture)> {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "mu-staff-audit-{}-{}.jsonl",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let file = std::fs::File::create_new(&path)?;
        Ok((Self(path), Capture(Arc::default(), Some(Arc::new(Mutex::new(file))))))
    }

    fn records(&self) -> TestResult<Vec<(String, String)>> {
        let text = std::fs::read_to_string(&self.0)?;
        Ok(text.lines().map(serde_json::from_str).collect::<Result<_, _>>()?)
    }
}

impl Drop for AuditFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

impl Subscriber for Capture {
    fn enabled(&self, _: &Metadata<'_>) -> bool {
        true
    }
    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }
    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
    fn event(&self, event: &Event<'_>) {
        let mut fields = Fields::default();
        event.record(&mut fields);
        if fields.message.as_deref() == Some("cannot refresh character staff roles")
            && let Some(file) = &self.1
        {
            writeln!(
                file.lock().unwrap(),
                "{}",
                serde_json::json!(["refresh", fields.problem])
            )
            .unwrap();
        }
        if let (Some(character), Some(outcome)) = (fields.character, fields.outcome)
            && let Ok(mut lines) = self.0.lock()
        {
            if let Some(file) = &self.1 {
                writeln!(file.lock().unwrap(), "{}", serde_json::json!([character, outcome])).unwrap();
            }
            lines.push((character, outcome));
        }
    }
}

#[derive(Default)]
struct Fields {
    character: Option<String>,
    message: Option<String>,
    problem: Option<String>,
    outcome: Option<String>,
}

impl Visit for Fields {
    fn record_str(&mut self, field: &Field, value: &str) {
        match field.name() {
            "character" => self.character = Some(value.to_owned()),
            "outcome" => self.outcome = Some(value.to_owned()),
            "message" => self.message = Some(value.to_owned()),
            "problem" => self.problem = Some(value.to_owned()),
            _ => {}
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        self.record_str(field, &format!("{value:?}"));
    }
}

async fn waiting_session(pool: &PgPool) -> TestResult<(Server, Simulation, Wire, PresenceSession)> {
    let (server, simulation, address, account) = start_staff_world(pool).await?;
    let mut first = create_nearby(address, "Player", KNIGHT).await?;
    select_knight(&mut first).await?;
    drop(first);
    await_staff_reservation(&server, account).await?;
    let (wire, session) = super::super::reentry::returning_session(&server, address, account).await?;
    Ok((server, simulation, wire, session))
}

async fn check_refusal(
    world: &WorldHandle,
    session: &PresenceSession,
    player: game::PlayerId,
    (expected_name, expected_notice): (&str, &str),
) -> TestResult<()> {
    let command = StaffCommand::parse("/unhide").ok_or("missing staff command")?;
    let capture = Capture::default();
    let lines = capture.0.clone();
    let notice = command
        .execute(world, session, ConnectionIdentity { player, index: 0 })
        .with_subscriber(capture)
        .await;
    assert_eq!(notice, expected_notice);
    assert_eq!(
        *lines.lock().map_err(|_| "audit capture was poisoned")?,
        [(expected_name.to_owned(), expected_notice.to_owned())]
    );
    Ok(())
}

#[sqlx::test]
async fn an_unselected_staff_command_audits_the_unknown_character(pool: PgPool) -> TestResult<()> {
    let (server, simulation, wire, session) = waiting_session(&pool).await?;
    check_refusal(
        &simulation.handle,
        &session,
        game::PlayerId::default(),
        ("unknown", "Your character is no longer in the world."),
    )
    .await?;
    drop((wire, session));
    stop(server, simulation).await;
    Ok(())
}

#[sqlx::test]
async fn an_unqueueable_visibility_change_audits_the_notice(pool: PgPool) -> TestResult<()> {
    let (server, simulation, wire, session) = waiting_session(&pool).await?;
    let Resume::Resumed(player, _) = session.resume("Knight", |_, _, _, _, _| Some(Vec::new())).await else {
        return Err("could not resume the character".into());
    };
    check_refusal(
        &simulation.handle.without_receiver_for_test(),
        &session,
        player,
        ("Knight", "Could not change your visibility."),
    )
    .await?;
    drop((wire, session));
    stop(server, simulation).await;
    Ok(())
}

#[sqlx::test]
async fn an_expired_hide_writes_its_refusal_once(pool: PgPool) -> TestResult<()> {
    check_hide_audit(&pool, HideEnd::Expired, "Could not change your visibility.").await
}

#[sqlx::test]
async fn a_dropped_hide_writes_cancelled_once(pool: PgPool) -> TestResult<()> {
    check_hide_audit(&pool, HideEnd::Dropped, "cancelled").await
}

#[sqlx::test]
async fn a_dropped_claimed_hide_audits_the_lost_answer_once(pool: PgPool) -> TestResult<()> {
    check_hide_audit(&pool, HideEnd::Lost, "applied, the answer was lost").await
}

#[sqlx::test]
async fn a_claimed_hide_audits_success_after_the_deadline(pool: PgPool) -> TestResult<()> {
    check_hide_audit(&pool, HideEnd::Late, "You are hidden.").await
}

#[derive(Clone, Copy)]
enum HideEnd {
    Expired,
    Dropped,
    Lost,
    Late,
}

async fn check_hide_audit(pool: &PgPool, end: HideEnd, expected: &str) -> TestResult<()> {
    let (log, capture) = AuditFile::new()?;
    let (server, simulation, wire, session) = waiting_session(pool).with_subscriber(capture.clone()).await?;
    set_knight_role(pool, Some("game_master")).await?;
    let Resume::Resumed(player, _) = session.resume("Knight", |_, _, _, _, _| Some(Vec::new())).await else {
        return Err("could not resume the character".into());
    };
    let (_, index, _) = server
        .presence
        .trade_connection_for_test("Knight")
        .await
        .ok_or("online knight")?;
    let (paused, release) = match end {
        HideEnd::Expired | HideEnd::Dropped => simulation.handle.pause_next_visibility(),
        HideEnd::Lost | HideEnd::Late => simulation.handle.pause_next_claimed_visibility(),
    };
    let hide = StaffCommand::parse("/hide").ok_or("missing staff command")?;
    let mut notice = Box::pin(
        hide.execute(&simulation.handle, &session, ConnectionIdentity { player, index })
            .with_subscriber(capture),
    );
    tokio::select! {
        reached = paused => reached?,
        result = &mut notice => panic!("hide answered before reaching the simulation: {result}"),
    }
    finish_hide_audit(end, expected, notice, release).await?;
    simulation.handle.marked_staff(WAIT).await?;
    assert_eq!(log.records()?, [("Knight".to_owned(), expected.to_owned())]);
    drop((wire, session));
    stop(server, simulation).await;
    Ok(())
}

async fn finish_hide_audit(
    end: HideEnd,
    expected: &str,
    mut notice: std::pin::Pin<Box<impl Future<Output = &'static str>>>,
    release: std::sync::mpsc::Sender<()>,
) -> TestResult<()> {
    match end {
        HideEnd::Expired => assert_eq!(notice.await, expected),
        HideEnd::Dropped | HideEnd::Lost => drop(notice),
        HideEnd::Late => {
            tokio::select! {
                result = &mut notice => panic!("claimed command answered while paused: {result}"),
                () = tokio::time::sleep(Duration::from_secs(6)) => {}
            }
            release.send(())?;
            assert_eq!(notice.await, expected);
            return Ok(());
        }
    }
    release.send(())?;
    Ok(())
}

#[sqlx::test]
async fn a_world_that_does_not_answer_the_periodic_read_warns(pool: PgPool) -> TestResult<()> {
    let (log, capture) = AuditFile::new()?;
    let mut config = example()?;
    config.world.staff_role_check_seconds = 1.try_into()?;
    config.database.acquire_seconds = 1.try_into()?;
    let (server, simulation, address, _) = start_staff_world_with(&pool, config).with_subscriber(capture).await?;
    let staff = enter_nearby(address, "Player", KNIGHT).await?;
    let (reached, paused) = tokio::sync::oneshot::channel();
    let (release, resume) = std::sync::mpsc::channel();
    simulation
        .handle
        .send(crate::world_thread::ToWorld::Pause { reached, resume })?;
    timeout(WAIT, paused).await??;
    timeout(WAIT, async {
        loop {
            let records = log.records()?;
            if records
                .iter()
                .any(|(kind, reason)| kind == "refresh" && reason == "the world did not answer the staff role check")
            {
                return Ok::<_, Box<dyn std::error::Error>>(());
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await??;
    release.send(())?;
    drop(staff);
    stop(server, simulation).await;
    Ok(())
}
