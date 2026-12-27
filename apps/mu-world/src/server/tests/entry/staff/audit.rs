use std::fmt::Debug;
use std::sync::{Arc, Mutex};

use tracing::field::{Field, Visit};
use tracing::instrument::WithSubscriber;
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Metadata, Subscriber};

use super::*;
use crate::presence::{PresenceSession, Resume};
use crate::staff_command::StaffCommand;
use crate::world_thread::{ConnectionIdentity, WorldHandle};

#[derive(Default)]
struct Capture(Arc<Mutex<Vec<(String, String)>>>);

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
        if let (Some(character), Some(outcome)) = (fields.character, fields.outcome)
            && let Ok(mut lines) = self.0.lock()
        {
            lines.push((character, outcome));
        }
    }
}

#[derive(Default)]
struct Fields {
    character: Option<String>,
    outcome: Option<String>,
}

impl Visit for Fields {
    fn record_str(&mut self, field: &Field, value: &str) {
        match field.name() {
            "character" => self.character = Some(value.to_owned()),
            "outcome" => self.outcome = Some(value.to_owned()),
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
    let (server, simulation, wire, session) = waiting_session(&pool).await?;
    set_knight_role(&pool, Some("game_master")).await?;
    let Resume::Resumed(player, _) = session.resume("Knight", |_, _, _, _, _| Some(Vec::new())).await else {
        return Err("could not resume the character".into());
    };
    let (_, index, _) = server
        .presence
        .trade_connection_for_test("Knight")
        .await
        .ok_or("online knight")?;

    let (paused, release) = simulation.handle.pause_next_visibility();
    let capture = Capture::default();
    let lines = capture.0.clone();
    let hide = StaffCommand::parse("/hide").ok_or("missing staff command")?;
    let actor = ConnectionIdentity { player, index };
    let mut notice = Box::pin(
        hide.execute(&simulation.handle, &session, actor)
            .with_subscriber(capture),
    );
    tokio::select! {
        reached = paused => reached?,
        result = &mut notice => panic!("hide answered before reaching the simulation: {result}"),
    }
    assert_eq!(notice.await, "Could not change your visibility.");
    release.send(())?;
    assert_eq!(
        *lines.lock().unwrap(),
        [("Knight".to_owned(), "Could not change your visibility.".to_owned())]
    );

    drop((wire, session));
    stop(server, simulation).await;
    Ok(())
}
