//! Lets a test read the warnings an operator would see.

use std::fmt::Debug;
use std::sync::{Arc, LazyLock, Mutex};

use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::subscriber::{DefaultGuard, NoSubscriber};
use tracing::{Dispatch, Event, Level, Metadata, Subscriber};

// With one dispatcher alone, a thread without it can cache a warning as never wanted.
static SECOND_DISPATCH: LazyLock<Dispatch> = LazyLock::new(|| Dispatch::new(NoSubscriber::new()));

/// Collects the warnings of one module on this thread while the guard lives.
pub(crate) fn capture(module: &'static str) -> (Arc<Mutex<Vec<String>>>, DefaultGuard) {
    LazyLock::force(&SECOND_DISPATCH);
    let lines = Arc::new(Mutex::new(Vec::new()));
    let subscriber = Warnings {
        module,
        lines: lines.clone(),
    };
    (lines, tracing::subscriber::set_default(subscriber))
}

struct Warnings {
    module: &'static str,
    lines: Arc<Mutex<Vec<String>>>,
}

impl Subscriber for Warnings {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        *metadata.level() == Level::WARN && metadata.target() == self.module
    }

    fn event(&self, event: &Event<'_>) {
        let mut fields = WarningFields::default();
        event.record(&mut fields);
        fields.0.sort_unstable();
        self.lines.lock().unwrap().push(fields.0.join(" "));
    }

    fn new_span(&self, _: &Attributes<'_>) -> Id {
        panic!("these warnings must be events");
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
}

#[derive(Default)]
struct WarningFields(Vec<String>);

impl Visit for WarningFields {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        self.0.push(format!("{field}={value:?}"));
    }
}
