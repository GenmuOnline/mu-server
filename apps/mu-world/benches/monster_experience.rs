//! Cost of the experience rule: preparing it, and one evaluation in a fresh VM.

use std::hint::black_box;
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};

use criterion::{Criterion, criterion_group, criterion_main};
use mu_world::config::MonsterExperienceLimits;
use mu_world::measurement::{Death, Rule, minimum_memory, new_folder};

/// Name, contributors and party members of each fixture.
const DEATHS: [(&str, usize, Option<usize>); 3] = [
    ("individual", 1, None),
    ("party_of_five", 5, Some(5)),
    ("forty_contributors", 40, None),
];

fn season_one() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1")
}

fn must<T>(result: Result<T, String>) -> T {
    match result {
        Ok(value) => value,
        Err(error) => panic!("{error}"),
    }
}

fn prepare(criterion: &mut Criterion) {
    let budget = MonsterExperienceLimits::default();
    criterion.bench_function("prepare/load", |bench| {
        bench.iter(|| black_box(must(Rule::load(&season_one(), &budget))));
    });
}

fn evaluate(criterion: &mut Criterion) {
    let budget = MonsterExperienceLimits::default();
    let rule = must(Rule::load(&season_one(), &budget));
    for (name, contributors, members) in DEATHS {
        let death = must(Death::new(contributors, members));
        println!(
            "{name}: lent data {} bytes, smallest VM budget {} bytes",
            death.lent_bytes(),
            must(minimum_memory(&season_one(), &budget, &death)),
        );
        criterion.bench_function(&format!("evaluate/{name}"), |bench| {
            bench.iter(|| black_box(must(rule.evaluate(black_box(&death)))));
        });
    }
}

/// A rule which never ends costs its whole execution budget.
fn runaway(criterion: &mut Criterion) {
    let folder = match new_folder(&std::env::temp_dir(), "mu-experience-bench") {
        Ok(folder) => folder,
        Err(error) => panic!("cannot create a scratch folder: {error}"),
    };
    let scripts = folder.join("scripts");
    let source = "MUna.on_monster_experience(function() while true do end end)";
    let written = std::fs::create_dir_all(&scripts)
        .and_then(|()| std::fs::write(scripts.join("monster_experience.luau"), source));
    if let Err(error) = written {
        panic!("cannot write the runaway rule: {error}");
    }
    let budget = MonsterExperienceLimits {
        execution_milliseconds: NonZeroU64::MIN.saturating_add(199),
        ..MonsterExperienceLimits::default()
    };
    let rule = must(Rule::load(&folder, &budget));
    let death = must(Death::new(1, None));
    let mut group = criterion.benchmark_group("runaway");
    group.sample_size(10);
    group.bench_function("until_the_deadline", |bench| {
        bench.iter(|| black_box(rule.evaluate(&death)).is_err());
    });
    group.finish();
    let _ = std::fs::remove_dir_all(&folder);
}

criterion_group!(benches, prepare, evaluate, runaway);
criterion_main!(benches);
