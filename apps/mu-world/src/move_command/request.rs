use game::Cell;

const USAGE: &str = "Use /move <map> or /move <character> <map> <x> <y>.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MoveRequest<'a> {
    Travel { map: &'a str },
    Staff(StaffRequest<'a>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct StaffRequest<'a> {
    pub(super) target: &'a str,
    pub(super) map: &'a str,
    pub(super) x: &'a str,
    pub(super) y: &'a str,
    pub(super) cell: Cell,
}

impl<'a> MoveRequest<'a> {
    pub(super) fn parse(arguments: &'a str) -> Result<Self, &'static str> {
        let mut words = arguments.split_whitespace();
        match (words.next(), words.next(), words.next(), words.next(), words.next()) {
            (Some(map), None, None, None, None) => Ok(Self::Travel { map }),
            (Some(target), Some(map), Some(x), Some(y), None) => Ok(Self::Staff(StaffRequest {
                target,
                map,
                x,
                y,
                cell: coordinates(x, y)?,
            })),
            _ => Err(USAGE),
        }
    }
}

fn coordinates(x: &str, y: &str) -> Result<Cell, &'static str> {
    match (x.parse(), y.parse()) {
        (Ok(x), Ok(y)) => Ok(Cell { x, y }),
        _ => Err("Coordinates must be integers from 0 to 255."),
    }
}

#[cfg(test)]
mod tests {
    use super::MoveRequest;

    #[test]
    fn one_map_argument_is_travel_and_four_valid_arguments_are_staff() {
        assert_eq!(MoveRequest::parse("0"), Ok(MoveRequest::Travel { map: "0" }));
        assert!(matches!(
            MoveRequest::parse("Alice lorencia 0 255"),
            Ok(MoveRequest::Staff(_))
        ));
        for arguments in ["", "Alice lorencia", "Alice 0 1", "Alice 0 1 2 3"] {
            assert!(MoveRequest::parse(arguments).is_err());
        }
    }

    #[test]
    fn malformed_staff_coordinates_cannot_fall_back_to_self_travel() {
        for arguments in ["Alice 0 -1 0", "Alice 0 0 256", "Alice 0 1.5 2", "Alice 0 x y"] {
            assert_eq!(
                MoveRequest::parse(arguments),
                Err("Coordinates must be integers from 0 to 255."),
                "{arguments:?}"
            );
        }
    }
}
