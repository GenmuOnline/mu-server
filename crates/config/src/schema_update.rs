//! Brings the schema of an existing database up to date, asking first when `schema_updates` says so.

use std::fmt;
use std::io::{BufRead, IsTerminal, Write};

use storage::{Database, PendingMigration, SchemaState, StorageError};
use tracing::info;

use crate::SchemaUpdates;

/// Whether a person can still be asked: only the program's start has the terminal to itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    AtStart,
    Later,
}

#[derive(Debug)]
pub enum SchemaUpdateError {
    Storage(StorageError),
    /// The migrations are listed and nothing was applied.
    Pending {
        database: String,
        pending: Vec<PendingMigration>,
    },
    Declined {
        database: String,
    },
    Prompt(std::io::Error),
}

impl fmt::Display for SchemaUpdateError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Storage(error) => error.fmt(formatter),
            Self::Pending { database, pending } => write!(
                formatter,
                "the database \"{database}\" needs {} but `schema_updates` is \"ask\" and nobody can be asked here: \
                 nothing changed; start the program from a terminal, or set `schema_updates = \"apply\"` in [database]",
                describe(pending)
            ),
            Self::Declined { database } => write!(
                formatter,
                "the update of the database \"{database}\" was not confirmed: nothing changed"
            ),
            Self::Prompt(error) => write!(formatter, "cannot ask about the update: {error}"),
        }
    }
}

impl std::error::Error for SchemaUpdateError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Storage(error) => Some(error),
            Self::Prompt(error) => Some(error),
            _ => None,
        }
    }
}

impl From<StorageError> for SchemaUpdateError {
    fn from(error: StorageError) -> Self {
        Self::Storage(error)
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Decision {
    Migrate,
    Install,
    Apply(Vec<PendingMigration>),
    Ask(Vec<PendingMigration>),
    Refuse(Vec<PendingMigration>),
}

fn decide(policy: SchemaUpdates, state: SchemaState, can_ask: bool) -> Decision {
    match (state, policy) {
        (SchemaState::Empty, _) => Decision::Install,
        (SchemaState::UpToDate, _) => Decision::Migrate,
        (SchemaState::Behind(pending), SchemaUpdates::Apply) => Decision::Apply(pending),
        (SchemaState::Behind(pending), SchemaUpdates::Ask) if can_ask => Decision::Ask(pending),
        (SchemaState::Behind(pending), SchemaUpdates::Ask) => Decision::Refuse(pending),
    }
}

fn describe(pending: &[PendingMigration]) -> String {
    let list: Vec<String> = pending
        .iter()
        .map(|migration| format!("{:04} {}", migration.version, migration.description))
        .collect();
    let noun = if pending.len() == 1 { "migration" } else { "migrations" };
    format!("{} pending {noun} ({})", pending.len(), list.join(", "))
}

fn confirmed(
    database: &str,
    pending: &[PendingMigration],
    input: &mut impl BufRead,
    output: &mut impl Write,
) -> std::io::Result<bool> {
    writeln!(
        output,
        "The database schema needs to be updated before the server can start:"
    )?;
    for migration in pending {
        writeln!(output, "  {:04} {}", migration.version, migration.description)?;
    }
    let noun = if pending.len() == 1 { "migration" } else { "migrations" };
    write!(
        output,
        "Apply {} pending {noun} to \"{database}\"? (y/n) ",
        pending.len()
    )?;
    output.flush()?;
    let mut answer = String::new();
    input.read_line(&mut answer)?;
    Ok(matches!(answer.trim(), "y" | "Y"))
}

fn log_each(pending: &[PendingMigration]) {
    for migration in pending {
        info!(version = migration.version, description = %migration.description, "applying migration");
    }
}

/// An empty database is installed without asking; a database that already has data is only changed with a yes.
pub async fn bring_up_to_date(database: &Database, policy: SchemaUpdates, when: When) -> Result<(), SchemaUpdateError> {
    let can_ask = when == When::AtStart && std::io::stdin().is_terminal();
    let name = database.name();
    match decide(policy, database.schema_state().await?, can_ask) {
        Decision::Migrate => {}
        Decision::Install => info!(database = %name, "installing the schema in an empty database"),
        Decision::Apply(pending) => log_each(&pending),
        Decision::Ask(pending) => {
            let yes = confirmed(
                &name,
                &pending,
                &mut std::io::stdin().lock(),
                &mut std::io::stderr().lock(),
            )
            .map_err(SchemaUpdateError::Prompt)?;
            if !yes {
                return Err(SchemaUpdateError::Declined { database: name });
            }
            log_each(&pending);
        }
        Decision::Refuse(pending) => {
            return Err(SchemaUpdateError::Pending {
                database: name,
                pending,
            });
        }
    }
    Ok(database.migrate().await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending(versions: &[i64]) -> Vec<PendingMigration> {
        versions
            .iter()
            .map(|version| PendingMigration {
                version: *version,
                description: format!("change {version}"),
            })
            .collect()
    }

    #[test]
    fn a_new_database_is_installed_without_a_question() {
        assert_eq!(decide(SchemaUpdates::Ask, SchemaState::Empty, false), Decision::Install);
    }

    #[test]
    fn an_existing_database_is_only_asked_about_when_someone_can_answer() {
        let behind = || SchemaState::Behind(pending(&[10]));
        assert_eq!(
            decide(SchemaUpdates::Ask, behind(), true),
            Decision::Ask(pending(&[10]))
        );
        assert_eq!(
            decide(SchemaUpdates::Ask, behind(), false),
            Decision::Refuse(pending(&[10]))
        );
        assert_eq!(
            decide(SchemaUpdates::Apply, behind(), false),
            Decision::Apply(pending(&[10]))
        );
    }

    #[test]
    fn only_a_y_confirms() {
        for (typed, expected) in [
            ("y\n", true),
            ("Y\n", true),
            ("n\n", false),
            ("yes\n", false),
            ("\n", false),
            ("", false),
        ] {
            let mut output = Vec::new();
            let answer = confirmed("mu", &pending(&[10]), &mut typed.as_bytes(), &mut output).unwrap();
            assert_eq!(answer, expected, "{typed:?}");
        }
    }

    #[test]
    fn the_question_names_the_database_and_each_migration() {
        let mut output = Vec::new();
        confirmed("mu", &pending(&[10, 11]), &mut "n\n".as_bytes(), &mut output).unwrap();
        let text = String::from_utf8(output).unwrap();
        assert!(
            text.contains("0010 change 10") && text.contains("0011 change 11"),
            "{text}"
        );
        assert!(text.contains("Apply 2 pending migrations to \"mu\"? (y/n)"), "{text}");
    }

    #[test]
    fn the_refusal_names_what_is_pending_and_the_two_ways_on() {
        let text = SchemaUpdateError::Pending {
            database: "mu".into(),
            pending: pending(&[10]),
        }
        .to_string();
        assert!(
            text.contains("0010 change 10") && text.contains("terminal") && text.contains("apply"),
            "{text}"
        );
    }
}
