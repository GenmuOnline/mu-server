use std::num::{NonZeroU16, NonZeroUsize};
use std::sync::Arc;
use std::time::Duration;

use game::{MAX_CARRIED_ZEN, VaultFee};
use muna::{Module, VaultWithdrawalFee, VaultWithdrawalKind};
use tokio::sync::Semaphore;
use tokio::time::timeout_at;
use tokio_util::task::AbortOnDropHandle;
use tracing::warn;

use crate::config::{VaultConfig, VaultFeeModuleConfig};
use crate::luau_module::{Scripts, exhausted_budget, limits};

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
    pub(crate) fn prepare(config: &VaultConfig, scripts: &Scripts) -> Result<Self, String> {
        match (&config.fee_module, config.withdrawal_fee_zen) {
            (None, None) => Ok(Self::Default),
            (None, Some(zen)) => Ok(Self::Fixed(zen)),
            (Some(settings), None) => ScriptFees::prepare(settings, scripts)
                .map(Self::Script)
                .map_err(|error| {
                    let duration = Duration::from_millis(settings.execution_milliseconds.get());
                    let limit = exhausted_budget(&error, "vaults.fee_module", settings.memory_bytes, duration);
                    format!("{error}{limit}")
                }),
            (Some(_), Some(_)) => Err("choose one of vaults.fee_module and vaults.withdrawal_fee_zen".to_owned()),
        }
    }

    /// The slots for concurrent evaluations are the world's, whatever rule is in force.
    pub(crate) fn share_slots_of(&mut self, running: &Self) {
        if let (Self::Script(next), Self::Script(running)) = (self, running) {
            next.concurrency = Arc::clone(&running.concurrency);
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
    fn prepare(config: &VaultFeeModuleConfig, scripts: &Scripts) -> Result<Self, String> {
        let name = content::diagnostic_path(&config.path);
        let duration = Duration::from_millis(config.execution_milliseconds.get());
        let source = scripts
            .read(&config.path, config.memory_bytes.get())
            .map_err(|error| format!("{name}: {error}"))?
            .text;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::luau_module::captured_warnings::capture;
    use std::path::{Path, PathBuf};
    use std::sync::mpsc;
    use std::thread;
    use std::time::Instant;

    #[test]
    fn startup_rejects_a_vault_rule_that_always_raises() {
        let config = test_fee_config("failing_vault_fee.luau");
        let error = VaultFees::prepare(&config, &test_scripts())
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
            let _ = send.send(VaultFees::prepare(&config, &test_scripts()).err());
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
        let fees = VaultFees::prepare(&config, &test_scripts()).unwrap();
        let VaultFees::Script(script) = &fees else {
            panic!("expected a scripted fee");
        };
        let _permit = script.concurrency.try_acquire().unwrap();
        let (warnings, _subscriber) = capture("mu_world::vault_fee");

        assert!(fees.quote(1, false, VaultWithdrawalKind::Zen).await.is_none());
        assert_eq!(
            *warnings.lock().unwrap(),
            ["concurrent_evaluations=1 message=vault fee evaluation refused: all slots are busy"]
        );
    }

    fn shared_fixtures() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/shared")
    }

    fn test_scripts() -> Scripts {
        Scripts::of(&shared_fixtures())
    }

    fn test_fee_config(file: &str) -> VaultConfig {
        VaultConfig {
            fee_module: Some(VaultFeeModuleConfig {
                path: shared_fixtures().join("scripts").join(file),
                memory_bytes: NonZeroUsize::new(4_194_304).unwrap(),
                execution_milliseconds: 2_000.try_into().unwrap(),
                concurrent_evaluations: 1.try_into().unwrap(),
            }),
            ..VaultConfig::default()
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
