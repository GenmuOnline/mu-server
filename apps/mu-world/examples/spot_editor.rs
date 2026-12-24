//! Local backend of the spot editor: one JSON request on stdin, one JSON response on stdout.

#[path = "spot_editor/request.rs"]
mod request;
#[path = "spot_editor/response.rs"]
mod response;

use std::error::Error;
use std::ffi::OsString;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use storage::{Database, PoolLimits};

use crate::request::Request;
use crate::response::Response;

const GENERATION: &str = "season-1";
const GENERATION_FOLDER: &str = "generations/season-1";
const GENERATION_VARIABLE: &str = "MU_GENERATION_DIR";
const GAME_PROFILE: &str = "repack-1.02i";
const DATABASE_VARIABLE: &str = "DATABASE_URL";

#[tokio::main]
async fn main() -> ExitCode {
    let (line, code) = match run().await {
        Ok(line) => (line, ExitCode::SUCCESS),
        Err(error) => {
            report(&error);
            (response::FAILURE.to_owned(), ExitCode::FAILURE)
        }
    };
    match writeln!(io::stdout(), "{line}") {
        Ok(()) => code,
        Err(error) => {
            report(&error);
            ExitCode::FAILURE
        }
    }
}

fn report(error: &impl std::fmt::Display) {
    // A closed stderr leaves nowhere to report to; the exit code still tells.
    let _ = writeln!(io::stderr(), "spot_editor: {error}");
}

async fn run() -> Result<String, Box<dyn Error>> {
    let bytes = request::read_bytes(io::stdin().lock())?;
    match request::parse(&bytes)? {
        Request::Read { revision } => read(revision).await,
        Request::History => history().await,
        Request::Publish { base, monsters, rows } => publish(base, monsters, rows).await,
    }
}

async fn connect() -> Result<Database, Box<dyn Error>> {
    let url = std::env::var(DATABASE_VARIABLE).map_err(|_| format!("{DATABASE_VARIABLE} is not set or not UTF-8"))?;
    let limits = PoolLimits {
        connections: 1,
        acquire: Duration::from_secs(10),
    };
    Ok(Database::connect(&url, limits).await?)
}

async fn read(revision: Option<i64>) -> Result<String, Box<dyn Error>> {
    let population = connect()
        .await?
        .population(GENERATION, revision)
        .await?
        .ok_or_else(|| match revision {
            Some(revision) => format!("{GENERATION} has no revision {revision}"),
            None => format!("{GENERATION} has no published revision"),
        })?;
    Ok(Response::population(population.revision, &population.monsters, &population.rows)?.to_line()?)
}

async fn history() -> Result<String, Box<dyn Error>> {
    let revisions = connect().await?.population_history(GENERATION).await?;
    Ok(Response::History { revisions }.to_line()?)
}

async fn publish(base: i64, monsters: &str, rows: &str) -> Result<String, Box<dyn Error>> {
    let folder = generation_folder(std::env::var_os(GENERATION_VARIABLE));
    if let Some(validation) = rejection(&folder, monsters, rows)? {
        return Ok(Response::Rejected { validation }.to_line()?);
    }
    let published = connect()
        .await?
        .publish_population(GENERATION, base, monsters, rows)
        .await?;
    Ok(Response::publication(published).to_line()?)
}

fn generation_folder(configured: Option<OsString>) -> PathBuf {
    configured.map_or_else(|| PathBuf::from(GENERATION_FOLDER), PathBuf::from)
}

/// Why the publication is refused, if it is; an unusable generation folder is an error.
fn rejection(folder: &Path, monsters: &str, rows: &str) -> Result<Option<String>, Box<dyn Error>> {
    let mut generation =
        content::load_for_database(folder, GAME_PROFILE, None, None).map(|server| server.generation)?;
    if generation.name != GENERATION {
        return Err(format!("the generation folder holds {:?}, not {GENERATION:?}", generation.name).into());
    }
    if let Err(error) = generation.apply_population(monsters, rows) {
        return Ok(Some(error.to_string()));
    }
    let empty = generation.monsters.is_empty() || generation.spawns.is_empty();
    Ok(empty.then(|| format!("{GENERATION} needs at least one monster and one spawn")))
}

#[cfg(test)]
mod tests {
    use std::{fs, io};

    use super::*;

    fn season_one() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1")
    }

    #[test]
    fn a_population_with_unknown_fields_is_rejected_with_its_detail() {
        let detail = rejection(&season_one(), r#"[{"unexpected":1}]"#, "[]")
            .unwrap()
            .unwrap();

        assert!(detail.contains("unexpected"), "{detail}");
    }

    #[test]
    fn an_empty_population_is_rejected() {
        let detail = rejection(&season_one(), "[]", "[]").unwrap().unwrap();

        assert!(detail.contains("at least one"), "{detail}");
    }

    #[test]
    fn an_unusable_generation_folder_is_a_failure_not_a_rejection() {
        assert!(rejection(&season_one().join("absent"), "[]", "[]").is_err());
    }

    #[test]
    fn another_generation_cannot_validate_the_publication() -> io::Result<()> {
        let folder = std::env::temp_dir().join(format!("mu-spot-editor-{}", std::process::id()));
        copy(&season_one(), &folder)?;
        let manifest = folder.join("generation.toml");
        let renamed = fs::read_to_string(&manifest)?.replace("\"season-1\"", "\"season-2\"");
        fs::write(&manifest, renamed)?;

        let result = rejection(&folder, "[]", "[]");
        fs::remove_dir_all(&folder)?;

        let error = result.unwrap_err();
        assert!(error.to_string().contains("season-2"), "{error}");
        Ok(())
    }

    fn copy(from: &Path, to: &Path) -> io::Result<()> {
        fs::create_dir_all(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            let target = to.join(entry.file_name());
            if entry.file_type()?.is_dir() {
                copy(&entry.path(), &target)?;
            } else {
                fs::copy(entry.path(), target)?;
            }
        }
        Ok(())
    }

    #[test]
    fn the_generation_folder_defaults_to_season_one_unless_configured() {
        assert_eq!(generation_folder(None), Path::new("generations/season-1"));
        assert_eq!(
            generation_folder(Some("/srv/season-1".into())),
            Path::new("/srv/season-1")
        );
    }
}
