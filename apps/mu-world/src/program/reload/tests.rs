//! The order's state machine: losing its task, its world thread or its channel.

use std::error::Error;
use std::path::Path;
use std::time::Duration;

use game::KillRates;
use tokio::time::{sleep, timeout};

use super::*;
use crate::characters::classes::Classes;
use crate::config::{self, Config};
use crate::preparation::PreparedWorld;
use crate::simulation::Simulation;
use crate::vault_fee::VaultFees;

type TestResult = Result<(), Box<dyn Error>>;

struct Running {
    reloads: Reloads,
    simulation: Option<Simulation>,
}

fn example() -> Result<Config, config::ConfigError> {
    config::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../config/mu-world.example.toml"))
}

fn revision(number: u64, experience: f64) -> Result<GameRevision, &'static str> {
    Ok(GameRevision {
        number,
        rates: KillRates::new(experience, 1.0, 1.0).ok_or("finite rates")?,
        sources: Vec::new(),
        classes: Classes::from(&[][..]),
        moves: None,
        vault_fees: VaultFees::Default,
    })
}

fn running() -> Result<Running, Box<dyn Error>> {
    let config = example()?;
    let PreparedWorld {
        mut generation,
        startup,
        ..
    } = PreparedWorld::of(&config)?;
    let simulation = Simulation::start(&config, &mut generation)?;
    let published = Published::new(revision(1, 1.0)?);
    Ok(Running {
        reloads: Reloads::new(startup, published, simulation.handle.clone()),
        simulation: Some(simulation),
    })
}

fn candidate(experience: f64) -> Result<Reading, String> {
    let candidate = revision(0, experience)?;
    Ok(Reading::Candidate(
        Box::new(candidate),
        Restart {
            names: Vec::new(),
            keeps_everything: false,
        },
    ))
}

async fn silent(reloads: &mut Reloads) -> bool {
    timeout(Duration::from_millis(200), reloads.answer()).await.is_err()
}

#[tokio::test]
async fn a_task_that_stops_without_replying_frees_the_order() -> TestResult {
    let mut running = running()?;
    let reloads = &mut running.reloads;

    assert_eq!(reloads.begin(|| std::panic::resume_unwind(Box::new(()))), None);
    assert_eq!(
        reloads.answer().await,
        "reload refused: the reload task stopped without replying"
    );
    assert!(!reloads.is_pending());
    Ok(())
}

#[tokio::test]
async fn a_publication_that_won_is_reported_even_when_the_world_is_closing() -> TestResult {
    let mut running = running()?;
    let reloads = &mut running.reloads;
    reloads.begin(|| candidate(5.0));
    // Sends the candidate and stops listening for its channel.
    assert!(silent_until_sent(reloads).await);
    while reloads.published.current().number != 2 {
        sleep(Duration::from_millis(10)).await;
    }

    let answer = reloads.close().ok_or("the result of the publication")?;

    assert!(answer.starts_with("reward rates applied previous_xp=1.0 "), "{answer}");
    assert!(answer.contains(" applied_xp=5.0 "), "{answer}");
    assert_eq!(reloads.close(), None);
    Ok(())
}

// Polls the pending order once, enough for a read that already ended to be sent.
async fn silent_until_sent(reloads: &mut Reloads) -> bool {
    while matches!(reloads.pending, Pending::Reading(_)) {
        tokio::select! {
            biased;
            _ = reloads.answer() => return false,
            () = sleep(Duration::from_millis(1)) => {}
        }
    }
    true
}

#[tokio::test]
async fn a_lost_world_thread_waits_for_the_supervisor_to_name_the_cause() -> TestResult {
    for panicked in [true, false] {
        let mut running = running()?;
        let simulation = running.simulation.take().ok_or("a world")?;
        assert!(simulation.stop().await);
        let reloads = &mut running.reloads;
        reloads.begin(|| candidate(5.0));

        assert!(silent(reloads).await);
        let answer = reloads.stop(panicked);

        let refused = "reload refused: the world thread stopped without replying".to_owned();
        assert_eq!(answer, panicked.then_some(refused));
        assert_eq!(reloads.published.current().number, 1);
    }
    Ok(())
}

#[tokio::test]
async fn an_accepted_countdown_cancels_a_read_and_refuses_the_next_order() -> TestResult {
    let mut running = running()?;
    let reloads = &mut running.reloads;
    reloads.begin(|| candidate(5.0));

    let refused = "reload refused: the world is shutting down";
    assert_eq!(reloads.close().as_deref(), Some(refused));
    assert_eq!(reloads.request().as_deref(), Some(refused));
    assert_eq!(reloads.published.current().number, 1);
    Ok(())
}
