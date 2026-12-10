use crate::{
    error::{DoubleZeroError, Validate},
    state::accounttype::AccountType,
};
use borsh::{BorshDeserialize, BorshSerialize};
use solana_program::{
    account_info::AccountInfo, hash::hashv, msg, program_error::ProgramError, pubkey::Pubkey,
};
use std::{fmt, net::Ipv4Addr};

/// `MulticastGroup::autosubscribe` bit: `doublezero connect ibrl` subscribes a user that the
/// access pass allows to subscribe.
pub const AUTOSUBSCRIBE_SUBSCRIBER: u8 = 0x01;
/// `MulticastGroup::autosubscribe` bit: `doublezero connect ibrl` adds a user that the access pass
/// allows to publish as a publisher.
pub const AUTOSUBSCRIBE_PUBLISHER: u8 = 0x02;
/// Every defined `autosubscribe` bit. The program refuses a value with any other bit set.
pub const AUTOSUBSCRIBE_ALL: u8 = AUTOSUBSCRIBE_SUBSCRIBER | AUTOSUBSCRIBE_PUBLISHER;

#[repr(u8)]
#[derive(BorshSerialize, BorshDeserialize, Debug, Copy, Clone, PartialEq, Default)]
#[borsh(use_discriminant = true)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum MulticastGroupStatus {
    PendingDeprecated = 0, // deprecated; unreachable for new accounts
    #[default]
    Activated = 1,
    Suspended = 2,
    Deleting = 3,
    RejectedDeprecated = 4, // deprecated; unreachable for new accounts
}

impl From<u8> for MulticastGroupStatus {
    fn from(value: u8) -> Self {
        match value {
            0 => MulticastGroupStatus::PendingDeprecated,
            1 => MulticastGroupStatus::Activated,
            2 => MulticastGroupStatus::Suspended,
            3 => MulticastGroupStatus::Deleting,
            4 => MulticastGroupStatus::RejectedDeprecated,
            _ => MulticastGroupStatus::PendingDeprecated,
        }
    }
}

impl fmt::Display for MulticastGroupStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MulticastGroupStatus::PendingDeprecated => write!(f, "pending (deprecated)"),
            MulticastGroupStatus::Activated => write!(f, "activated"),
            MulticastGroupStatus::Suspended => write!(f, "suspended"),
            MulticastGroupStatus::Deleting => write!(f, "deleting"),
            MulticastGroupStatus::RejectedDeprecated => write!(f, "rejected (deprecated)"),
        }
    }
}

#[derive(BorshSerialize, Debug, PartialEq, Clone)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MulticastGroup {
    pub account_type: AccountType, // 1
    #[cfg_attr(
        feature = "serde",
        serde(
            serialize_with = "doublezero_program_common::serializer::serialize_pubkey_as_string",
            deserialize_with = "doublezero_program_common::serializer::deserialize_pubkey_from_string"
        )
    )]
    pub owner: Pubkey, // 32
    pub index: u128,               // 16
    pub bump_seed: u8,             // 1
    #[cfg_attr(
        feature = "serde",
        serde(
            serialize_with = "doublezero_program_common::serializer::serialize_pubkey_as_string",
            deserialize_with = "doublezero_program_common::serializer::deserialize_pubkey_from_string"
        )
    )]
    pub tenant_pk: Pubkey, // 32
    pub multicast_ip: Ipv4Addr,    // 4
    pub max_bandwidth: u64,        // 8
    pub status: MulticastGroupStatus, // 1
    pub code: String,              // 4 + len
    pub publisher_count: u32,      // 4
    pub subscriber_count: u32,     // 4
    #[cfg_attr(
        feature = "serde",
        serde(
            serialize_with = "doublezero_program_common::serializer::serialize_pubkey_as_string",
            deserialize_with = "doublezero_program_common::serializer::deserialize_pubkey_from_string"
        )
    )]
    /// The `BuilderBond` whose mirror admitted this group's create, or zero for a group an admin
    /// created. A bonded group's owner is a builder whose rights came from a bond rather than from an
    /// admin, so the allowlist processors give it less than they give the owner of an admin-created
    /// group. It also lets cleanup find a bond's groups once the bond is gone.
    pub bond_ref: Pubkey, // 32
    pub private: bool,             // 1
    pub max_publishers: u32,       // 4, applies to a private group only
    pub max_subscribers: u32,      // 4, applies to a private group only
    pub feed_count: u32,           // 4, the feeds that list this group
    /// The roles that `doublezero connect ibrl` joins automatically, as `AUTOSUBSCRIBE_*` bits.
    /// Zero, the default, joins no role.
    pub autosubscribe: u8, // 1
}

impl fmt::Display for MulticastGroup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "MulticastGroup {{ \
                account_type: {}, \
                owner: {}, \
                index: {}, \
                bump_seed: {}, \
                tenant_pk: {}, \
                multicast_ip: {}, \
                max_bandwidth: {}, \
                status: {}, \
                code: \"{}\", \
                publisher_count: {}, \
                subscriber_count: {}, \
                bond_ref: {}, \
                private: {}, \
                max_publishers: {}, \
                max_subscribers: {}, \
                feed_count: {}, \
                autosubscribe: {} \
            }}",
            self.account_type,
            self.owner,
            self.index,
            self.bump_seed,
            self.tenant_pk,
            self.multicast_ip,
            self.max_bandwidth,
            self.status,
            self.code,
            self.publisher_count,
            self.subscriber_count,
            self.bond_ref,
            self.private,
            self.max_publishers,
            self.max_subscribers,
            self.feed_count,
            self.autosubscribe
        )
    }
}

impl MulticastGroup {
    /// The SHA-256 hash of the private flag and the two caps. `UpdateMulticastGroup` compares the
    /// hash of the stored values with the hash of the values its caller read.
    pub fn private_caps_hash(private: bool, max_publishers: u32, max_subscribers: u32) -> [u8; 32] {
        hashv(&[
            &[private as u8],
            &max_publishers.to_le_bytes(),
            &max_subscribers.to_le_bytes(),
        ])
        .to_bytes()
    }
}

impl Default for MulticastGroup {
    fn default() -> Self {
        Self {
            account_type: AccountType::MulticastGroup,
            owner: Pubkey::default(),
            index: 0,
            bump_seed: 0,
            tenant_pk: Pubkey::default(),
            multicast_ip: Ipv4Addr::new(0, 0, 0, 0),
            max_bandwidth: 0,
            status: MulticastGroupStatus::Activated,
            code: String::new(),
            publisher_count: 0,
            subscriber_count: 0,
            bond_ref: Pubkey::default(),
            private: false,
            max_publishers: 0,
            max_subscribers: 0,
            feed_count: 0,
            autosubscribe: 0,
        }
    }
}

impl TryFrom<&[u8]> for MulticastGroup {
    type Error = ProgramError;

    fn try_from(mut data: &[u8]) -> Result<Self, Self::Error> {
        let out = Self {
            account_type: BorshDeserialize::deserialize(&mut data).unwrap_or_default(),
            owner: BorshDeserialize::deserialize(&mut data).unwrap_or_default(),
            index: BorshDeserialize::deserialize(&mut data).unwrap_or_default(),
            bump_seed: BorshDeserialize::deserialize(&mut data).unwrap_or_default(),
            tenant_pk: BorshDeserialize::deserialize(&mut data).unwrap_or_default(),
            multicast_ip: BorshDeserialize::deserialize(&mut data).unwrap_or([0, 0, 0, 0].into()),
            max_bandwidth: BorshDeserialize::deserialize(&mut data).unwrap_or_default(),
            status: BorshDeserialize::deserialize(&mut data).unwrap_or_default(),
            code: BorshDeserialize::deserialize(&mut data).unwrap_or_default(),
            publisher_count: BorshDeserialize::deserialize(&mut data).unwrap_or_default(),
            subscriber_count: BorshDeserialize::deserialize(&mut data).unwrap_or_default(),
            bond_ref: BorshDeserialize::deserialize(&mut data).unwrap_or_default(),
            private: BorshDeserialize::deserialize(&mut data).unwrap_or_default(),
            max_publishers: BorshDeserialize::deserialize(&mut data).unwrap_or_default(),
            max_subscribers: BorshDeserialize::deserialize(&mut data).unwrap_or_default(),
            feed_count: BorshDeserialize::deserialize(&mut data).unwrap_or_default(),
            autosubscribe: BorshDeserialize::deserialize(&mut data).unwrap_or_default(),
        };

        if out.account_type != AccountType::MulticastGroup {
            return Err(ProgramError::InvalidAccountData);
        }

        Ok(out)
    }
}

impl TryFrom<&AccountInfo<'_>> for MulticastGroup {
    type Error = ProgramError;

    fn try_from(account: &AccountInfo) -> Result<Self, Self::Error> {
        let data = account.try_borrow_data()?;
        let res = Self::try_from(&data[..]);
        if res.is_err() {
            msg!(
                "Failed to deserialize MulticastGroup: {:?}",
                res.as_ref().err()
            );
        }
        res
    }
}

impl Validate for MulticastGroup {
    fn validate(&self) -> Result<(), DoubleZeroError> {
        // Account type must be MulticastGroup
        if self.account_type != AccountType::MulticastGroup {
            msg!("Invalid account type: {}", self.account_type);
            return Err(DoubleZeroError::InvalidAccountType);
        }
        // Multicast IP must be in the range
        if !self.multicast_ip.is_multicast() {
            msg!("Invalid multicast IP: {}", self.multicast_ip);
            return Err(DoubleZeroError::InvalidMulticastIp);
        }
        if self.max_bandwidth == 0 {
            msg!("Invalid max bandwidth: {}", self.max_bandwidth);
            return Err(DoubleZeroError::InvalidMaxBandwidth);
        }
        // Code must be less than or equal to 32 bytes
        if self.code.len() > 32 {
            msg!("Code too long: {}", self.code.len());
            return Err(DoubleZeroError::CodeTooLong);
        }
        if self.autosubscribe & !AUTOSUBSCRIBE_ALL != 0 {
            msg!(
                "Invalid autosubscribe: {:#04x}. Only the bits {:#04x} are defined",
                self.autosubscribe,
                AUTOSUBSCRIBE_ALL
            );
            return Err(DoubleZeroError::InvalidArgument);
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_state_compatibility_multicastgroup() {
        /* To generate the base64 strings, use the following commands after deploying the program and creating accounts:

        solana account FmgsHPJ2cNdo9TvryTbkTGAAhqSGUZqzeqbgprYw994Q --output json  -u  https://doublezerolocalnet.rpcpool.com/8a4fd3f4-0977-449f-88c7-63d4b0f10f16

         */
        let versions = ["CLqu81K568sUiDTMFBv+LwPqNkwpNJn8CYTap5DlwMyW3gAAAAAAAAAAAAAAAAAAAPsAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAOlUsgBAQg8AAAAAAAEEAAAAZGVtbwAAAAAAAAAAAAAAAAAAAAA="];

        crate::helper::base_tests::test_parsing::<MulticastGroup>(&versions).unwrap();
    }

    #[test]
    fn test_state_multicastgroup_try_from_defaults() {
        let data = [AccountType::MulticastGroup as u8];
        let val = MulticastGroup::try_from(&data[..]).unwrap();

        assert_eq!(val.owner, Pubkey::default());
        assert_eq!(val.bump_seed, 0);
        assert_eq!(val.index, 0);
        assert_eq!(val.tenant_pk, Pubkey::default());
        assert_eq!(val.multicast_ip, Ipv4Addr::new(0, 0, 0, 0));
        assert_eq!(val.max_bandwidth, 0);
        assert_eq!(val.status, MulticastGroupStatus::Activated);
        assert_eq!(val.code, String::new());
        assert_eq!(val.publisher_count, 0);
        assert_eq!(val.subscriber_count, 0);
    }

    #[test]
    fn test_state_multicastgroup_validate_error_invalid_account_type() {
        // Should fail because account_type is not MulticastGroup
        let val = MulticastGroup {
            account_type: AccountType::Device, // Should be MulticastGroup
            owner: Pubkey::new_unique(),
            index: 123,
            bump_seed: 1,
            tenant_pk: Pubkey::new_unique(),
            multicast_ip: [239, 1, 1, 1].into(),
            max_bandwidth: 1000,
            status: MulticastGroupStatus::Activated,
            code: "test".to_string(),
            publisher_count: 0,
            subscriber_count: 0,
            bond_ref: Pubkey::default(),
            private: false,
            max_publishers: 0,
            max_subscribers: 0,
            feed_count: 0,
            autosubscribe: 0,
        };
        let err = val.validate();
        assert!(err.is_err());
        assert_eq!(err.unwrap_err(), DoubleZeroError::InvalidAccountType);
    }

    /// Every group created before `bond_ref` existed is 32 bytes short. It must still decode, with
    /// a zero `bond_ref`, so it keeps the rules of a group an admin created.
    #[test]
    fn test_state_multicastgroup_decodes_the_layout_before_bond_ref() {
        let val = MulticastGroup {
            code: "old".to_string(),
            bond_ref: Pubkey::new_unique(),
            ..MulticastGroup::default()
        };
        let data = borsh::to_vec(&val).unwrap();
        let old = &data[..data.len() - 32 - 9 - 4 - 1];

        let decoded = MulticastGroup::try_from(old).unwrap();
        assert_eq!(
            decoded,
            MulticastGroup {
                bond_ref: Pubkey::default(),
                ..val
            }
        );
    }

    /// Every group created before the private flag and the caps existed is 13 bytes short. It must
    /// still decode as a group that is not private and has no caps.
    #[test]
    fn test_state_multicastgroup_decodes_the_layout_before_private_caps() {
        let val = MulticastGroup {
            code: "old".to_string(),
            bond_ref: Pubkey::new_unique(),
            private: true,
            max_publishers: 2,
            max_subscribers: 10,
            feed_count: 3,
            autosubscribe: AUTOSUBSCRIBE_ALL,
            ..MulticastGroup::default()
        };
        let data = borsh::to_vec(&val).unwrap();
        let old = &data[..data.len() - 9 - 4 - 1];

        let decoded = MulticastGroup::try_from(old).unwrap();
        assert_eq!(
            decoded,
            MulticastGroup {
                private: false,
                max_publishers: 0,
                max_subscribers: 0,
                feed_count: 0,
                autosubscribe: 0,
                ..val
            }
        );
    }

    /// Every group created before the feed count existed is 4 bytes short. It must still decode,
    /// with a count of 0 until an admin sets the real count.
    #[test]
    fn test_state_multicastgroup_decodes_the_layout_before_feed_count() {
        let val = MulticastGroup {
            code: "old".to_string(),
            private: true,
            max_publishers: 2,
            max_subscribers: 10,
            feed_count: 3,
            autosubscribe: AUTOSUBSCRIBE_SUBSCRIBER,
            ..MulticastGroup::default()
        };
        let data = borsh::to_vec(&val).unwrap();
        let old = &data[..data.len() - 4 - 1];

        let decoded = MulticastGroup::try_from(old).unwrap();
        assert_eq!(
            decoded,
            MulticastGroup {
                feed_count: 0,
                autosubscribe: 0,
                ..val
            }
        );
    }

    /// Every group created before the autosubscribe flag is 1 byte short. It must still decode,
    /// with no role that `connect ibrl` joins automatically.
    #[test]
    fn test_state_multicastgroup_decodes_the_layout_before_autosubscribe() {
        let val = MulticastGroup {
            code: "old".to_string(),
            feed_count: 3,
            autosubscribe: AUTOSUBSCRIBE_ALL,
            ..MulticastGroup::default()
        };
        let data = borsh::to_vec(&val).unwrap();
        let old = &data[..data.len() - 1];

        let decoded = MulticastGroup::try_from(old).unwrap();
        assert_eq!(
            decoded,
            MulticastGroup {
                autosubscribe: 0,
                ..val
            }
        );
    }

    #[test]
    fn test_state_multicastgroup_validate_error_unknown_autosubscribe_bit() {
        let val = MulticastGroup {
            multicast_ip: [239, 1, 1, 1].into(),
            max_bandwidth: 1000,
            code: "test".to_string(),
            autosubscribe: 0x04,
            ..MulticastGroup::default()
        };
        assert_eq!(val.validate(), Err(DoubleZeroError::InvalidArgument));
    }

    #[test]
    fn test_state_multicastgroup_serialization() {
        let val = MulticastGroup {
            account_type: AccountType::MulticastGroup,
            owner: Pubkey::new_unique(),
            index: 123,
            bump_seed: 1,
            tenant_pk: Pubkey::new_unique(),
            multicast_ip: [239, 1, 1, 1].into(),
            max_bandwidth: 1000,
            status: MulticastGroupStatus::Activated,
            code: "test".to_string(),
            publisher_count: 5,
            subscriber_count: 10,
            bond_ref: Pubkey::new_unique(),
            private: true,
            max_publishers: 2,
            max_subscribers: 10,
            feed_count: 3,
            autosubscribe: AUTOSUBSCRIBE_PUBLISHER,
        };

        let data = borsh::to_vec(&val).unwrap();
        let val2 = MulticastGroup::try_from(&data[..]).unwrap();
        assert_eq!(val, val2);

        val.validate().unwrap();
        val2.validate().unwrap();

        assert_eq!(
            borsh::object_length(&val).unwrap(),
            borsh::object_length(&val2).unwrap()
        );
        assert_eq!(val.owner, val2.owner);
        assert_eq!(val.code, val2.code);
        assert_eq!(val.index, val2.index);
        assert_eq!(val.bump_seed, val2.bump_seed);
        assert_eq!(val.tenant_pk, val2.tenant_pk);
        assert_eq!(val.multicast_ip, val2.multicast_ip);
        assert_eq!(val.status, val2.status);
        assert_eq!(val.account_type, val2.account_type);
        assert_eq!(val.max_bandwidth, val2.max_bandwidth);
        assert_eq!(val.publisher_count, val2.publisher_count);
        assert_eq!(val.subscriber_count, val2.subscriber_count);
        assert_eq!(val.account_type as u8, data[0], "Invalid Account Type");
        assert_eq!(
            val.account_type as u8, val2.account_type as u8,
            "Invalid Account Type"
        );
        assert_eq!(
            data.len(),
            borsh::object_length(&val).unwrap(),
            "Invalid Size"
        );
    }
}
