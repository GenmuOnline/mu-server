/// Which world a client chooses; it only identifies, and each owner declares its own limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WorldCode(u16);

impl WorldCode {
    pub const fn new(number: u16) -> WorldCode {
        WorldCode(number)
    }

    pub const fn number(self) -> u16 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_gives_back_its_number() {
        assert_eq!(WorldCode::new(300).number(), 300);
    }

    #[test]
    fn codes_are_ordered_by_number() {
        assert!(WorldCode::new(2) < WorldCode::new(10));
    }
}
