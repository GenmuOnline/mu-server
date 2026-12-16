//! What the console prints about the worlds and the connections.

use runtime::{CloseReason, Stats};

use crate::directory::{Directory, World, WorldState};

pub const HELP: &str = "worlds   the worlds and their state\n\
                        status   connections, how many were closed for each reason, and log lines lost\n\
                        reload   read the configuration file again\n\
                        help     this list\n\
                        quit     stop the server";

pub fn describe_worlds(directory: &Directory) -> String {
    if directory.worlds().is_empty() {
        return "no worlds configured".to_owned();
    }
    directory
        .worlds()
        .iter()
        .map(describe_world)
        .collect::<Vec<_>>()
        .join("\n")
}

fn describe_world(world: &World) -> String {
    let state = match world.state {
        WorldState::Open { .. } => "open",
        WorldState::Full => "full",
        WorldState::Closed => "closed",
    };
    let hidden = if world.visible { "" } else { " (hidden)" };
    format!(
        "{:>3}  {}  {}:{}  {state}{hidden}",
        world.code, world.name, world.host, world.port
    )
}

pub fn describe_status(stats: &Stats, lost_log_lines: usize) -> String {
    let mut lines = vec![format!("connections: {}", stats.connections())];
    lines.extend(CloseReason::ALL.map(|reason| format!("closed, {}: {}", reason.name(), stats.closed(reason))));
    lines.push(format!("log lines lost: {lost_log_lines}"));
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world(code: u16, name: &str, state: WorldState, visible: bool) -> World {
        World {
            code,
            name: name.into(),
            host: "192.0.2.10".into(),
            port: 55901,
            state,
            visible,
        }
    }

    #[test]
    fn lists_each_world_with_its_state() {
        let directory = Directory::new(vec![
            world(1, "Second", WorldState::Full, true),
            world(0, "Main", WorldState::Open { load: 0 }, true),
            world(7, "Test", WorldState::Closed, false),
        ]);
        let expected = "  0  Main  192.0.2.10:55901  open\n  1  Second  192.0.2.10:55901  full\n  7  Test  192.0.2.10:55901  closed (hidden)";
        assert_eq!(describe_worlds(&directory), expected);
    }

    #[test]
    fn says_so_when_there_are_no_worlds() {
        assert_eq!(describe_worlds(&Directory::new(vec![])), "no worlds configured");
    }

    #[test]
    fn counts_the_closes_of_each_reason() {
        let stats = Stats::default();
        let text = describe_status(&stats, 0);
        assert!(text.starts_with("connections: 0\n"));
        assert_eq!(text.lines().count(), 2 + CloseReason::ALL.len());
        assert!(text.contains("closed, bad packet: 0"));
    }

    #[test]
    fn says_how_many_log_lines_were_lost() {
        let text = describe_status(&Stats::default(), 3);
        assert!(text.ends_with("\nlog lines lost: 3"), "{text}");
    }
}
