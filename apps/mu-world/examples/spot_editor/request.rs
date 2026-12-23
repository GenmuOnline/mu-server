use std::io::{self, Read};

use serde::Deserialize;
use serde_json::value::RawValue;
use thiserror::Error;

const MAX_REQUEST_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Debug, Error)]
pub(crate) enum RequestError {
    #[error("cannot read the request: {0}")]
    Read(#[from] io::Error),
    #[error("the request exceeds {MAX_REQUEST_BYTES} bytes")]
    TooLarge,
    #[error("invalid request: {0}")]
    Json(#[from] serde_json::Error),
    #[error("invalid request: action {action} requires or rejects other fields")]
    Fields { action: &'static str },
    #[error("invalid request: {field} must be an array")]
    NotAnArray { field: &'static str },
}

#[derive(Debug)]
pub(crate) enum Request<'a> {
    Read {
        revision: Option<i64>,
    },
    History,
    Publish {
        base: i64,
        monsters: &'a str,
        rows: &'a str,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Action {
    Read,
    History,
    Publish,
}

// A tagged enum buffers its content, which loses the borrowed `RawValue`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope<'a> {
    action: Action,
    revision: Option<i64>,
    base: Option<i64>,
    #[serde(borrow)]
    monsters: Option<&'a RawValue>,
    #[serde(borrow)]
    rows: Option<&'a RawValue>,
}

pub(crate) fn read_bytes(input: impl Read) -> Result<Vec<u8>, RequestError> {
    let mut bytes = Vec::new();
    input.take(MAX_REQUEST_BYTES + 1).read_to_end(&mut bytes)?;
    if u64::try_from(bytes.len()).map_or(true, |length| length > MAX_REQUEST_BYTES) {
        return Err(RequestError::TooLarge);
    }
    Ok(bytes)
}

pub(crate) fn parse(bytes: &[u8]) -> Result<Request<'_>, RequestError> {
    let envelope: Envelope<'_> = serde_json::from_slice(bytes)?;
    match envelope {
        Envelope {
            action: Action::Read,
            revision,
            base: None,
            monsters: None,
            rows: None,
        } => Ok(Request::Read { revision }),
        Envelope {
            action: Action::History,
            revision: None,
            base: None,
            monsters: None,
            rows: None,
        } => Ok(Request::History),
        Envelope {
            action: Action::Publish,
            revision: None,
            base: Some(base),
            monsters: Some(monsters),
            rows: Some(rows),
        } => Ok(Request::Publish {
            base,
            monsters: array("monsters", monsters)?,
            rows: array("rows", rows)?,
        }),
        Envelope { action, .. } => Err(RequestError::Fields { action: action.name() }),
    }
}

impl Action {
    fn name(&self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::History => "history",
            Self::Publish => "publish",
        }
    }
}

fn array<'a>(field: &'static str, value: &'a RawValue) -> Result<&'a str, RequestError> {
    let text = value.get();
    if text.starts_with('[') {
        Ok(text)
    } else {
        Err(RequestError::NotAnArray { field })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_without_a_revision_asks_for_the_latest() {
        let request = parse(br#"{"action":"read"}"#).unwrap();

        assert!(matches!(request, Request::Read { revision: None }));
    }

    #[test]
    fn read_selects_the_given_revision() {
        let request = parse(br#"{"action":"read","revision":2}"#).unwrap();

        assert!(matches!(request, Request::Read { revision: Some(2) }));
    }

    #[test]
    fn history_takes_no_other_field() {
        assert!(matches!(parse(br#"{"action":"history"}"#), Ok(Request::History)));
        assert!(matches!(
            parse(br#"{"action":"history","revision":1}"#),
            Err(RequestError::Fields { action: "history" })
        ));
    }

    #[test]
    fn publish_keeps_the_arrays_as_written() {
        let request = parse(br#"{"action":"publish","base":2,"monsters":[ {"a":1} ],"rows":[]}"#).unwrap();

        assert!(matches!(
            request,
            Request::Publish {
                base: 2,
                monsters: r#"[ {"a":1} ]"#,
                rows: "[]"
            }
        ));
    }

    #[test]
    fn publish_requires_the_base_and_both_arrays() {
        for text in [
            r#"{"action":"publish","monsters":[],"rows":[]}"#,
            r#"{"action":"publish","base":2,"rows":[]}"#,
            r#"{"action":"publish","base":2,"monsters":[]}"#,
        ] {
            assert!(
                matches!(parse(text.as_bytes()), Err(RequestError::Fields { action: "publish" })),
                "{text}"
            );
        }
    }

    #[test]
    fn publish_rejects_a_value_that_is_not_an_array() {
        let result = parse(br#"{"action":"publish","base":2,"monsters":[],"rows":{}}"#);

        assert!(matches!(result, Err(RequestError::NotAnArray { field: "rows" })));
    }

    #[test]
    fn malformed_requests_are_rejected() {
        for text in [
            "",
            "{}",
            r#"{"action":"delete"}"#,
            r#"{"action":"read","generation":"season-2"}"#,
            r#"{"action":"read","revision":1,"revision":2}"#,
            r#"{"action":"read"}{"action":"history"}"#,
        ] {
            assert!(matches!(parse(text.as_bytes()), Err(RequestError::Json(_))), "{text}");
        }
    }

    #[test]
    fn a_request_of_two_mebibytes_is_read_whole() {
        let bytes = read_bytes(io::repeat(b' ').take(2 * 1024 * 1024)).unwrap();

        assert_eq!(bytes.len(), 2 * 1024 * 1024);
    }

    #[test]
    fn a_larger_request_is_refused() {
        let result = read_bytes(io::repeat(b' '));

        assert!(matches!(result, Err(RequestError::TooLarge)));
    }
}
