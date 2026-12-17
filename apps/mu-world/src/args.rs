use std::path::PathBuf;

const DEFAULT_CONFIG: &str = "config/mu-world.toml";

pub const USAGE: &str = "usage: mu-world [--config PATH]";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Args {
    pub config: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ArgsError {
    #[error("{0} needs a value")]
    MissingValue(&'static str),
    #[error("unknown argument `{0}`")]
    Unknown(String),
}

impl Args {
    pub fn parse(mut arguments: impl Iterator<Item = String>) -> Result<Self, ArgsError> {
        let mut config = PathBuf::from(DEFAULT_CONFIG);
        while let Some(argument) = arguments.next() {
            match argument.as_str() {
                "--config" => config = arguments.next().ok_or(ArgsError::MissingValue("--config"))?.into(),
                _ => return Err(ArgsError::Unknown(argument)),
            }
        }
        Ok(Self { config })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(arguments: &[&str]) -> Result<Args, ArgsError> {
        Args::parse(arguments.iter().map(|argument| (*argument).to_owned()))
    }

    #[test]
    fn reads_the_config_path() {
        assert_eq!(
            parse(&["--config", "here.toml"]),
            Ok(Args {
                config: "here.toml".into()
            })
        );
    }

    #[test]
    fn has_a_default_path() {
        assert_eq!(
            parse(&[]),
            Ok(Args {
                config: DEFAULT_CONFIG.into()
            })
        );
    }

    #[test]
    fn rejects_a_path_that_is_missing() {
        assert_eq!(parse(&["--config"]), Err(ArgsError::MissingValue("--config")));
    }

    #[test]
    fn rejects_what_it_does_not_know() {
        assert_eq!(parse(&["--port", "1"]), Err(ArgsError::Unknown("--port".into())));
    }
}
