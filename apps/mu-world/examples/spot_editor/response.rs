use serde::Serialize;
use serde_json::value::RawValue;

pub(crate) const FAILURE: &str = r#"{"error":true}"#;

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub(crate) enum Response<'a> {
    Population {
        revision: i64,
        monsters: &'a RawValue,
        rows: &'a RawValue,
    },
    History {
        revisions: Vec<i64>,
    },
    Published {
        revision: i64,
    },
    Conflict {
        conflict: bool,
    },
    Rejected {
        validation: String,
    },
}

impl<'a> Response<'a> {
    pub(crate) fn population(revision: i64, monsters: &'a str, rows: &'a str) -> Result<Self, serde_json::Error> {
        Ok(Self::Population {
            revision,
            monsters: serde_json::from_str(monsters)?,
            rows: serde_json::from_str(rows)?,
        })
    }

    pub(crate) fn publication(revision: Option<i64>) -> Self {
        match revision {
            Some(revision) => Self::Published { revision },
            None => Self::Conflict { conflict: true },
        }
    }

    pub(crate) fn to_line(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_population_carries_its_arrays_as_json() {
        let response = Response::population(2, r#"[{"a": 1}]"#, "[]").unwrap();

        assert_eq!(
            response.to_line().unwrap(),
            r#"{"revision":2,"monsters":[{"a": 1}],"rows":[]}"#
        );
    }

    #[test]
    fn a_stored_text_that_is_not_json_is_an_error() {
        assert!(Response::population(2, "[", "[]").is_err());
    }

    #[test]
    fn history_lists_the_revisions() {
        let response = Response::History {
            revisions: vec![3, 2, 1],
        };

        assert_eq!(response.to_line().unwrap(), r#"{"revisions":[3,2,1]}"#);
    }

    #[test]
    fn publishing_reports_the_new_revision() {
        assert_eq!(Response::publication(Some(3)).to_line().unwrap(), r#"{"revision":3}"#);
    }

    #[test]
    fn a_rejected_publication_reports_the_detail() {
        let response = Response::Rejected {
            validation: "unknown map 7".to_owned(),
        };

        assert_eq!(response.to_line().unwrap(), r#"{"validation":"unknown map 7"}"#);
    }

    #[test]
    fn a_stale_base_reports_a_conflict() {
        assert_eq!(Response::publication(None).to_line().unwrap(), r#"{"conflict":true}"#);
    }
}
