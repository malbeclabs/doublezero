use solana_program::program_error::ProgramError;
use thiserror::Error;

#[cfg_attr(test, derive(strum_macros::EnumIter))]
#[derive(Debug, Error, PartialEq, Clone)]
pub enum DoubleZeroError {
    #[error("Custom program error: {0:#x}")]
    Custom(u32), // variant 0
    #[error("Only the owner can perform this action")]
    InvalidOwnerPubkey, // variant 1
    #[error("You are trying to assign a Pubkey that does not correspond to a Exchange")]
    InvalidExchangePubkey, // variant 2
    #[error("You are trying to assign a Pubkey that does not correspond to a Device")]
    InvalidDevicePubkey, // variant 3
    #[error("You are trying to assign a Pubkey that does not correspond to a Location")]
    InvalidLocationPubkey, // variant 4
    #[error("You are trying to assign a Pubkey that does not correspond to a Device A")]
    InvalidDeviceAPubkey, // variant 5
    #[error("You are trying to assign a Pubkey that does not correspond to a Device Z")]
    InvalidDeviceZPubkey, // variant 6
    #[error("Invalid Status")]
    InvalidStatus, // variant 7
    #[error("You are not allowed to execute this action")]
    NotAllowed, // variant 8
    #[error("Invalid Account Type")]
    InvalidAccountType, // variant 9
    #[error("You are trying to assign a Pubkey that does not correspond to a Contributor")]
    InvalidContributorPubkey, // variant 10
    #[error("Invalid Interface Version")]
    InvalidInterfaceVersion, // variant 11
    #[error("Invalid Interface Name")]
    InvalidInterfaceName, // variant 12
    #[error("Reference Count is not zero")]
    ReferenceCountNotZero, // variant 13
    #[error("Invalid Contributor")]
    InvalidContributor, // variant 14
    #[error("Invalid External Link: Side Z interface name should be empty")]
    InvalidInterfaceZForExternal, // variant 15
    #[error("Invalid index")]
    InvalidIndex, // variant 16
    #[error("Device already set")]
    DeviceAlreadySet, // variant 17
    #[error("Device not set")]
    DeviceNotSet, // variant 18
    #[error("Invalid account code")]
    InvalidAccountCode, // variant 19
    #[error("Max users exceeded")]
    MaxUsersExceeded, // variant 20
    #[error("Invalid last access epoch")]
    InvalidLastAccessEpoch, // variant 21
    #[error("Unauthorized")]
    Unauthorized, // variant 22
    #[error("Invalid Solana Validator Pubkey")]
    InvalidSolanaPubkey, // variant 23
    #[error("InterfaceNotFound")]
    InterfaceNotFound, // variant 24
    #[error("Invalid Access Pass")]
    AccessPassUnauthorized, // variant 25
    #[error("Invalid Client IP")]
    InvalidClientIp, // variant 26
    #[error("Invalid DZ IP")]
    InvalidDzIp, // variant 27
    #[error("Invalid Tunnel Network")]
    InvalidTunnelNet, // variant 28
    #[error("Invalid Tunnel ID")]
    InvalidTunnelId, // variant 29
    #[error("Invalid Tunnel IP")]
    InvalidTunnelIp, // variant 30
    #[error("Invalid Bandwidth")]
    InvalidBandwidth, // variant 31
    #[error("Invalid Delay")]
    InvalidDelay, // variant 32
    #[error("Invalid Jitter")]
    InvalidJitter, // variant 33
    #[error("Code too long")]
    CodeTooLong, // variant 34
    #[error("No DZ Prefixes")]
    NoDzPrefixes, // variant 35
    #[error("Invalid Location")]
    InvalidLocation, // variant 36
    #[error("Invalid Exchange")]
    InvalidExchange, // variant 37
    #[error("Invalid DZ Prefix")]
    InvalidDzPrefix, // variant 38
    #[error("Name too long")]
    NameTooLong, // variant 39
    #[error("Invalid Latitude")]
    InvalidLatitude, // variant 40
    #[error("Invalid Longitude")]
    InvalidLongitude, // variant 41
    #[error("Invalid Location ID")]
    InvalidLocId, // variant 42
    #[error("Invalid Country Code")]
    InvalidCountryCode, // variant 43
    #[error("Invalid Local ASN")]
    InvalidLocalAsn, // variant 44
    #[error("Invalid Remote ASN")]
    InvalidRemoteAsn, // variant 45
    #[error("Invalid MTU")]
    InvalidMtu, // variant 46
    #[error("Invalid Interface IP")]
    InvalidInterfaceIp, // variant 47
    #[error("Invalid Interface IP Net")]
    InvalidInterfaceIpNet, // variant 48
    #[error("Invalid VLAN ID")]
    InvalidVlanId, // variant 49
    #[error("Invalid Max Bandwidth")]
    InvalidMaxBandwidth, // variant 50
    #[error("Invalid Multicast IP")]
    InvalidMulticastIp, // variant 51
    #[error("Invalid Account Owner")]
    InvalidAccountOwner, // variant 52
    #[error("Access Pass not found")]
    AccessPassNotFound, // variant 53
    #[error("User account not found")]
    UserAccountNotFound, // variant 54
    #[error("Invalid BGP Community")]
    InvalidBgpCommunity, // variant 55
    #[error("Interface already exists")]
    InterfaceAlreadyExists, // variant 56
    #[error("Invalid Interface Type")]
    InvalidInterfaceType, // variant 57
    #[error("Invalid Loopback Type")]
    InvalidLoopbackType, // variant 58
    #[error("Invalid Minimum Compatible Version")]
    InvalidMinCompatibleVersion, // variant 59
    #[error("Invalid Actual Location")]
    InvalidActualLocation, // variant 60
    #[error("Invalid User Pubkey")]
    InvalidUserPubkey, // variant 61
    #[error("Invalid Public IP: IP conflicts with DZ prefix")]
    InvalidPublicIp, // variant 62
    #[error("Allocation failed, resource exhausted")]
    AllocationFailed, // variant 63
    #[error("Serialization failed")]
    SerializationFailure, // variant 64
    #[error("Invalid argument")]
    InvalidArgument, // variant 65
    #[error("Invalid Foundation Allowlist: cannot be empty")]
    InvalidFoundationAllowlist, // variant 66
    #[error("Deprecated error")]
    Deprecated, // variant 67
    #[error("Immutable Field")]
    ImmutableField, // variant 68
    #[error("CYOA can only be set on physical interfaces")]
    CyoaRequiresPhysical, // variant 69
    #[error("Device can only be removed if it has no interfaces")]
    DeviceHasInterfaces, // variant 70
    #[error("MulticastGroup can only be deleted if it has no active publishers or subscribers")]
    MulticastGroupNotEmpty, // variant 71
    #[error("Access Pass is in use (non-zero connection_count)")]
    AccessPassInUse, // variant 72
    #[error("You are trying to assign a Pubkey that does not correspond to a Tenant")]
    InvalidTenantPubkey, // variant 73
    #[error("Invalid VRF ID")]
    InvalidVrfId, // variant 74
    #[error("VRF ID too long")]
    VrfIdTooLong, // variant 75
    #[error("Administrator already exists")]
    AdministratorAlreadyExists, // variant 76
    #[error("Administrator not found")]
    AdministratorNotFound, // variant 77
    #[error("Invalid Payment Status")]
    InvalidPaymentStatus, // variant 78
    #[error("Tenant not in access-pass tenant_allowlist")]
    TenantNotInAccessPassAllowlist, // variant 79
    #[error("Invalid Tunnel Endpoint")]
    InvalidTunnelEndpoint, // variant 80
    #[error("Max unicast users exceeded")]
    MaxUnicastUsersExceeded, // variant 81
    #[error("Max multicast subscribers exceeded")]
    MaxMulticastSubscribersExceeded, // variant 82
    #[error("Interface cannot have both a link and a CYOA or DIA assignment")]
    InterfaceHasEdgeAssignment, // variant 83
    #[error("Feature not enabled")]
    FeatureNotEnabled, // variant 84
    #[error("Max multicast publishers exceeded")]
    MaxMulticastPublishersExceeded, // variant 85
    #[error("Arithmetic overflow")]
    ArithmeticOverflow, // variant 86
    #[error("Invalid name")]
    InvalidName, // variant 87
    #[error("Device tunnel block must be a private or link-local address")]
    InvalidDeviceTunnelBlock, // variant 88
    #[error("Access pass max unicast users exceeded")]
    AccessPassMaxUnicastUsersExceeded, // variant 89
    #[error("Access pass max multicast users exceeded")]
    AccessPassMaxMulticastUsersExceeded, // variant 90
    #[error("Device exchange (metro) is not covered by any feed on the access pass")]
    MetroMismatch, // variant 91
    #[error("A Feed account is required for this EdgeSeat access pass")]
    FeedAccountRequired, // variant 92
    #[error("Feed is not provisioned on the access pass")]
    FeedNotOnAccessPass, // variant 93
    #[error("Target multicast group is not joinable via the feed for this exchange")]
    GroupNotInFeed, // variant 94
    #[error("Feed seat is full (per-feed concurrent-user cap reached)")]
    FeedSeatFull, // variant 95
    #[error("Feed max_users must be greater than zero")]
    FeedMaxUsersZero, // variant 96
    #[error("Feed max_users cannot be below the seat's current_users")]
    FeedMaxUsersBelowCurrentUsers, // variant 97
    #[error("Feed max_future_users cannot be below max_users")]
    FeedMaxFutureUsersBelowMaxUsers, // variant 98
    #[error("Feed anniversary_day must be in 1..=31")]
    FeedInvalidAnniversaryDay, // variant 99
    #[error(
        "Feed billing window is invalid (window_end must be in the future and <= terminates_at)"
    )]
    FeedInvalidBillingWindow, // variant 100
    #[error("Feed subscriptions require an EdgeSeat access pass")]
    EdgeSeatRequired, // variant 101
    #[error("The passed Device account is not the user's device")]
    UserDeviceMismatch, // variant 102
    #[error("User would hold more feeds than an access pass may carry")]
    UserFeedLimitExceeded, // variant 103
    #[error("An EdgeSeat feed seat is only held by a Multicast user")]
    EdgeSeatIsMulticastOnly, // variant 104
    // RFC-27 IP ownership proof. Split finely on purpose: the CLI prints these straight through,
    // and "proof rejected" is not enough for an operator to tell a stale proof from a rotated
    // verifier key from a client that never attached the Ed25519 instruction at all.
    #[error("An IP ownership proof is required to create a user")]
    IpOwnershipProofRequired, // variant 105
    #[error("No IP verifier authority is configured in global state")]
    IpVerifierNotConfigured, // variant 106
    #[error("IP ownership proof was issued for a different payer")]
    IpProofPayerMismatch, // variant 107
    #[error("IP ownership proof was issued for a different client IP")]
    IpProofClientIpMismatch, // variant 108
    #[error("IP ownership proof was issued for a different user type")]
    IpProofUserTypeMismatch, // variant 109
    #[error("IP ownership proof epoch is outside the freshness window")]
    IpProofEpochOutOfWindow, // variant 110
    #[error("The Instructions sysvar account is required to validate an IP ownership proof")]
    IpProofInstructionsSysvarMissing, // variant 111
    #[error("The transaction carries no matching Ed25519 signature verification instruction")]
    IpProofEd25519InstructionMissing, // variant 112
    #[error("The Ed25519 instruction's offsets are malformed or point outside the instruction")]
    IpProofEd25519OffsetsInvalid, // variant 113
    #[error("The Ed25519 instruction must carry exactly one signature")]
    IpProofSignatureCountInvalid, // variant 114
    #[error("The Ed25519 instruction verifies a key other than the IP verifier authority")]
    IpProofVerifierKeyMismatch, // variant 115
    #[error("The Ed25519 instruction verifies a signature other than the proof's")]
    IpProofSignatureMismatch, // variant 116
    #[error("The Ed25519 instruction verifies a message other than the IP ownership proof")]
    IpProofMessageMismatch, // variant 117
    #[error("IP ownership proof carries an unsupported layout version")]
    IpProofVersionUnsupported, // variant 118
    #[error("A bonded feed must present the builder's bond mirror account")]
    BondMirrorMissing, // variant 119
    #[error("The builder's bond does not cover the rate this feed commits to")]
    BondDoesNotCoverRate, // variant 120
    #[error("This bond already backs a feed; RFC-29 is one feed per bond")]
    BondAlreadyBacksFeed, // variant 121
    #[error("A bonded feed must be retired, not deleted; deleting it would strand its bond")]
    BondedFeedCannotBeDeleted, // variant 122
    #[error("This feed is not publishing, so it admits no new subscribers")]
    FeedNotActive, // variant 123
    #[error("Only an active feed can be halted")]
    FeedNotHaltable, // variant 124
    #[error("Only a halted feed can be resumed")]
    FeedNotResumable, // variant 125
    #[error("This feed is already retiring or retired")]
    FeedNotRetirable, // variant 126
    #[error("This feed has no retirement to finish")]
    FeedNotRetiring, // variant 127
    #[error("The retirement notice has not elapsed")]
    RetirementNoticeNotElapsed, // variant 128
    #[error("A retiring feed must finish its notice before it can be deleted")]
    RetiringFeedCannotBeDeleted, // variant 129
    #[error("This feed has no conformance verdict outstanding")]
    FeedNotActivatable, // variant 130
    #[error("This instruction is for a different access pass type")]
    InvalidAccessPassType, // variant 131
    #[error("This bond has created as many multicast groups as one bond may")]
    BondGroupLimitReached, // variant 132
    #[error(
        "A bonded feed may list only its builder's own multicast groups, on its bond or with none"
    )]
    GroupNotOnBond, // variant 133
    #[error(
        "The access pass counts are not the expected current values; read the pass again and recount"
    )]
    AccessPassCountsChanged, // variant 134
    #[error("Invalid Agent IP: not a public IPv4 address")]
    InvalidAgentIp, // variant 135
    #[error("This multicast group already has as many publishers as its max_publishers allows")]
    MulticastGroupMaxPublishersExceeded, // variant 136
    #[error("This multicast group already has as many subscribers as its max_subscribers allows")]
    MulticastGroupMaxSubscribersExceeded, // variant 137
    #[error("A feed cannot list a private multicast group")]
    PrivateGroupInFeed, // variant 138
    #[error("A multicast group that a feed lists cannot become private")]
    GroupListedByFeed, // variant 139
    #[error("The feed's groups changed after the caller read them")]
    FeedGroupsChanged, // variant 140
    #[error("The group's feed count changed after the caller read it")]
    FeedCountChanged, // variant 141
    #[error("The group's private flag or caps changed after the caller read them")]
    PrivateCapsChanged, // variant 142
    #[error("The feed is already on the access pass")]
    FeedAlreadyOnAccessPass, // variant 143
    #[error("Only a Multicast user can take a publisher or subscriber role in a multicast group")]
    MulticastRoleRequiresMulticastUser, // variant 144
    // shank accepts only a plain message string, so the limit is written out. A test keeps it
    // equal to MAX_DEVICE_ACCOUNT_SIZE.
    #[error(
        "Device account must stay within 3840 bytes, the most the telemetry and geolocation programs can load"
    )]
    DeviceAccountTooLarge, // variant 145
    #[error("This bond backs another stream. A feed with another code needs another bond")]
    FeedNotOnBondStream, // variant 146
    #[error("This bond has created the most feeds one bond may create")]
    BondFeedLimitReached, // variant 147
    #[error("A multicast user needs an access pass that lists a multicast group or a feed")]
    AccessPassGrantsNoMulticast, // variant 148
    #[error("Each feed may appear only once in the call")]
    DuplicateFeed, // variant 149
    #[error("Each feed in the call must list at least one multicast group in the call")]
    FeedListsNoGroup, // variant 150
    #[error("A feed's builder must pass the Index account of each feed name the call claims or gives back")]
    FeedNameClaimMissing, // variant 151
    #[error(
        "A bonded feed must pass the account of its exchange, and the exchange must be activated"
    )]
    FeedExchangeInvalid, // variant 152
    #[error("A user can connect only to a hybrid or edge device, not to a transit device")]
    UserOnTransitDevice, // variant 153
    #[error("A group's builder must pass the Index accounts of the current and the new code, and the code it read")]
    MulticastGroupCodeClaimMissing, // variant 154
    #[error(
        "The CreateIbrlUser instruction does not create a multicast user. Use CreateSubscribeUser"
    )]
    MulticastUserNeedsCreateSubscribe, // variant 155
}

impl From<DoubleZeroError> for ProgramError {
    fn from(e: DoubleZeroError) -> Self {
        match e {
            DoubleZeroError::Custom(e) => ProgramError::Custom(e),
            DoubleZeroError::InvalidOwnerPubkey => ProgramError::Custom(1),
            DoubleZeroError::InvalidLocationPubkey => ProgramError::Custom(2),
            DoubleZeroError::InvalidExchangePubkey => ProgramError::Custom(3),
            DoubleZeroError::InvalidDeviceAPubkey => ProgramError::Custom(4),
            DoubleZeroError::InvalidDeviceZPubkey => ProgramError::Custom(5),
            DoubleZeroError::InvalidDevicePubkey => ProgramError::Custom(6),
            DoubleZeroError::InvalidStatus => ProgramError::Custom(7),
            DoubleZeroError::NotAllowed => ProgramError::Custom(8),
            DoubleZeroError::InvalidAccountType => ProgramError::Custom(9),
            DoubleZeroError::InvalidContributorPubkey => ProgramError::Custom(10),
            DoubleZeroError::InvalidInterfaceVersion => ProgramError::Custom(11),
            DoubleZeroError::InvalidInterfaceName => ProgramError::Custom(12),
            DoubleZeroError::ReferenceCountNotZero => ProgramError::Custom(13),
            DoubleZeroError::InvalidContributor => ProgramError::Custom(14),
            DoubleZeroError::InvalidInterfaceZForExternal => ProgramError::Custom(15),
            DoubleZeroError::InvalidIndex => ProgramError::Custom(16),
            DoubleZeroError::DeviceAlreadySet => ProgramError::Custom(17),
            DoubleZeroError::DeviceNotSet => ProgramError::Custom(18),
            DoubleZeroError::InvalidAccountCode => ProgramError::Custom(19),
            DoubleZeroError::MaxUsersExceeded => ProgramError::Custom(20),
            DoubleZeroError::InvalidLastAccessEpoch => ProgramError::Custom(21),
            DoubleZeroError::Unauthorized => ProgramError::Custom(22),
            DoubleZeroError::InvalidSolanaPubkey => ProgramError::Custom(23),
            DoubleZeroError::InterfaceNotFound => ProgramError::Custom(24),
            DoubleZeroError::AccessPassUnauthorized => ProgramError::Custom(25),
            DoubleZeroError::InvalidClientIp => ProgramError::Custom(26),
            DoubleZeroError::InvalidDzIp => ProgramError::Custom(27),
            DoubleZeroError::InvalidTunnelNet => ProgramError::Custom(28),
            DoubleZeroError::InvalidTunnelId => ProgramError::Custom(29),
            DoubleZeroError::InvalidTunnelIp => ProgramError::Custom(30),
            DoubleZeroError::InvalidBandwidth => ProgramError::Custom(31),
            DoubleZeroError::InvalidDelay => ProgramError::Custom(32),
            DoubleZeroError::InvalidJitter => ProgramError::Custom(33),
            DoubleZeroError::CodeTooLong => ProgramError::Custom(34),
            DoubleZeroError::NoDzPrefixes => ProgramError::Custom(35),
            DoubleZeroError::InvalidLocation => ProgramError::Custom(36),
            DoubleZeroError::InvalidExchange => ProgramError::Custom(37),
            DoubleZeroError::InvalidDzPrefix => ProgramError::Custom(38),
            DoubleZeroError::NameTooLong => ProgramError::Custom(39),
            DoubleZeroError::InvalidLatitude => ProgramError::Custom(40),
            DoubleZeroError::InvalidLongitude => ProgramError::Custom(41),
            DoubleZeroError::InvalidLocId => ProgramError::Custom(42),
            DoubleZeroError::InvalidCountryCode => ProgramError::Custom(43),
            DoubleZeroError::InvalidLocalAsn => ProgramError::Custom(44),
            DoubleZeroError::InvalidRemoteAsn => ProgramError::Custom(45),
            DoubleZeroError::InvalidMtu => ProgramError::Custom(46),
            DoubleZeroError::InvalidInterfaceIp => ProgramError::Custom(47),
            DoubleZeroError::InvalidInterfaceIpNet => ProgramError::Custom(48),
            DoubleZeroError::InvalidVlanId => ProgramError::Custom(49),
            DoubleZeroError::InvalidMaxBandwidth => ProgramError::Custom(50),
            DoubleZeroError::InvalidMulticastIp => ProgramError::Custom(51),
            DoubleZeroError::InvalidAccountOwner => ProgramError::Custom(52),
            DoubleZeroError::AccessPassNotFound => ProgramError::Custom(53),
            DoubleZeroError::UserAccountNotFound => ProgramError::Custom(54),
            DoubleZeroError::InvalidBgpCommunity => ProgramError::Custom(55),
            DoubleZeroError::InterfaceAlreadyExists => ProgramError::Custom(56),
            DoubleZeroError::InvalidInterfaceType => ProgramError::Custom(57),
            DoubleZeroError::InvalidLoopbackType => ProgramError::Custom(58),
            DoubleZeroError::InvalidMinCompatibleVersion => ProgramError::Custom(59),
            DoubleZeroError::InvalidActualLocation => ProgramError::Custom(60),
            DoubleZeroError::InvalidUserPubkey => ProgramError::Custom(61),
            DoubleZeroError::InvalidPublicIp => ProgramError::Custom(62),
            DoubleZeroError::AllocationFailed => ProgramError::Custom(63),
            DoubleZeroError::SerializationFailure => ProgramError::Custom(64),
            DoubleZeroError::InvalidArgument => ProgramError::Custom(65),
            DoubleZeroError::InvalidFoundationAllowlist => ProgramError::Custom(66),
            DoubleZeroError::Deprecated => ProgramError::Custom(67),
            DoubleZeroError::ImmutableField => ProgramError::Custom(68),
            DoubleZeroError::CyoaRequiresPhysical => ProgramError::Custom(69),
            DoubleZeroError::DeviceHasInterfaces => ProgramError::Custom(70),
            DoubleZeroError::MulticastGroupNotEmpty => ProgramError::Custom(71),
            DoubleZeroError::AccessPassInUse => ProgramError::Custom(72),
            DoubleZeroError::InvalidTenantPubkey => ProgramError::Custom(73),
            DoubleZeroError::InvalidVrfId => ProgramError::Custom(74),
            DoubleZeroError::VrfIdTooLong => ProgramError::Custom(75),
            DoubleZeroError::AdministratorAlreadyExists => ProgramError::Custom(76),
            DoubleZeroError::AdministratorNotFound => ProgramError::Custom(77),
            DoubleZeroError::InvalidPaymentStatus => ProgramError::Custom(78),
            DoubleZeroError::TenantNotInAccessPassAllowlist => ProgramError::Custom(79),
            DoubleZeroError::InvalidTunnelEndpoint => ProgramError::Custom(80),
            DoubleZeroError::MaxUnicastUsersExceeded => ProgramError::Custom(81),
            DoubleZeroError::MaxMulticastSubscribersExceeded => ProgramError::Custom(82),
            DoubleZeroError::InterfaceHasEdgeAssignment => ProgramError::Custom(83),
            DoubleZeroError::FeatureNotEnabled => ProgramError::Custom(84),
            DoubleZeroError::MaxMulticastPublishersExceeded => ProgramError::Custom(85),
            DoubleZeroError::ArithmeticOverflow => ProgramError::Custom(86),
            DoubleZeroError::InvalidName => ProgramError::Custom(87),
            DoubleZeroError::InvalidDeviceTunnelBlock => ProgramError::Custom(88),
            DoubleZeroError::AccessPassMaxUnicastUsersExceeded => ProgramError::Custom(89),
            DoubleZeroError::AccessPassMaxMulticastUsersExceeded => ProgramError::Custom(90),
            DoubleZeroError::MetroMismatch => ProgramError::Custom(91),
            DoubleZeroError::FeedAccountRequired => ProgramError::Custom(92),
            DoubleZeroError::FeedNotOnAccessPass => ProgramError::Custom(93),
            DoubleZeroError::GroupNotInFeed => ProgramError::Custom(94),
            DoubleZeroError::FeedSeatFull => ProgramError::Custom(95),
            DoubleZeroError::FeedMaxUsersZero => ProgramError::Custom(96),
            DoubleZeroError::FeedMaxUsersBelowCurrentUsers => ProgramError::Custom(97),
            DoubleZeroError::FeedMaxFutureUsersBelowMaxUsers => ProgramError::Custom(98),
            DoubleZeroError::FeedInvalidAnniversaryDay => ProgramError::Custom(99),
            DoubleZeroError::FeedInvalidBillingWindow => ProgramError::Custom(100),
            DoubleZeroError::EdgeSeatRequired => ProgramError::Custom(101),
            DoubleZeroError::UserDeviceMismatch => ProgramError::Custom(102),
            DoubleZeroError::UserFeedLimitExceeded => ProgramError::Custom(103),
            DoubleZeroError::EdgeSeatIsMulticastOnly => ProgramError::Custom(104),
            DoubleZeroError::IpOwnershipProofRequired => ProgramError::Custom(105),
            DoubleZeroError::IpVerifierNotConfigured => ProgramError::Custom(106),
            DoubleZeroError::IpProofPayerMismatch => ProgramError::Custom(107),
            DoubleZeroError::IpProofClientIpMismatch => ProgramError::Custom(108),
            DoubleZeroError::IpProofUserTypeMismatch => ProgramError::Custom(109),
            DoubleZeroError::IpProofEpochOutOfWindow => ProgramError::Custom(110),
            DoubleZeroError::IpProofInstructionsSysvarMissing => ProgramError::Custom(111),
            DoubleZeroError::IpProofEd25519InstructionMissing => ProgramError::Custom(112),
            DoubleZeroError::IpProofEd25519OffsetsInvalid => ProgramError::Custom(113),
            DoubleZeroError::IpProofSignatureCountInvalid => ProgramError::Custom(114),
            DoubleZeroError::IpProofVerifierKeyMismatch => ProgramError::Custom(115),
            DoubleZeroError::IpProofSignatureMismatch => ProgramError::Custom(116),
            DoubleZeroError::IpProofMessageMismatch => ProgramError::Custom(117),
            DoubleZeroError::IpProofVersionUnsupported => ProgramError::Custom(118),
            DoubleZeroError::BondMirrorMissing => ProgramError::Custom(119),
            DoubleZeroError::BondDoesNotCoverRate => ProgramError::Custom(120),
            DoubleZeroError::BondAlreadyBacksFeed => ProgramError::Custom(121),
            DoubleZeroError::BondedFeedCannotBeDeleted => ProgramError::Custom(122),
            DoubleZeroError::FeedNotActive => ProgramError::Custom(123),
            DoubleZeroError::FeedNotHaltable => ProgramError::Custom(124),
            DoubleZeroError::FeedNotResumable => ProgramError::Custom(125),
            DoubleZeroError::FeedNotRetirable => ProgramError::Custom(126),
            DoubleZeroError::FeedNotRetiring => ProgramError::Custom(127),
            DoubleZeroError::RetirementNoticeNotElapsed => ProgramError::Custom(128),
            DoubleZeroError::RetiringFeedCannotBeDeleted => ProgramError::Custom(129),
            DoubleZeroError::FeedNotActivatable => ProgramError::Custom(130),
            DoubleZeroError::InvalidAccessPassType => ProgramError::Custom(131),
            DoubleZeroError::BondGroupLimitReached => ProgramError::Custom(132),
            DoubleZeroError::GroupNotOnBond => ProgramError::Custom(133),
            DoubleZeroError::AccessPassCountsChanged => ProgramError::Custom(134),
            DoubleZeroError::InvalidAgentIp => ProgramError::Custom(135),
            DoubleZeroError::MulticastGroupMaxPublishersExceeded => ProgramError::Custom(136),
            DoubleZeroError::MulticastGroupMaxSubscribersExceeded => ProgramError::Custom(137),
            DoubleZeroError::PrivateGroupInFeed => ProgramError::Custom(138),
            DoubleZeroError::GroupListedByFeed => ProgramError::Custom(139),
            DoubleZeroError::FeedGroupsChanged => ProgramError::Custom(140),
            DoubleZeroError::FeedCountChanged => ProgramError::Custom(141),
            DoubleZeroError::PrivateCapsChanged => ProgramError::Custom(142),
            DoubleZeroError::FeedAlreadyOnAccessPass => ProgramError::Custom(143),
            DoubleZeroError::MulticastRoleRequiresMulticastUser => ProgramError::Custom(144),
            DoubleZeroError::DeviceAccountTooLarge => ProgramError::Custom(145),
            DoubleZeroError::FeedNotOnBondStream => ProgramError::Custom(146),
            DoubleZeroError::BondFeedLimitReached => ProgramError::Custom(147),
            DoubleZeroError::AccessPassGrantsNoMulticast => ProgramError::Custom(148),
            DoubleZeroError::DuplicateFeed => ProgramError::Custom(149),
            DoubleZeroError::FeedListsNoGroup => ProgramError::Custom(150),
            DoubleZeroError::FeedNameClaimMissing => ProgramError::Custom(151),
            DoubleZeroError::FeedExchangeInvalid => ProgramError::Custom(152),
            DoubleZeroError::UserOnTransitDevice => ProgramError::Custom(153),
            DoubleZeroError::MulticastGroupCodeClaimMissing => ProgramError::Custom(154),
            DoubleZeroError::MulticastUserNeedsCreateSubscribe => ProgramError::Custom(155),
        }
    }
}

impl From<u32> for DoubleZeroError {
    fn from(e: u32) -> Self {
        match e {
            1 => DoubleZeroError::InvalidOwnerPubkey,
            2 => DoubleZeroError::InvalidLocationPubkey,
            3 => DoubleZeroError::InvalidExchangePubkey,
            4 => DoubleZeroError::InvalidDeviceAPubkey,
            5 => DoubleZeroError::InvalidDeviceZPubkey,
            6 => DoubleZeroError::InvalidDevicePubkey,
            7 => DoubleZeroError::InvalidStatus,
            8 => DoubleZeroError::NotAllowed,
            9 => DoubleZeroError::InvalidAccountType,
            10 => DoubleZeroError::InvalidContributorPubkey,
            11 => DoubleZeroError::InvalidInterfaceVersion,
            12 => DoubleZeroError::InvalidInterfaceName,
            13 => DoubleZeroError::ReferenceCountNotZero,
            14 => DoubleZeroError::InvalidContributor,
            15 => DoubleZeroError::InvalidInterfaceZForExternal,
            16 => DoubleZeroError::InvalidIndex,
            17 => DoubleZeroError::DeviceAlreadySet,
            18 => DoubleZeroError::DeviceNotSet,
            19 => DoubleZeroError::InvalidAccountCode,
            20 => DoubleZeroError::MaxUsersExceeded,
            21 => DoubleZeroError::InvalidLastAccessEpoch,
            22 => DoubleZeroError::Unauthorized,
            23 => DoubleZeroError::InvalidSolanaPubkey,
            24 => DoubleZeroError::InterfaceNotFound,
            25 => DoubleZeroError::AccessPassUnauthorized,
            26 => DoubleZeroError::InvalidClientIp,
            27 => DoubleZeroError::InvalidDzIp,
            28 => DoubleZeroError::InvalidTunnelNet,
            29 => DoubleZeroError::InvalidTunnelId,
            30 => DoubleZeroError::InvalidTunnelIp,
            31 => DoubleZeroError::InvalidBandwidth,
            32 => DoubleZeroError::InvalidDelay,
            33 => DoubleZeroError::InvalidJitter,
            34 => DoubleZeroError::CodeTooLong,
            35 => DoubleZeroError::NoDzPrefixes,
            36 => DoubleZeroError::InvalidLocation,
            37 => DoubleZeroError::InvalidExchange,
            38 => DoubleZeroError::InvalidDzPrefix,
            39 => DoubleZeroError::NameTooLong,
            40 => DoubleZeroError::InvalidLatitude,
            41 => DoubleZeroError::InvalidLongitude,
            42 => DoubleZeroError::InvalidLocId,
            43 => DoubleZeroError::InvalidCountryCode,
            44 => DoubleZeroError::InvalidLocalAsn,
            45 => DoubleZeroError::InvalidRemoteAsn,
            46 => DoubleZeroError::InvalidMtu,
            47 => DoubleZeroError::InvalidInterfaceIp,
            48 => DoubleZeroError::InvalidInterfaceIpNet,
            49 => DoubleZeroError::InvalidVlanId,
            50 => DoubleZeroError::InvalidMaxBandwidth,
            51 => DoubleZeroError::InvalidMulticastIp,
            52 => DoubleZeroError::InvalidAccountOwner,
            53 => DoubleZeroError::AccessPassNotFound,
            54 => DoubleZeroError::UserAccountNotFound,
            55 => DoubleZeroError::InvalidBgpCommunity,
            56 => DoubleZeroError::InterfaceAlreadyExists,
            57 => DoubleZeroError::InvalidInterfaceType,
            58 => DoubleZeroError::InvalidLoopbackType,
            59 => DoubleZeroError::InvalidMinCompatibleVersion,
            60 => DoubleZeroError::InvalidActualLocation,
            61 => DoubleZeroError::InvalidUserPubkey,
            62 => DoubleZeroError::InvalidPublicIp,
            63 => DoubleZeroError::AllocationFailed,
            64 => DoubleZeroError::SerializationFailure,
            65 => DoubleZeroError::InvalidArgument,
            66 => DoubleZeroError::InvalidFoundationAllowlist,
            67 => DoubleZeroError::Deprecated,
            68 => DoubleZeroError::ImmutableField,
            69 => DoubleZeroError::CyoaRequiresPhysical,
            70 => DoubleZeroError::DeviceHasInterfaces,
            71 => DoubleZeroError::MulticastGroupNotEmpty,
            72 => DoubleZeroError::AccessPassInUse,
            73 => DoubleZeroError::InvalidTenantPubkey,
            74 => DoubleZeroError::InvalidVrfId,
            75 => DoubleZeroError::VrfIdTooLong,
            76 => DoubleZeroError::AdministratorAlreadyExists,
            77 => DoubleZeroError::AdministratorNotFound,
            78 => DoubleZeroError::InvalidPaymentStatus,
            79 => DoubleZeroError::TenantNotInAccessPassAllowlist,
            80 => DoubleZeroError::InvalidTunnelEndpoint,
            81 => DoubleZeroError::MaxUnicastUsersExceeded,
            82 => DoubleZeroError::MaxMulticastSubscribersExceeded,
            83 => DoubleZeroError::InterfaceHasEdgeAssignment,
            84 => DoubleZeroError::FeatureNotEnabled,
            85 => DoubleZeroError::MaxMulticastPublishersExceeded,
            86 => DoubleZeroError::ArithmeticOverflow,
            87 => DoubleZeroError::InvalidName,
            88 => DoubleZeroError::InvalidDeviceTunnelBlock,
            89 => DoubleZeroError::AccessPassMaxUnicastUsersExceeded,
            90 => DoubleZeroError::AccessPassMaxMulticastUsersExceeded,
            91 => DoubleZeroError::MetroMismatch,
            92 => DoubleZeroError::FeedAccountRequired,
            93 => DoubleZeroError::FeedNotOnAccessPass,
            94 => DoubleZeroError::GroupNotInFeed,
            95 => DoubleZeroError::FeedSeatFull,
            96 => DoubleZeroError::FeedMaxUsersZero,
            97 => DoubleZeroError::FeedMaxUsersBelowCurrentUsers,
            98 => DoubleZeroError::FeedMaxFutureUsersBelowMaxUsers,
            99 => DoubleZeroError::FeedInvalidAnniversaryDay,
            100 => DoubleZeroError::FeedInvalidBillingWindow,
            101 => DoubleZeroError::EdgeSeatRequired,
            102 => DoubleZeroError::UserDeviceMismatch,
            103 => DoubleZeroError::UserFeedLimitExceeded,
            104 => DoubleZeroError::EdgeSeatIsMulticastOnly,
            105 => DoubleZeroError::IpOwnershipProofRequired,
            106 => DoubleZeroError::IpVerifierNotConfigured,
            107 => DoubleZeroError::IpProofPayerMismatch,
            108 => DoubleZeroError::IpProofClientIpMismatch,
            109 => DoubleZeroError::IpProofUserTypeMismatch,
            110 => DoubleZeroError::IpProofEpochOutOfWindow,
            111 => DoubleZeroError::IpProofInstructionsSysvarMissing,
            112 => DoubleZeroError::IpProofEd25519InstructionMissing,
            113 => DoubleZeroError::IpProofEd25519OffsetsInvalid,
            114 => DoubleZeroError::IpProofSignatureCountInvalid,
            115 => DoubleZeroError::IpProofVerifierKeyMismatch,
            116 => DoubleZeroError::IpProofSignatureMismatch,
            117 => DoubleZeroError::IpProofMessageMismatch,
            118 => DoubleZeroError::IpProofVersionUnsupported,
            119 => DoubleZeroError::BondMirrorMissing,
            120 => DoubleZeroError::BondDoesNotCoverRate,
            121 => DoubleZeroError::BondAlreadyBacksFeed,
            122 => DoubleZeroError::BondedFeedCannotBeDeleted,
            123 => DoubleZeroError::FeedNotActive,
            124 => DoubleZeroError::FeedNotHaltable,
            125 => DoubleZeroError::FeedNotResumable,
            126 => DoubleZeroError::FeedNotRetirable,
            127 => DoubleZeroError::FeedNotRetiring,
            128 => DoubleZeroError::RetirementNoticeNotElapsed,
            129 => DoubleZeroError::RetiringFeedCannotBeDeleted,
            130 => DoubleZeroError::FeedNotActivatable,
            131 => DoubleZeroError::InvalidAccessPassType,
            132 => DoubleZeroError::BondGroupLimitReached,
            133 => DoubleZeroError::GroupNotOnBond,
            134 => DoubleZeroError::AccessPassCountsChanged,
            135 => DoubleZeroError::InvalidAgentIp,
            136 => DoubleZeroError::MulticastGroupMaxPublishersExceeded,
            137 => DoubleZeroError::MulticastGroupMaxSubscribersExceeded,
            138 => DoubleZeroError::PrivateGroupInFeed,
            139 => DoubleZeroError::GroupListedByFeed,
            140 => DoubleZeroError::FeedGroupsChanged,
            141 => DoubleZeroError::FeedCountChanged,
            142 => DoubleZeroError::PrivateCapsChanged,
            143 => DoubleZeroError::FeedAlreadyOnAccessPass,
            144 => DoubleZeroError::MulticastRoleRequiresMulticastUser,
            145 => DoubleZeroError::DeviceAccountTooLarge,
            146 => DoubleZeroError::FeedNotOnBondStream,
            147 => DoubleZeroError::BondFeedLimitReached,
            148 => DoubleZeroError::AccessPassGrantsNoMulticast,
            149 => DoubleZeroError::DuplicateFeed,
            150 => DoubleZeroError::FeedListsNoGroup,
            151 => DoubleZeroError::FeedNameClaimMissing,
            152 => DoubleZeroError::FeedExchangeInvalid,
            153 => DoubleZeroError::UserOnTransitDevice,
            154 => DoubleZeroError::MulticastGroupCodeClaimMissing,
            155 => DoubleZeroError::MulticastUserNeedsCreateSubscribe,
            _ => DoubleZeroError::Custom(e),
        }
    }
}

impl From<ProgramError> for DoubleZeroError {
    fn from(e: ProgramError) -> Self {
        match e {
            ProgramError::Custom(e) => e.into(),
            _ => DoubleZeroError::Custom(0),
        }
    }
}

pub trait Validate {
    fn validate(&self) -> Result<(), DoubleZeroError>;

    /// Checks that the account may be written at `new_len` bytes when it currently holds
    /// `current_len` (0 when it is being created). `try_acc_create` and `try_acc_write` call it
    /// before resizing. Accounts are uncapped unless the type overrides this.
    fn validate_account_size(
        &self,
        _current_len: usize,
        _new_len: usize,
    ) -> Result<(), DoubleZeroError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use strum::IntoEnumIterator;

    /// The message writes out the limit because shank reads only a plain string.
    #[test]
    fn test_device_account_too_large_names_the_limit() {
        let limit = crate::state::device::MAX_DEVICE_ACCOUNT_SIZE;
        assert!(DoubleZeroError::DeviceAccountTooLarge
            .to_string()
            .contains(&format!("within {limit} bytes")));
    }

    /// Pins the wire code. `test_error_enum_conversions` below round-trips every variant, so it
    /// would still pass if this one were renumbered; an offchain reader matching on 131 would
    /// not. Rebasing this work over the RFC-29 feed lifecycle already moved it once.
    #[test]
    fn test_invalid_access_pass_type_code() {
        assert_eq!(
            ProgramError::from(DoubleZeroError::InvalidAccessPassType),
            ProgramError::Custom(131)
        );
    }

    #[test]
    fn test_error_enum_conversions() {
        // Using EnumIter ensures all variants are tested - if a new variant is added
        // to the enum, this test will automatically include it.
        for err in DoubleZeroError::iter() {
            let pe: ProgramError = err.clone().into();
            let err2: DoubleZeroError = pe.into();
            assert_eq!(err, err2, "Error conversion failed for {err:?}");
        }

        // EnumIter generates Custom(0) by default, so we explicitly test values
        // outside the known variant range (currently 0-155) to ensure the conversion
        // logic handles arbitrary custom codes correctly.
        for code in [1000u32, 100_000, u32::MAX] {
            let err = DoubleZeroError::Custom(code);
            let pe: ProgramError = err.clone().into();
            let err2: DoubleZeroError = pe.into();
            assert_eq!(err, err2, "Error conversion failed for Custom({code})");
        }
    }

    /// The IDL lists every error except `Custom`, with the code and message that the program
    /// returns, so a client generated from it names each code correctly.
    #[test]
    fn test_idl_errors_match_program_codes() {
        let idl: serde_json::Value =
            serde_json::from_str(include_str!("../idl/doublezero_serviceability.json")).unwrap();
        let listed: Vec<(u64, String, String)> = idl["errors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| {
                (
                    e["code"].as_u64().unwrap(),
                    e["name"].as_str().unwrap().to_string(),
                    e["msg"].as_str().unwrap().to_string(),
                )
            })
            .collect();
        let mut expected: Vec<(u64, String, String)> = DoubleZeroError::iter()
            .filter(|err| !matches!(err, DoubleZeroError::Custom(_)))
            .map(|err| {
                let ProgramError::Custom(code) = ProgramError::from(err.clone()) else {
                    panic!("{err:?} is not a custom program error");
                };
                (code as u64, format!("{err:?}"), err.to_string())
            })
            .collect();
        expected.sort();
        assert_eq!(listed, expected);
    }
}
