use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

const IPV4_PREFIX: u32 = 24;
const IPV6_PREFIX: u32 = 48;

/// The network a client comes from, never its full address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ClientNetwork {
    first: IpAddr,
    prefix: u32,
}

impl ClientNetwork {
    pub(crate) fn of(address: IpAddr) -> Self {
        match address.to_canonical() {
            IpAddr::V4(address) => Self {
                first: Ipv4Addr::from_bits(address.to_bits() & (u32::MAX << (u32::BITS - IPV4_PREFIX))).into(),
                prefix: IPV4_PREFIX,
            },
            IpAddr::V6(address) => Self {
                first: Ipv6Addr::from_bits(address.to_bits() & (u128::MAX << (u128::BITS - IPV6_PREFIX))).into(),
                prefix: IPV6_PREFIX,
            },
        }
    }
}

impl fmt::Display for ClientNetwork {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}/{}", self.first, self.prefix)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn network_of(address: &str) -> String {
        ClientNetwork::of(address.parse().unwrap()).to_string()
    }

    #[test]
    fn keeps_the_first_24_bits_of_an_ipv4_address() {
        assert_eq!(network_of("192.0.2.77"), "192.0.2.0/24");
    }

    #[test]
    fn keeps_the_first_48_bits_of_an_ipv6_address() {
        assert_eq!(network_of("2001:db8:1:2:3:4:5:6"), "2001:db8:1::/48");
    }

    #[test]
    fn treats_an_ipv4_client_on_an_ipv6_socket_as_ipv4() {
        assert_eq!(network_of("::ffff:192.0.2.77"), "192.0.2.0/24");
    }
}
