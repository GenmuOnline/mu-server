use std::fs::File;
use std::io::Read;
use std::num::{NonZeroU16, NonZeroUsize};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use game::{MAX_CARRIED_ZEN, VaultFee};
use muna::{Limits, Module, VaultWithdrawalFee, VaultWithdrawalKind};
use tokio::sync::Semaphore;
use tokio::time::timeout_at;
use tokio_util::task::AbortOnDropHandle;
use tracing::warn;

use crate::config::{VaultConfig, VaultFeeModuleConfig};

pub(crate) enum VaultFees {
    Default,
    Fixed(u32),
    Script(ScriptFees),
}

pub(crate) struct ScriptFees {
    module: Module,
    memory_bytes: NonZeroUsize,
    duration: Duration,
    concurrent_evaluations: NonZeroU16,
    concurrency: Arc<Semaphore>,
}

impl VaultFees {
    pub(crate) fn prepare(config: &VaultConfig) -> Result<Self, String> {
        match (&config.fee_module, config.withdrawal_fee_zen) {
            (None, None) => Ok(Self::Default),
            (None, Some(zen)) => Ok(Self::Fixed(zen)),
            (Some(settings), None) => ScriptFees::prepare(settings).map(Self::Script),
            (Some(_), Some(_)) => Err("choose one of vaults.fee_module and vaults.withdrawal_fee_zen".to_owned()),
        }
    }

    pub(crate) async fn quote(&self, level: u16, has_pin: bool, kind: VaultWithdrawalKind) -> Option<VaultFee> {
        match self {
            Self::Default => Some(VaultFee::withdrawal(level, true, has_pin)),
            Self::Fixed(zen) => Some(VaultFee::fixed(*zen)),
            Self::Script(script) => script
                .quote(withdrawal_input(level, has_pin, kind))
                .await
                .map(VaultFee::fixed),
        }
    }
}

impl ScriptFees {
    fn prepare(config: &VaultFeeModuleConfig) -> Result<Self, String> {
        let name = content::diagnostic_path(&config.path);
        let duration = Duration::from_millis(config.execution_milliseconds.get());
        let source = read_module(&config.path, config.memory_bytes).map_err(|error| format!("{name}: {error}"))?;
        let limit = limits(config.memory_bytes, duration)
            .ok_or_else(|| format!("{name}: vault fee deadline is out of range"))?;
        let module = Module::compile(&name, &source, limit.deadline).map_err(|error| error.to_string())?;
        module
            .validate_vault_withdrawal_fee(limit)
            .map_err(|error| error.to_string())?;
        for kind in [VaultWithdrawalKind::Item, VaultWithdrawalKind::Zen] {
            let limit = limits(config.memory_bytes, duration)
                .ok_or_else(|| format!("{name}: vault fee deadline is out of range"))?;
            module
                .vault_withdrawal_fee(withdrawal_input(1, false, kind), limit)
                .map_err(|error| format!("{name}: vault fee startup sample for {kind:?} failed: {error}"))?;
        }
        Ok(Self {
            module,
            memory_bytes: config.memory_bytes,
            duration,
            concurrent_evaluations: config.concurrent_evaluations,
            concurrency: Arc::new(Semaphore::new(usize::from(config.concurrent_evaluations.get()))),
        })
    }

    async fn quote(&self, input: VaultWithdrawalFee) -> Option<u32> {
        let permit = self
            .concurrency
            .clone()
            .try_acquire_owned()
            .inspect_err(|_| {
                warn!(
                    concurrent_evaluations = self.concurrent_evaluations.get(),
                    "vault fee evaluation refused: all slots are busy"
                );
            })
            .ok()?;
        let limit = limits(self.memory_bytes, self.duration)?;
        let module = self.module.clone();
        let worker = AbortOnDropHandle::new(tokio::task::spawn_blocking(move || {
            let _permit = permit;
            module.vault_withdrawal_fee(input, limit)
        }));
        let VaultWithdrawalFee {
            level, has_pin, kind, ..
        } = input;
        timeout_at(limit.deadline.into(), worker)
            .await
            .inspect_err(|error| warn!(%error, level, has_pin, ?kind, "vault fee evaluation exceeded its deadline"))
            .ok()?
            .inspect_err(|error| warn!(%error, level, has_pin, ?kind, "vault fee worker failed"))
            .ok()?
            .inspect_err(|error| warn!(%error, level, has_pin, ?kind, "vault fee rule failed"))
            .ok()
    }
}

fn withdrawal_input(level: u16, has_pin: bool, kind: VaultWithdrawalKind) -> VaultWithdrawalFee {
    VaultWithdrawalFee {
        level,
        has_pin,
        kind,
        default_fee_zen: VaultFee::withdrawal(level, true, has_pin).amount(),
        max_zen: MAX_CARRIED_ZEN,
    }
}

fn limits(memory_bytes: NonZeroUsize, duration: Duration) -> Option<Limits> {
    let deadline = Instant::now().checked_add(duration)?;
    Some(Limits { memory_bytes, deadline })
}

fn read_module(path: &Path, maximum: NonZeroUsize) -> Result<String, String> {
    if !path.metadata().map_err(|error| error.to_string())?.is_file() {
        return Err("expected a regular Luau file".to_owned());
    }
    let mut bytes = Vec::new();
    let limit = u64::try_from(maximum.get()).unwrap_or(u64::MAX).saturating_add(1);
    File::open(path)
        .and_then(|file| file.take(limit).read_to_end(&mut bytes))
        .map_err(|error| error.to_string())?;
    if bytes.len() > maximum.get() {
        return Err(format!("Luau source exceeds the {}-byte budget", maximum.get()));
    }
    String::from_utf8(bytes).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Debug;
    use std::sync::{Mutex, mpsc};
    use std::thread;
    use tracing::field::{Field, Visit};
    use tracing::span::{Attributes, Id, Record};
    use tracing::{Event, Level, Metadata, Subscriber};

    #[test]
    fn startup_rejects_a_vault_rule_that_always_raises() {
        let config = test_fee_config("failing_vault_fee.luau");
        let error = VaultFees::prepare(&config)
            .err()
            .expect("a rule that cannot quote must prevent startup");
        assert!(error.contains("failing_vault_fee.luau"), "{error}");
        assert!(error.contains("cannot quote a withdrawal"), "{error}");
    }

    #[test]
    fn startup_rejects_a_vault_rule_that_never_ends() {
        let mut config = test_fee_config("looping_vault_fee.luau");
        config.fee_module.as_mut().unwrap().execution_milliseconds = 100.try_into().unwrap();
        let (send, receive) = mpsc::channel();
        // The test must be able to time out even if preparation never returns.
        thread::spawn(move || {
            let _ = send.send(VaultFees::prepare(&config).err());
        });

        let error = receive
            .recv_timeout(Duration::from_secs(1))
            .expect("vault fee preparation must finish within the outer timeout")
            .expect("a looping rule must prevent startup");
        assert!(error.contains("looping_vault_fee.luau"), "{error}");
        assert!(error.contains("vault fee startup sample for Item failed"), "{error}");
    }

    #[tokio::test]
    async fn a_busy_fee_module_logs_its_concurrency_when_it_refuses_a_quote() {
        let config = test_fee_config("vault_fee.luau");
        let fees = VaultFees::prepare(&config).unwrap();
        let VaultFees::Script(script) = &fees else {
            panic!("expected a scripted fee");
        };
        let _permit = script.concurrency.try_acquire().unwrap();
        let warnings = Arc::new(Mutex::new(Vec::new()));
        let _subscriber = tracing::subscriber::set_default(FeeWarnings(warnings.clone()));

        assert!(fees.quote(1, false, VaultWithdrawalKind::Zen).await.is_none());
        assert_eq!(
            *warnings.lock().unwrap(),
            ["concurrent_evaluations=1 message=vault fee evaluation refused: all slots are busy"]
        );
    }

    fn test_fee_config(file: &str) -> VaultConfig {
        VaultConfig {
            fee_module: Some(VaultFeeModuleConfig {
                path: Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/shared").join(file),
                memory_bytes: NonZeroUsize::new(4_194_304).unwrap(),
                execution_milliseconds: 2_000.try_into().unwrap(),
                concurrent_evaluations: 1.try_into().unwrap(),
            }),
            ..VaultConfig::default()
        }
    }

    struct FeeWarnings(Arc<Mutex<Vec<String>>>);

    impl Subscriber for FeeWarnings {
        fn enabled(&self, metadata: &Metadata<'_>) -> bool {
            *metadata.level() == Level::WARN && metadata.target() == module_path!().trim_end_matches("::tests")
        }

        fn event(&self, event: &Event<'_>) {
            let mut fields = WarningFields::default();
            event.record(&mut fields);
            fields.0.sort_unstable();
            self.0.lock().unwrap().push(fields.0.join(" "));
        }

        fn new_span(&self, _: &Attributes<'_>) -> Id {
            panic!("fee warnings must be events");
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

    #[tokio::test]
    async fn an_interrupted_vault_quote_releases_capacity_for_the_next_request() {
        let source = "MUna.on_vault_withdrawal_fee(function(withdrawal) if withdrawal.has_pin then while true do end end return 7 end)";
        let module = Module::compile("vault_fee.luau", source, Instant::now() + Duration::from_secs(5)).unwrap();
        let script = ScriptFees {
            module,
            memory_bytes: NonZeroUsize::new(4_194_304).unwrap(),
            duration: Duration::from_millis(100),
            concurrent_evaluations: NonZeroU16::MIN,
            concurrency: Arc::new(Semaphore::new(1)),
        };
        let input = VaultWithdrawalFee {
            level: 1,
            has_pin: true,
            kind: VaultWithdrawalKind::Item,
            default_fee_zen: 1,
            max_zen: 100,
        };
        assert_eq!(script.quote(input).await, None);
        let permit = tokio::time::timeout(Duration::from_secs(2), script.concurrency.acquire())
            .await
            .unwrap()
            .unwrap();
        drop(permit);
        assert_eq!(
            script
                .quote(VaultWithdrawalFee {
                    has_pin: false,
                    ..input
                })
                .await,
            Some(7)
        );
    }
}
