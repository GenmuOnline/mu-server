use std::fmt::Debug;
use std::io::Write;
use std::sync::{Arc, Mutex};

use tracing::field::{Field, Visit};
use tracing::instrument::WithSubscriber;
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Metadata, Subscriber};

use super::*;
use crate::luau_module::Scripts;
use crate::move_command::{ChatCommand, MoveService};
use crate::presence::{PresenceSession, Resume};
use crate::staff_command::StaffCommand;
use crate::world_thread::{ConnectionIdentity, WorldHandle};

#[derive(Clone, Default)]
struct Capture(Arc<Mutex<Vec<(String, String)>>>, Option<Arc<Mutex<std::fs::File>>>);

struct AuditFile(std::path::PathBuf, Arc<Mutex<std::fs::File>>);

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
        let file = Arc::new(Mutex::new(file));
        Ok((Self(path, Arc::clone(&file)), Capture(Arc::default(), Some(file))))
    }

    fn records(&self) -> TestResult<Vec<(String, String)>> {
        let _writer = self.1.lock().map_err(|_| "audit file lock poisoned")?;
        let text = std::fs::read_to_string(&self.0)?;
        Ok(text.lines().map(serde_json::from_str).collect::<Result<_, _>>()?)
    }
}

impl Drop for AuditFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

impl Capture {
    fn write(&self, record: &serde_json::Value) {
        if let Some(file) = &self.1
            && let Ok(mut file) = file.lock()
        {
            let _ = writeln!(file, "{record}");
        }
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
        if fields.message.as_deref() == Some("cannot refresh character staff roles") {
            self.write(&serde_json::json!(["refresh", fields.problem]));
        }
        if fields.message.as_deref() == Some("still waiting for trade settlement before saving the exit") {
            self.write(&serde_json::json!(["trade exit", fields.character]));
        }
        if *event.metadata().level() == tracing::Level::WARN
            && fields.message.as_deref() == Some("cannot read the staff level for movement syntax audit")
        {
            self.write(&serde_json::json!(["move syntax", fields.problem]));
        }
        if let (Some(character), Some(outcome)) = (fields.character, fields.outcome)
            && let Ok(mut lines) = self.0.lock()
        {
            self.write(&serde_json::json!([character, outcome]));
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
    let mut config = example()?;
    config.world.max_players = 3.try_into()?;
    config.world.staff_role_check_seconds = 60.try_into()?;
    config.commands.movement = None;
    let (server, simulation, address, account) = start_staff_world_with(pool, config).await?;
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

impl HideEnd {
    fn pause(self, world: &WorldHandle) -> (tokio::sync::oneshot::Receiver<()>, std::sync::mpsc::Sender<()>) {
        match self {
            Self::Expired | Self::Dropped => world.pause_next_visibility(),
            Self::Lost | Self::Late => world.pause_next_claimed_visibility(),
        }
    }
}

async fn check_hide_audit(pool: &PgPool, end: HideEnd, expected: &str) -> TestResult<()> {
    let (log, capture) = AuditFile::new()?;
    let (server, simulation, wire, session, actor) = resumed_staff(pool, capture.clone()).await?;
    let (paused, release) = end.pause(&simulation.handle);
    let hide = StaffCommand::parse("/hide").ok_or("missing staff command")?;
    let notice = Box::pin(
        hide.execute(&simulation.handle, &session, actor)
            .with_subscriber(capture.clone()),
    );
    finish_hide_audit(end, expected, notice, paused, release)
        .with_subscriber(capture)
        .await?;
    simulation.handle.marked_staff(WAIT).await?;
    assert_eq!(log.records()?, [("Knight".to_owned(), expected.to_owned())]);
    drop((wire, session));
    stop(server, simulation).await;
    Ok(())
}

async fn resumed_staff(
    pool: &PgPool,
    capture: Capture,
) -> TestResult<(Server, Simulation, Wire, PresenceSession, ConnectionIdentity)> {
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
    Ok((server, simulation, wire, session, ConnectionIdentity { player, index }))
}

async fn finish_hide_audit(
    end: HideEnd,
    expected: &str,
    mut notice: std::pin::Pin<Box<impl Future<Output = &'static str>>>,
    mut paused: tokio::sync::oneshot::Receiver<()>,
    release: std::sync::mpsc::Sender<()>,
) -> TestResult<()> {
    if let Some(outcome) = reach_audit_pause(&mut paused, &mut notice).await? {
        assert!(
            matches!(end, HideEnd::Expired),
            "hide answered before reaching the simulation: {outcome}"
        );
        assert_eq!(outcome, expected);
        release.send(())?;
        return Ok(());
    }
    match end {
        HideEnd::Expired => assert_eq!(notice.await, expected),
        HideEnd::Dropped | HideEnd::Lost => drop(notice),
        HideEnd::Late => return finish_late_hide(expected, notice, release).await,
    }
    release.send(())?;
    Ok(())
}

async fn finish_late_hide(
    expected: &str,
    mut notice: std::pin::Pin<Box<impl Future<Output = &'static str>>>,
    release: std::sync::mpsc::Sender<()>,
) -> TestResult<()> {
    tokio::select! {
        result = &mut notice => panic!("claimed command answered while paused: {result}"),
        () = tokio::time::sleep(Duration::from_secs(6)) => {}
    }
    release.send(())?;
    assert_eq!(notice.await, expected);
    Ok(())
}

async fn reach_audit_pause(
    paused: &mut tokio::sync::oneshot::Receiver<()>,
    notice: &mut std::pin::Pin<Box<impl Future<Output = &'static str>>>,
) -> TestResult<Option<&'static str>> {
    tokio::select! {
        reached = &mut *paused => {
            reached?;
            Ok(None)
        }
        outcome = notice => {
            timeout(WAIT, paused).await??;
            Ok(Some(outcome))
        }
    }
}

#[sqlx::test]
async fn a_failed_move_syntax_role_read_consumes_one_audit_interval(pool: PgPool) -> TestResult<()> {
    let (log, capture) = AuditFile::new()?;
    let (server, simulation, wire, session, actor) = resumed_staff(&pool, capture.clone()).await?;
    let (moves, interval) = move_for_audit()?;
    let before = server.presence.staff_role_reads_for_test().await;
    server.presence.fail_staff_role_reads_for_test().await;

    let millisecond = Duration::from_millis(1);
    tokio::time::pause();
    let started = tokio::time::Instant::now();
    for (at, expected_reads) in [(Duration::ZERO, 1), (interval - millisecond, 1), (interval, 2)] {
        tokio::time::advance(at - started.elapsed()).await;
        let command = ChatCommand {
            actor,
            text: "/move Alice lorencia 1",
            encoding: TextEncoding::Ascii,
        };
        let answer = moves
            .chat(&simulation.handle, &session, command)
            .with_subscriber(capture.clone())
            .await;
        expect_syntax_notice(answer)?;
        assert_eq!(started.elapsed(), at);
        assert_eq!(
            server.presence.staff_role_reads_for_test().await,
            before + expected_reads
        );
        let records = log.records()?;
        assert_eq!(records.len(), expected_reads);
        assert!(
            records
                .iter()
                .all(|(kind, reason)| { kind == "move syntax" && reason.contains("injected staff role read failure") })
        );
    }
    tokio::time::resume();

    drop((wire, session));
    stop(server, simulation).await;
    Ok(())
}

fn move_for_audit() -> TestResult<(MoveService, Duration)> {
    let mut config = example()?;
    let generation = config.load_database_generation()?;
    let movement = config.commands.movement.as_mut().ok_or("missing move configuration")?;
    movement.staff.enabled = true;
    let scripts = Scripts::of(&config.world.generation);
    let moves =
        MoveService::prepare(movement, &scripts, &generation, 0, TextEncoding::Ascii)?.ok_or("missing move service")?;
    Ok((moves, Duration::from_secs(config.database.acquire_seconds.get())))
}

fn expect_syntax_notice(answer: runtime::Flow) -> TestResult<()> {
    let runtime::Flow::Reply(packets) = answer else {
        return Err("expected a move syntax reply".into());
    };
    let [packet] = packets.as_slice() else {
        return Err("expected one move syntax notice".into());
    };
    super::super::moves::check_notice(packet, "Use /move <map> or /move <character> <map> <x> <y>.")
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

#[sqlx::test]
async fn a_reserved_trade_warns_each_exit_deadline_until_released(pool: PgPool) -> TestResult<()> {
    let (log, capture) = AuditFile::new()?;
    let (server, simulation, staff, mut observer, lease) = uncertain_trade(&pool).await?;
    timeout(WAIT, lease.1.first_retry.notified()).await?;
    let presence = server.presence.clone();
    let started = tokio::time::Instant::now();
    let waiting = presence.wait_for_trade_exit_for_test("Knight").with_subscriber(capture);
    tokio::pin!(waiting);
    for count in 1..=2 {
        tokio::select! {
            () = &mut waiting => panic!("the exit finished while the trade was reserved"),
            result = wait_for_trade_warnings(&log, count) => result?
        }
        assert_eq!(log.records()?.len(), usize::try_from(count)?);
        assert!(started.elapsed() >= Duration::from_secs(TRADE_ACQUIRE_SECONDS * count));
    }
    lease.1.uncertain.store(false, std::sync::atomic::Ordering::Release);
    lease.1.release.notify_one();
    timeout(WAIT, &mut waiting).await?;
    assert_eq!(receive_code(&mut observer, 0x3d).await.as_bytes()[3], 1);
    assert_eq!(log.records()?, vec![("trade exit".to_owned(), "Knight".to_owned()); 2]);
    drop((staff, observer));
    stop(server, simulation).await;
    Ok(())
}

async fn wait_for_trade_warnings(log: &AuditFile, count: u64) -> TestResult<()> {
    timeout(WAIT, async {
        while u64::try_from(log.records()?.len())? < count {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        Ok(())
    })
    .await?
}
