pub mod allowlist;
pub mod create;
pub mod delete;
pub mod get;
pub mod index;
pub mod list;
pub mod update;

use clap::ValueEnum;
use doublezero_serviceability::state::multicastgroup::{
    AUTOSUBSCRIBE_ALL, AUTOSUBSCRIBE_PUBLISHER, AUTOSUBSCRIBE_SUBSCRIBER,
};

/// The roles of a multicast group that `doublezero connect ibrl` joins automatically.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Autosubscribe {
    /// Join no role automatically
    None,
    /// Subscribe a user that the access pass allows to subscribe
    Subscriber,
    /// Publish for a user that the access pass allows to publish
    Publisher,
    /// Join both roles that the access pass allows
    Both,
}

impl Autosubscribe {
    pub fn bits(self) -> u8 {
        match self {
            Autosubscribe::None => 0,
            Autosubscribe::Subscriber => AUTOSUBSCRIBE_SUBSCRIBER,
            Autosubscribe::Publisher => AUTOSUBSCRIBE_PUBLISHER,
            Autosubscribe::Both => AUTOSUBSCRIBE_ALL,
        }
    }
}

/// The name of a stored `autosubscribe` value, as `get` and `list` show it.
pub fn autosubscribe_name(bits: u8) -> String {
    match bits {
        0 => "none".to_string(),
        AUTOSUBSCRIBE_SUBSCRIBER => "subscriber".to_string(),
        AUTOSUBSCRIBE_PUBLISHER => "publisher".to_string(),
        AUTOSUBSCRIBE_ALL => "both".to_string(),
        other => format!("{other:#04x}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_autosubscribe_name_round_trips_every_choice() {
        for choice in [
            Autosubscribe::None,
            Autosubscribe::Subscriber,
            Autosubscribe::Publisher,
            Autosubscribe::Both,
        ] {
            let name = autosubscribe_name(choice.bits());
            assert_eq!(Autosubscribe::from_str(&name, false), Ok(choice));
        }
        assert_eq!(autosubscribe_name(0x04), "0x04");
    }
}
