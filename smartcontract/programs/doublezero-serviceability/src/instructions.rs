use crate::processors::{
    accesspass::{
        add_feed::AddAccessPassFeedArgs, check_status::CheckStatusAccessPassArgs,
        close::CloseAccessPassArgs, remove_feed::RemoveAccessPassFeedArgs, set::SetAccessPassArgs,
        set_counts::SetAccessPassCountsArgs, set_feed_caps::SetAccessPassFeedCapsArgs,
        set_feeds::SetAccessPassFeedsArgs, set_flags::SetAccessPassFlagsArgs,
    },
    allowlist::{
        foundation::{add::AddFoundationAllowlistArgs, remove::RemoveFoundationAllowlistArgs},
        qa::{add::AddQaAllowlistArgs, remove::RemoveQaAllowlistArgs},
    },
    bond_mirror::write::BondMirrorWriteArgs,
    contributor::{
        create::ContributorCreateArgs, delete::ContributorDeleteArgs,
        resume::ContributorResumeArgs, suspend::ContributorSuspendArgs,
        update::ContributorUpdateArgs,
    },
    device::{
        create::DeviceCreateArgs,
        delete::DeviceDeleteArgs,
        interface::{
            create::DeviceInterfaceCreateArgs, delete::DeviceInterfaceDeleteArgs,
            update::DeviceInterfaceUpdateArgs,
        },
        sethealth::DeviceSetHealthArgs,
        update::DeviceUpdateArgs,
    },
    exchange::{
        create::ExchangeCreateArgs, delete::ExchangeDeleteArgs, resume::ExchangeResumeArgs,
        setdevice::ExchangeSetDeviceArgs, suspend::ExchangeSuspendArgs, update::ExchangeUpdateArgs,
    },
    feed::{
        activate::FeedActivateArgs, create::FeedCreateArgs, delete::FeedDeleteArgs,
        finalize_retirement::FeedFinalizeRetirementArgs, halt::FeedHaltArgs,
        resume::FeedResumeArgs, retire::FeedRetireArgs, update::FeedUpdateArgs,
    },
    globalconfig::set::SetGlobalConfigArgs,
    globalstate::{
        setairdrop::SetAirdropArgs, setauthority::SetAuthorityArgs,
        setfeatureflags::SetFeatureFlagsArgs, setversion::SetVersionArgs,
    },
    index::{create::IndexCreateArgs, delete::IndexDeleteArgs},
    link::{
        accept::LinkAcceptArgs, create::LinkCreateArgs, delete::LinkDeleteArgs,
        sethealth::LinkSetHealthArgs, update::LinkUpdateArgs,
    },
    location::{
        create::LocationCreateArgs, delete::LocationDeleteArgs, resume::LocationResumeArgs,
        suspend::LocationSuspendArgs, update::LocationUpdateArgs,
    },
    migrate::MigrateArgs,
    multicastgroup::{
        allowlist::{
            publisher::{
                add::AddMulticastGroupPubAllowlistArgs,
                remove::RemoveMulticastGroupPubAllowlistArgs,
            },
            subscriber::{
                add::AddMulticastGroupSubAllowlistArgs,
                remove::RemoveMulticastGroupSubAllowlistArgs,
            },
        },
        create::MulticastGroupCreateArgs,
        delete::MulticastGroupDeleteArgs,
        reactivate::MulticastGroupReactivateArgs,
        subscribe::UpdateMulticastGroupRolesArgs,
        subscribe_feed::SubscribeFeedArgs,
        suspend::MulticastGroupSuspendArgs,
        unsubscribe_feed::UnsubscribeFeedArgs,
        update::MulticastGroupUpdateArgs,
    },
    permission::{
        create::PermissionCreateArgs, delete::PermissionDeleteArgs, resume::PermissionResumeArgs,
        suspend::PermissionSuspendArgs, update::PermissionUpdateArgs,
    },
    resource::{
        allocate::ResourceAllocateArgs, closeaccount::ResourceExtensionCloseAccountArgs,
        create::ResourceCreateArgs, deallocate::ResourceDeallocateArgs,
    },
    tenant::{
        add_administrator::TenantAddAdministratorArgs, create::TenantCreateArgs,
        delete::TenantDeleteArgs, remove_administrator::TenantRemoveAdministratorArgs,
        update::TenantUpdateArgs, update_payment_status::UpdatePaymentStatusArgs,
    },
    topology::{
        assign_node_segments::AssignTopologyNodeSegmentsArgs, clear::TopologyClearArgs,
        create::TopologyCreateArgs, delete::TopologyDeleteArgs,
    },
    user::{
        check_access_pass::CheckUserAccessPassArgs, create::UserCreateIbrlArgs,
        create_subscribe::UserCreateSubscribeArgs, delete::UserDeleteArgs,
        requestban::UserRequestBanArgs, set_bgp_status::SetUserBGPStatusArgs,
        update::UserUpdateArgs,
    },
};
use borsh::BorshSerialize;
use shank::ShankInstruction;
use solana_program::program_error::ProgramError;
use std::cmp::PartialEq;

// Instructions that our program can execute
#[derive(BorshSerialize, Debug, PartialEq, Clone, ShankInstruction)]
pub enum DoubleZeroInstruction {
    Migrate(MigrateArgs),                 // variant 0
    InitGlobalState(),                    // variant 1
    SetAuthority(SetAuthorityArgs),       // variant 2
    SetGlobalConfig(SetGlobalConfigArgs), // variant 3

    AddFoundationAllowlist(AddFoundationAllowlistArgs), // variant 4
    RemoveFoundationAllowlist(RemoveFoundationAllowlistArgs), // variant 5
    AddDeviceAllowlist(),                               // variant 6
    RemoveDeviceAllowlist(),                            // variant 7
    AddUserAllowlist(),                                 // variant 8
    RemoveUserAllowlist(),                              // variant 9

    CreateLocation(LocationCreateArgs),   // variant 10
    UpdateLocation(LocationUpdateArgs),   // variant 11
    SuspendLocation(LocationSuspendArgs), // variant 12
    ResumeLocation(LocationResumeArgs),   // variant 13
    DeleteLocation(LocationDeleteArgs),   // variant 14

    CreateExchange(ExchangeCreateArgs),   // variant 15
    UpdateExchange(ExchangeUpdateArgs),   // variant 16
    SuspendExchange(ExchangeSuspendArgs), // variant 17
    ResumeExchange(ExchangeResumeArgs),   // variant 18
    DeleteExchange(ExchangeDeleteArgs),   // variant 19

    CreateDevice(DeviceCreateArgs), // variant 20
    /// Deprecated: handler returns DoubleZeroError::Deprecated. Variant kept
    /// so the borsh discriminant for variant 21 stays stable. See #3623.
    ActivateDevice(), // variant 21
    /// Deprecated: handler returns DoubleZeroError::Deprecated. See #3623.
    RejectDevice(), // variant 22
    UpdateDevice(DeviceUpdateArgs), // variant 23
    SuspendDevice(),                // variant 24
    ResumeDevice(),                 // variant 25
    DeleteDevice(DeviceDeleteArgs), // variant 26
    /// Deprecated: handler returns DoubleZeroError::Deprecated. See #3623.
    CloseAccountDevice(), // variant 27

    CreateLink(LinkCreateArgs), // variant 28
    /// Deprecated: handler returns DoubleZeroError::Deprecated. See #3623.
    ActivateLink(), // variant 29
    /// Deprecated: handler returns DoubleZeroError::Deprecated. See #3623.
    RejectLink(), // variant 30
    UpdateLink(LinkUpdateArgs), // variant 31
    SuspendLink(),              // variant 32
    ResumeLink(),               // variant 33
    DeleteLink(LinkDeleteArgs), // variant 34
    /// Deprecated: handler returns DoubleZeroError::Deprecated. See #3623.
    CloseAccountLink(), // variant 35

    CreateIbrlUser(UserCreateIbrlArgs), // variant 36
    /// Deprecated: handler returns DoubleZeroError::Deprecated. Variant kept
    /// so the borsh discriminant for variant 37 stays stable. See #3622.
    ActivateUser(), // variant 37
    /// Deprecated: handler returns DoubleZeroError::Deprecated. See #3622.
    RejectUser(), // variant 38
    UpdateUser(UserUpdateArgs),         // variant 39
    SuspendUser(),                      // variant 40
    ResumeUser(),                       // variant 41
    /// Still live, and performs no pass type check. New callers send `Delete<Kind>User`
    /// (variants 130-134) instead; deprecating this one is a follow-up, once the
    /// `doublezero-shreds` oracle has moved. See malbeclabs/infra#2470.
    DeleteUser(UserDeleteArgs), // variant 42
    /// Deprecated: handler returns DoubleZeroError::Deprecated. See #3622.
    CloseAccountUser(), // variant 43
    RequestBanUser(UserRequestBanArgs), // variant 44
    /// Deprecated: handler returns DoubleZeroError::Deprecated. See #3622.
    BanUser(), // variant 45

    CreateMulticastGroup(MulticastGroupCreateArgs), // variant 46
    /// Deprecated: handler returns DoubleZeroError::Deprecated. See #3623.
    ActivateMulticastGroup(), // variant 47
    /// Deprecated: handler returns DoubleZeroError::Deprecated. See #3623.
    RejectMulticastGroup(), // variant 48
    UpdateMulticastGroup(MulticastGroupUpdateArgs), // variant 49
    SuspendMulticastGroup(MulticastGroupSuspendArgs), // variant 50
    ReactivateMulticastGroup(MulticastGroupReactivateArgs), // variant 51
    DeleteMulticastGroup(MulticastGroupDeleteArgs), // variant 52
    /// Deprecated: handler returns DoubleZeroError::Deprecated. See #3623.
    DeactivateMulticastGroup(), // variant 53

    AddMulticastGroupPubAllowlist(AddMulticastGroupPubAllowlistArgs), // variant 54
    RemoveMulticastGroupPubAllowlist(RemoveMulticastGroupPubAllowlistArgs), // variant 55
    AddMulticastGroupSubAllowlist(AddMulticastGroupSubAllowlistArgs), // variant 56
    RemoveMulticastGroupSubAllowlist(RemoveMulticastGroupSubAllowlistArgs), // variant 57

    UpdateMulticastGroupRoles(UpdateMulticastGroupRolesArgs), // variant 58
    CreateSubscribeUser(UserCreateSubscribeArgs),             // variant 59

    CreateContributor(ContributorCreateArgs),   // variant 60
    UpdateContributor(ContributorUpdateArgs),   // variant 61
    SuspendContributor(ContributorSuspendArgs), // variant 62
    ResumeContributor(ContributorResumeArgs),   // variant 63
    DeleteContributor(ContributorDeleteArgs),   // variant 64

    SetDeviceExchange(ExchangeSetDeviceArgs), // variant 65
    AcceptLink(LinkAcceptArgs),               // variant 66
    #[account(
        0,
        writable,
        name = "accesspass",
        desc = "AccessPass PDA, seeds [\"doublezero\", \"accesspass\", client_ip, user_payer]"
    )]
    #[account(1, name = "globalstate", desc = "GlobalState PDA")]
    #[account(
        2,
        writable,
        name = "user_payer",
        desc = "Wallet that pays for the users connected with this pass"
    )]
    #[account(
        3,
        writable,
        name = "tenant_remove",
        desc = "Tenant currently on the pass, or the default pubkey (all zeros) for none"
    )]
    #[account(
        4,
        writable,
        name = "tenant_add",
        desc = "Tenant to set on the pass, or the default pubkey (all zeros) for none"
    )]
    #[account(
        5,
        writable,
        signer,
        name = "payer",
        desc = "Transaction fee payer; the authority checked by authorize()"
    )]
    #[account(6, name = "system_program", desc = "System program")]
    #[account(
        7,
        name = "permission",
        desc = "Permission PDA of the payer, seeds [\"doublezero\", \"permission\", payer]. authorize() reads it. Send it also when the payer holds none: an uninitialized PDA is valid"
    )]
    SetAccessPass(SetAccessPassArgs), // variant 67
    SetAirdrop(SetAirdropArgs),               // variant 68
    /// Still live, and performs no pass type check. New callers send
    /// `Close<Kind>AccessPass` (variants 125-129) instead; deprecating this one is a
    /// follow-up, once the `doublezero-shreds` oracle has moved. See malbeclabs/infra#2470.
    #[account(
        0,
        writable,
        name = "accesspass",
        desc = "AccessPass PDA, seeds [\"doublezero\", \"accesspass\", client_ip, user_payer]"
    )]
    #[account(1, writable, name = "globalstate", desc = "GlobalState PDA")]
    #[account(
        2,
        writable,
        signer,
        name = "payer",
        desc = "Transaction fee payer; the authority checked by authorize()"
    )]
    #[account(3, name = "system_program", desc = "System program")]
    #[account(
        4,
        name = "permission",
        desc = "Permission PDA of the payer, seeds [\"doublezero\", \"permission\", payer]. authorize() reads it. Send it also when the payer holds none: an uninitialized PDA is valid"
    )]
    CloseAccessPass(CloseAccessPassArgs), // variant 69
    #[account(
        0,
        writable,
        name = "accesspass",
        desc = "AccessPass PDA, seeds [\"doublezero\", \"accesspass\", client_ip, user_payer]"
    )]
    #[account(1, name = "globalstate", desc = "GlobalState PDA")]
    #[account(
        2,
        writable,
        signer,
        name = "payer",
        desc = "Transaction fee payer; the authority checked by authorize()"
    )]
    #[account(3, name = "system_program", desc = "System program")]
    #[account(
        4,
        name = "permission",
        desc = "Permission PDA of the payer, seeds [\"doublezero\", \"permission\", payer]. authorize() reads it. Send it also when the payer holds none: an uninitialized PDA is valid"
    )]
    CheckStatusAccessPass(CheckStatusAccessPassArgs), // variant 70
    #[account(0, writable, name = "user", desc = "User account to check")]
    #[account(
        1,
        writable,
        name = "accesspass",
        desc = "AccessPass PDA of the user, seeds [\"doublezero\", \"accesspass\", user.client_ip, user.owner]"
    )]
    #[account(2, writable, name = "globalstate", desc = "GlobalState PDA")]
    #[account(
        3,
        writable,
        signer,
        name = "payer",
        desc = "Transaction fee payer; the authority checked by authorize()"
    )]
    #[account(4, name = "system_program", desc = "System program")]
    #[account(
        5,
        name = "permission",
        desc = "Permission PDA of the payer, seeds [\"doublezero\", \"permission\", payer]. authorize() reads it. Send it also when the payer holds none: an uninitialized PDA is valid"
    )]
    CheckUserAccessPass(CheckUserAccessPassArgs), // variant 71

    /// Deprecated: handler returns DoubleZeroError::Deprecated. See #3623.
    ActivateDeviceInterface(), // variant 72
    CreateDeviceInterface(DeviceInterfaceCreateArgs), // variant 73
    DeleteDeviceInterface(DeviceInterfaceDeleteArgs), // variant 74
    /// Deprecated: handler returns DoubleZeroError::Deprecated. See #3623.
    RemoveDeviceInterface(), // variant 75
    UpdateDeviceInterface(DeviceInterfaceUpdateArgs), // variant 76
    /// Deprecated: handler returns DoubleZeroError::Deprecated. See #3623.
    UnlinkDeviceInterface(), // variant 77
    /// Deprecated: handler returns DoubleZeroError::Deprecated. See #3623.
    RejectDeviceInterface(), // variant 78

    SetMinVersion(SetVersionArgs), // variant 79

    AllocateResource(ResourceAllocateArgs),     // variant 80
    CreateResource(ResourceCreateArgs),         // variant 81
    DeallocateResource(ResourceDeallocateArgs), // variant 82

    SetDeviceHealth(DeviceSetHealthArgs), // variant 83
    SetLinkHealth(LinkSetHealthArgs),     // variant 84

    CloseResource(ResourceExtensionCloseAccountArgs), // variant 85

    AddQaAllowlist(AddQaAllowlistArgs),       // variant 86
    RemoveQaAllowlist(RemoveQaAllowlistArgs), // variant 87

    CreateTenant(TenantCreateArgs),                     // variant 88
    UpdateTenant(TenantUpdateArgs),                     // variant 89
    DeleteTenant(TenantDeleteArgs),                     // variant 90
    TenantAddAdministrator(TenantAddAdministratorArgs), // variant 91
    TenantRemoveAdministrator(TenantRemoveAdministratorArgs), // variant 92
    UpdatePaymentStatus(UpdatePaymentStatusArgs),       // variant 93
    SetFeatureFlags(SetFeatureFlagsArgs),               // variant 94

    Deprecated95(), // variant 95 (was ReserveConnection)
    Deprecated96(), // variant 96 (was CloseReservation)

    CreatePermission(PermissionCreateArgs),   // variant 97
    UpdatePermission(PermissionUpdateArgs),   // variant 98
    SuspendPermission(PermissionSuspendArgs), // variant 99
    ResumePermission(PermissionResumeArgs),   // variant 100
    DeletePermission(PermissionDeleteArgs),   // variant 101

    Deprecated102(), // variant 102 (was CreateReservedSubscribeUser)
    Deprecated103(), // variant 103 (was DeleteReservedSubscribeUser)

    CreateIndex(IndexCreateArgs),           // variant 104
    DeleteIndex(IndexDeleteArgs),           // variant 105
    SetUserBGPStatus(SetUserBGPStatusArgs), // variant 106

    CreateTopology(TopologyCreateArgs), // variant 107
    DeleteTopology(TopologyDeleteArgs), // variant 108
    ClearTopology(TopologyClearArgs),   // variant 109
    AssignTopologyNodeSegments(AssignTopologyNodeSegmentsArgs), // variant 110

    Deprecated111(), // variant 111, (was MigrateDeviceInterfaces)

    CreateFeed(FeedCreateArgs), // variant 112
    UpdateFeed(FeedUpdateArgs), // variant 113
    DeleteFeed(FeedDeleteArgs), // variant 114
    /// Not in the IDL: the processor reads one Feed account per entry in `args.feeds` between
    /// `globalstate` and `payer`, and a fixed IDL account list cannot place them.
    SetAccessPassFeeds(SetAccessPassFeedsArgs), // variant 115
    #[account(
        0,
        writable,
        name = "accesspass",
        desc = "AccessPass PDA, seeds [\"doublezero\", \"accesspass\", client_ip, user_payer]"
    )]
    #[account(1, name = "globalstate", desc = "GlobalState PDA")]
    #[account(
        2,
        writable,
        signer,
        name = "payer",
        desc = "Transaction fee payer; the authority checked by authorize()"
    )]
    #[account(3, name = "system_program", desc = "System program")]
    #[account(
        4,
        name = "permission",
        desc = "Permission PDA of the payer, seeds [\"doublezero\", \"permission\", payer]. authorize() reads it. Send it also when the payer holds none: an uninitialized PDA is valid"
    )]
    SetAccessPassFlags(SetAccessPassFlagsArgs), // variant 116

    SubscribeFeed(SubscribeFeedArgs),     // variant 117
    UnsubscribeFeed(UnsubscribeFeedArgs), // variant 118

    WriteBondMirror(BondMirrorWriteArgs), // variant 119

    HaltFeed(FeedHaltArgs),                             // variant 120
    ResumeFeed(FeedResumeArgs),                         // variant 121
    RetireFeed(FeedRetireArgs),                         // variant 122
    FinalizeFeedRetirement(FeedFinalizeRetirementArgs), // variant 123
    ActivateFeed(FeedActivateArgs),                     // variant 124

    /// One close instruction per `AccessPassType`. Each refuses a pass of any other
    /// kind with `InvalidAccessPassType`. See malbeclabs/infra#2470.
    #[account(
        0,
        writable,
        name = "accesspass",
        desc = "AccessPass PDA, seeds [\"doublezero\", \"accesspass\", client_ip, user_payer]"
    )]
    #[account(1, writable, name = "globalstate", desc = "GlobalState PDA")]
    #[account(
        2,
        writable,
        signer,
        name = "payer",
        desc = "Transaction fee payer; the authority checked by authorize()"
    )]
    #[account(3, name = "system_program", desc = "System program")]
    #[account(
        4,
        name = "permission",
        desc = "Permission PDA of the payer, seeds [\"doublezero\", \"permission\", payer]. authorize() reads it. Send it also when the payer holds none: an uninitialized PDA is valid"
    )]
    ClosePrepaidAccessPass(CloseAccessPassArgs), // variant 125
    #[account(
        0,
        writable,
        name = "accesspass",
        desc = "AccessPass PDA, seeds [\"doublezero\", \"accesspass\", client_ip, user_payer]"
    )]
    #[account(1, writable, name = "globalstate", desc = "GlobalState PDA")]
    #[account(
        2,
        writable,
        signer,
        name = "payer",
        desc = "Transaction fee payer; the authority checked by authorize()"
    )]
    #[account(3, name = "system_program", desc = "System program")]
    #[account(
        4,
        name = "permission",
        desc = "Permission PDA of the payer, seeds [\"doublezero\", \"permission\", payer]. authorize() reads it. Send it also when the payer holds none: an uninitialized PDA is valid"
    )]
    CloseSolanaValidatorAccessPass(CloseAccessPassArgs), // variant 126
    #[account(
        0,
        writable,
        name = "accesspass",
        desc = "AccessPass PDA, seeds [\"doublezero\", \"accesspass\", client_ip, user_payer]"
    )]
    #[account(1, writable, name = "globalstate", desc = "GlobalState PDA")]
    #[account(
        2,
        writable,
        signer,
        name = "payer",
        desc = "Transaction fee payer; the authority checked by authorize()"
    )]
    #[account(3, name = "system_program", desc = "System program")]
    #[account(
        4,
        name = "permission",
        desc = "Permission PDA of the payer, seeds [\"doublezero\", \"permission\", payer]. authorize() reads it. Send it also when the payer holds none: an uninitialized PDA is valid"
    )]
    CloseSolanaRPCAccessPass(CloseAccessPassArgs), // variant 127
    #[account(
        0,
        writable,
        name = "accesspass",
        desc = "AccessPass PDA, seeds [\"doublezero\", \"accesspass\", client_ip, user_payer]"
    )]
    #[account(1, writable, name = "globalstate", desc = "GlobalState PDA")]
    #[account(
        2,
        writable,
        signer,
        name = "payer",
        desc = "Transaction fee payer; the authority checked by authorize()"
    )]
    #[account(3, name = "system_program", desc = "System program")]
    #[account(
        4,
        name = "permission",
        desc = "Permission PDA of the payer, seeds [\"doublezero\", \"permission\", payer]. authorize() reads it. Send it also when the payer holds none: an uninitialized PDA is valid"
    )]
    CloseOthersAccessPass(CloseAccessPassArgs), // variant 128
    #[account(
        0,
        writable,
        name = "accesspass",
        desc = "AccessPass PDA, seeds [\"doublezero\", \"accesspass\", client_ip, user_payer]"
    )]
    #[account(1, writable, name = "globalstate", desc = "GlobalState PDA")]
    #[account(
        2,
        writable,
        signer,
        name = "payer",
        desc = "Transaction fee payer; the authority checked by authorize()"
    )]
    #[account(3, name = "system_program", desc = "System program")]
    #[account(
        4,
        name = "permission",
        desc = "Permission PDA of the payer, seeds [\"doublezero\", \"permission\", payer]. authorize() reads it. Send it also when the payer holds none: an uninitialized PDA is valid"
    )]
    CloseEdgeSeatAccessPass(CloseAccessPassArgs), // variant 129

    /// One delete instruction per `AccessPassType`, keyed on the kind of pass the user
    /// holds. Each refuses a user on a pass of any other kind with
    /// `InvalidAccessPassType`. See malbeclabs/infra#2470.
    DeletePrepaidUser(UserDeleteArgs), // variant 130
    DeleteSolanaValidatorUser(UserDeleteArgs), // variant 131
    DeleteSolanaRPCUser(UserDeleteArgs),       // variant 132
    DeleteOthersUser(UserDeleteArgs),          // variant 133
    DeleteEdgeSeatUser(UserDeleteArgs),        // variant 134

    #[account(
        0,
        writable,
        name = "accesspass",
        desc = "AccessPass PDA, seeds [\"doublezero\", \"accesspass\", client_ip, user_payer]"
    )]
    #[account(1, name = "globalstate", desc = "GlobalState PDA")]
    #[account(
        2,
        writable,
        signer,
        name = "payer",
        desc = "Transaction fee payer; the authority checked by authorize()"
    )]
    #[account(3, name = "system_program", desc = "System program")]
    #[account(
        4,
        name = "permission",
        desc = "Permission PDA of the payer, seeds [\"doublezero\", \"permission\", payer]. authorize() reads it. Send it also when the payer holds none: an uninitialized PDA is valid"
    )]
    SetAccessPassCounts(SetAccessPassCountsArgs), // variant 135
    AddAccessPassFeed(AddAccessPassFeedArgs), // variant 136
    RemoveAccessPassFeed(RemoveAccessPassFeedArgs), // variant 137
    SetAccessPassFeedCaps(SetAccessPassFeedCapsArgs), // variant 138
}

impl DoubleZeroInstruction {
    pub fn pack(&self) -> Vec<u8> {
        borsh::to_vec(&self).unwrap()
    }
    #[rustfmt::skip]
    pub fn unpack(input: &[u8]) -> Result<Self, ProgramError> {
        let (&instruction, rest) = input
            .split_first()
            .ok_or(ProgramError::InvalidInstructionData)?;

        match instruction {
            0 => Ok(Self::Migrate(MigrateArgs::try_from(rest).unwrap())),
            1 => Ok(Self::InitGlobalState()),
            2 => Ok(Self::SetAuthority(SetAuthorityArgs::try_from(rest).unwrap())),
            3 => Ok(Self::SetGlobalConfig(SetGlobalConfigArgs::try_from(rest).unwrap())),

            4 => Ok(Self::AddFoundationAllowlist(AddFoundationAllowlistArgs::try_from(rest).unwrap())),
            5 => Ok(Self::RemoveFoundationAllowlist(RemoveFoundationAllowlistArgs::try_from(rest).unwrap())),
            6 => Ok(Self::AddDeviceAllowlist()),
            7 => Ok(Self::RemoveDeviceAllowlist()),
            8 => Ok(Self::AddUserAllowlist()),
            9 => Ok(Self::RemoveUserAllowlist()),

            10 => Ok(Self::CreateLocation(LocationCreateArgs::try_from(rest).unwrap())),
            11 => Ok(Self::UpdateLocation(LocationUpdateArgs::try_from(rest).unwrap())),
            12 => Ok(Self::SuspendLocation(LocationSuspendArgs::try_from(rest).unwrap())),
            13 => Ok(Self::ResumeLocation(LocationResumeArgs::try_from(rest).unwrap())),
            14 => Ok(Self::DeleteLocation(LocationDeleteArgs::try_from(rest).unwrap())),

            15 => Ok(Self::CreateExchange(ExchangeCreateArgs::try_from(rest).unwrap())),
            16 => Ok(Self::UpdateExchange(ExchangeUpdateArgs::try_from(rest).unwrap())),
            17 => Ok(Self::SuspendExchange(ExchangeSuspendArgs::try_from(rest).unwrap())),
            18 => Ok(Self::ResumeExchange(ExchangeResumeArgs::try_from(rest).unwrap())),
            19 => Ok(Self::DeleteExchange(ExchangeDeleteArgs::try_from(rest).unwrap())),

            20 => Ok(Self::CreateDevice(DeviceCreateArgs::try_from(rest).unwrap())),
            21 => Ok(Self::ActivateDevice()),
            22 => Ok(Self::RejectDevice()),
            23 => Ok(Self::UpdateDevice(DeviceUpdateArgs::try_from(rest).unwrap())),
            24 => Ok(Self::SuspendDevice()),
            25 => Ok(Self::ResumeDevice()),
            26 => Ok(Self::DeleteDevice(DeviceDeleteArgs::try_from(rest).unwrap())),
            27 => Ok(Self::CloseAccountDevice()),

            28 => Ok(Self::CreateLink(LinkCreateArgs::try_from(rest).unwrap())),
            29 => Ok(Self::ActivateLink()),
            30 => Ok(Self::RejectLink()),
            31 => Ok(Self::UpdateLink(LinkUpdateArgs::try_from(rest).unwrap())),
            32 => Ok(Self::SuspendLink()),
            33 => Ok(Self::ResumeLink()),
            34 => Ok(Self::DeleteLink(LinkDeleteArgs::try_from(rest).unwrap())),
            35 => Ok(Self::CloseAccountLink()),

            36 => Ok(Self::CreateIbrlUser(UserCreateIbrlArgs::try_from(rest).unwrap())),
            37 => Ok(Self::ActivateUser()),
            38 => Ok(Self::RejectUser()),
            39 => Ok(Self::UpdateUser(UserUpdateArgs::try_from(rest).unwrap())),
            40 => Ok(Self::SuspendUser()),
            41 => Ok(Self::ResumeUser()),
            42 => Ok(Self::DeleteUser(UserDeleteArgs::try_from(rest).unwrap())),
            43 => Ok(Self::CloseAccountUser()),
            44 => Ok(Self::RequestBanUser(UserRequestBanArgs::try_from(rest).unwrap())),
            45 => Ok(Self::BanUser()),


            46 => Ok(Self::CreateMulticastGroup(MulticastGroupCreateArgs::try_from(rest).unwrap())),
            47 => Ok(Self::ActivateMulticastGroup()),
            48 => Ok(Self::RejectMulticastGroup()),
            49 => Ok(Self::UpdateMulticastGroup(MulticastGroupUpdateArgs::try_from(rest).unwrap())),
            50 => Ok(Self::SuspendMulticastGroup(MulticastGroupSuspendArgs::try_from(rest).unwrap())),
            51 => Ok(Self::ReactivateMulticastGroup(MulticastGroupReactivateArgs::try_from(rest).unwrap())),
            52 => Ok(Self::DeleteMulticastGroup(MulticastGroupDeleteArgs::try_from(rest).unwrap())),
            53 => Ok(Self::DeactivateMulticastGroup()),

            54 => Ok(Self::AddMulticastGroupPubAllowlist(AddMulticastGroupPubAllowlistArgs::try_from(rest).unwrap())),
            55 => Ok(Self::RemoveMulticastGroupPubAllowlist(RemoveMulticastGroupPubAllowlistArgs::try_from(rest).unwrap())),
            56 => Ok(Self::AddMulticastGroupSubAllowlist(AddMulticastGroupSubAllowlistArgs::try_from(rest).unwrap())),
            57 => Ok(Self::RemoveMulticastGroupSubAllowlist(RemoveMulticastGroupSubAllowlistArgs::try_from(rest).unwrap())),
            58 => Ok(Self::UpdateMulticastGroupRoles(UpdateMulticastGroupRolesArgs::try_from(rest).unwrap())),
            59 => Ok(Self::CreateSubscribeUser(UserCreateSubscribeArgs::try_from(rest).unwrap())),

            60 => Ok(Self::CreateContributor(ContributorCreateArgs::try_from(rest).unwrap())),
            61 => Ok(Self::UpdateContributor(ContributorUpdateArgs::try_from(rest).unwrap())),
            62 => Ok(Self::SuspendContributor(ContributorSuspendArgs::try_from(rest).unwrap())),
            63 => Ok(Self::ResumeContributor(ContributorResumeArgs::try_from(rest).unwrap())),
            64 => Ok(Self::DeleteContributor(ContributorDeleteArgs::try_from(rest).unwrap())),

            65 => Ok(Self::SetDeviceExchange(ExchangeSetDeviceArgs::try_from(rest).unwrap())),
            66 => Ok(Self::AcceptLink(LinkAcceptArgs::try_from(rest).unwrap())),
            67 => Ok(Self::SetAccessPass(SetAccessPassArgs::try_from(rest).unwrap())),

            68 => Ok(Self::SetAirdrop(SetAirdropArgs::try_from(rest).unwrap())),
            69 => Ok(Self::CloseAccessPass(CloseAccessPassArgs::try_from(rest).unwrap())),
            70 => Ok(Self::CheckStatusAccessPass(CheckStatusAccessPassArgs::try_from(rest).unwrap())),
            71 => Ok(Self::CheckUserAccessPass(CheckUserAccessPassArgs::try_from(rest).unwrap())),

            72 => Ok(Self::ActivateDeviceInterface()),
            73 => Ok(Self::CreateDeviceInterface(DeviceInterfaceCreateArgs::try_from(rest).unwrap())),
            74 => Ok(Self::DeleteDeviceInterface(DeviceInterfaceDeleteArgs::try_from(rest).unwrap())),
            75 => Ok(Self::RemoveDeviceInterface()),
            76 => Ok(Self::UpdateDeviceInterface(DeviceInterfaceUpdateArgs::try_from(rest).unwrap())),
            77 => Ok(Self::UnlinkDeviceInterface()),
            78 => Ok(Self::RejectDeviceInterface()),

            79 => Ok(Self::SetMinVersion(SetVersionArgs::try_from(rest).unwrap())),
            80 => Ok(Self::AllocateResource(ResourceAllocateArgs::try_from(rest).unwrap())),
            81 => Ok(Self::CreateResource(ResourceCreateArgs::try_from(rest).unwrap())),
            82 => Ok(Self::DeallocateResource(ResourceDeallocateArgs::try_from(rest).unwrap())),
            83 => Ok(Self::SetDeviceHealth(DeviceSetHealthArgs::try_from(rest).unwrap())),
            84 => Ok(Self::SetLinkHealth(LinkSetHealthArgs::try_from(rest).unwrap())),
            85 => Ok(Self::CloseResource(ResourceExtensionCloseAccountArgs::try_from(rest).unwrap())),

            86 => Ok(Self::AddQaAllowlist(AddQaAllowlistArgs::try_from(rest).unwrap())),
            87 => Ok(Self::RemoveQaAllowlist(RemoveQaAllowlistArgs::try_from(rest).unwrap())),

            88 => Ok(Self::CreateTenant(TenantCreateArgs::try_from(rest).unwrap())),
            89 => Ok(Self::UpdateTenant(TenantUpdateArgs::try_from(rest).unwrap())),
            90 => Ok(Self::DeleteTenant(TenantDeleteArgs::try_from(rest).unwrap())),
            91 => Ok(Self::TenantAddAdministrator(TenantAddAdministratorArgs::try_from(rest).unwrap())),
            92 => Ok(Self::TenantRemoveAdministrator(TenantRemoveAdministratorArgs::try_from(rest).unwrap())),
            93 => Ok(Self::UpdatePaymentStatus(UpdatePaymentStatusArgs::try_from(rest).unwrap())),
            94 => Ok(Self::SetFeatureFlags(SetFeatureFlagsArgs::try_from(rest).unwrap())),

            97 => Ok(Self::CreatePermission(PermissionCreateArgs::try_from(rest).unwrap())),
            98 => Ok(Self::UpdatePermission(PermissionUpdateArgs::try_from(rest).unwrap())),
            99 => Ok(Self::SuspendPermission(PermissionSuspendArgs::try_from(rest).unwrap())),
            100 => Ok(Self::ResumePermission(PermissionResumeArgs::try_from(rest).unwrap())),
            101 => Ok(Self::DeletePermission(PermissionDeleteArgs::try_from(rest).unwrap())),


            104 => Ok(Self::CreateIndex(IndexCreateArgs::try_from(rest).unwrap())),
            105 => Ok(Self::DeleteIndex(IndexDeleteArgs::try_from(rest).unwrap())),
            106 => Ok(Self::SetUserBGPStatus(SetUserBGPStatusArgs::try_from(rest).unwrap())),

            107 => Ok(Self::CreateTopology(TopologyCreateArgs::try_from(rest).unwrap())),
            108 => Ok(Self::DeleteTopology(TopologyDeleteArgs::try_from(rest).unwrap())),
            109 => Ok(Self::ClearTopology(TopologyClearArgs::try_from(rest).unwrap())),
            110 => Ok(Self::AssignTopologyNodeSegments(AssignTopologyNodeSegmentsArgs::try_from(rest).unwrap())),
            111 => Ok(Self::Deprecated111()),

            112 => Ok(Self::CreateFeed(FeedCreateArgs::try_from(rest).unwrap())),
            113 => Ok(Self::UpdateFeed(FeedUpdateArgs::try_from(rest).unwrap())),
            114 => Ok(Self::DeleteFeed(FeedDeleteArgs::try_from(rest).unwrap())),
            115 => Ok(Self::SetAccessPassFeeds(SetAccessPassFeedsArgs::try_from(rest).unwrap())),
            116 => Ok(Self::SetAccessPassFlags(SetAccessPassFlagsArgs::try_from(rest).unwrap())),

            117 => Ok(Self::SubscribeFeed(SubscribeFeedArgs::try_from(rest).unwrap())),
            118 => Ok(Self::UnsubscribeFeed(UnsubscribeFeedArgs::try_from(rest).unwrap())),
            119 => Ok(Self::WriteBondMirror(
                BondMirrorWriteArgs::try_from(rest).unwrap(),
            )),
            120 => Ok(Self::HaltFeed(FeedHaltArgs::try_from(rest).unwrap())),
            121 => Ok(Self::ResumeFeed(FeedResumeArgs::try_from(rest).unwrap())),
            122 => Ok(Self::RetireFeed(FeedRetireArgs::try_from(rest).unwrap())),
            123 => Ok(Self::FinalizeFeedRetirement(
                FeedFinalizeRetirementArgs::try_from(rest).unwrap(),
            )),
            124 => Ok(Self::ActivateFeed(
                FeedActivateArgs::try_from(rest).unwrap(),
            )),

            125 => Ok(Self::ClosePrepaidAccessPass(CloseAccessPassArgs::try_from(rest).unwrap())),
            126 => Ok(Self::CloseSolanaValidatorAccessPass(CloseAccessPassArgs::try_from(rest).unwrap())),
            127 => Ok(Self::CloseSolanaRPCAccessPass(CloseAccessPassArgs::try_from(rest).unwrap())),
            128 => Ok(Self::CloseOthersAccessPass(CloseAccessPassArgs::try_from(rest).unwrap())),
            129 => Ok(Self::CloseEdgeSeatAccessPass(CloseAccessPassArgs::try_from(rest).unwrap())),

            130 => Ok(Self::DeletePrepaidUser(UserDeleteArgs::try_from(rest).unwrap())),
            131 => Ok(Self::DeleteSolanaValidatorUser(UserDeleteArgs::try_from(rest).unwrap())),
            132 => Ok(Self::DeleteSolanaRPCUser(UserDeleteArgs::try_from(rest).unwrap())),
            133 => Ok(Self::DeleteOthersUser(UserDeleteArgs::try_from(rest).unwrap())),
            134 => Ok(Self::DeleteEdgeSeatUser(UserDeleteArgs::try_from(rest).unwrap())),

            135 => Ok(Self::SetAccessPassCounts(
                SetAccessPassCountsArgs::try_from(rest).map_err(ProgramError::from)?,
            )),
            136 => Ok(Self::AddAccessPassFeed(
                AddAccessPassFeedArgs::try_from(rest).map_err(ProgramError::from)?,
            )),
            137 => Ok(Self::RemoveAccessPassFeed(
                RemoveAccessPassFeedArgs::try_from(rest).map_err(ProgramError::from)?,
            )),
            138 => Ok(Self::SetAccessPassFeedCaps(
                SetAccessPassFeedCapsArgs::try_from(rest).map_err(ProgramError::from)?,
            )),

            _ => Err(ProgramError::InvalidInstructionData),
        }
    }

    pub fn get_name(&self) -> String {
        match self {
            Self::Migrate(_) => "Migrate".to_string(), // variant 0
            Self::InitGlobalState() => "InitGlobalState".to_string(), // variant 1
            Self::SetAuthority(_) => "SetAuthority".to_string(), // variant 2
            Self::SetGlobalConfig(_) => "SetGlobalConfig".to_string(), // variant 3

            Self::AddFoundationAllowlist(_) => "AddFoundationAllowlist".to_string(), // variant 4
            Self::RemoveFoundationAllowlist(_) => "RemoveFoundationAllowlist".to_string(), // variant 5
            Self::AddDeviceAllowlist() => "AddDeviceAllowlist".to_string(), // variant 6
            Self::RemoveDeviceAllowlist() => "RemoveDeviceAllowlist".to_string(), // variant 7
            Self::AddUserAllowlist() => "AddUserAllowlist".to_string(),     // variant 8
            Self::RemoveUserAllowlist() => "RemoveUserAllowlist".to_string(), // variant 9

            Self::CreateLocation(_) => "CreateLocation".to_string(), // variant 10
            Self::UpdateLocation(_) => "UpdateLocation".to_string(), // variant 11
            Self::SuspendLocation(_) => "SuspendLocation".to_string(), // variant 12
            Self::ResumeLocation(_) => "ResumeLocation".to_string(), // variant 13
            Self::DeleteLocation(_) => "DeleteLocation".to_string(), // variant 14

            Self::CreateExchange(_) => "CreateExchange".to_string(), // variant 15
            Self::UpdateExchange(_) => "UpdateExchange".to_string(), // variant 16
            Self::SuspendExchange(_) => "SuspendExchange".to_string(), // variant 17
            Self::ResumeExchange(_) => "ResumeExchange".to_string(), // variant 18
            Self::DeleteExchange(_) => "DeleteExchange".to_string(), // variant 19

            Self::CreateDevice(_) => "CreateDevice".to_string(), // variant 20
            Self::ActivateDevice() => "ActivateDevice".to_string(), // variant 21
            Self::RejectDevice() => "RejectDevice".to_string(),  // variant 22
            Self::UpdateDevice(_) => "UpdateDevice".to_string(), // variant 23
            Self::SuspendDevice() => "SuspendDevice".to_string(), // variant 24
            Self::ResumeDevice() => "ResumeDevice".to_string(),  // variant 25
            Self::DeleteDevice(_) => "DeleteDevice".to_string(), // variant 26
            Self::CloseAccountDevice() => "CloseAccountDevice".to_string(), // variant 27

            Self::CreateLink(_) => "CreateLink".to_string(), // variant 28
            Self::ActivateLink() => "ActivateLink".to_string(), // variant 29
            Self::RejectLink() => "RejectLink".to_string(),  // variant 30
            Self::UpdateLink(_) => "UpdateLink".to_string(), // variant 31
            Self::SuspendLink() => "SuspendLink".to_string(), // variant 32
            Self::ResumeLink() => "ResumeLink".to_string(),  // variant 33
            Self::DeleteLink(_) => "DeleteLink".to_string(), // variant 34
            Self::CloseAccountLink() => "CloseAccountLink".to_string(), // variant 35

            Self::CreateIbrlUser(_) => "CreateIbrlUser".to_string(), // variant 36
            Self::ActivateUser() => "ActivateUser".to_string(),      // variant 37
            Self::RejectUser() => "RejectUser".to_string(),          // variant 38
            Self::UpdateUser(_) => "UpdateUser".to_string(),         // variant 39
            Self::SuspendUser() => "SuspendUser".to_string(),        // variant 40
            Self::ResumeUser() => "ResumeUser".to_string(),          // variant 41
            Self::DeleteUser(_) => "DeleteUser".to_string(),         // variant 42
            Self::CloseAccountUser() => "CloseAccountUser".to_string(), // variant 43

            Self::RequestBanUser(_) => "RequestBanUser".to_string(), // variant 44
            Self::BanUser() => "BanUser".to_string(),                // variant 45

            Self::CreateMulticastGroup(_) => "CreateMulticastGroup".to_string(), // variant 46
            Self::ActivateMulticastGroup() => "ActivateMulticastGroup".to_string(), // variant 47
            Self::RejectMulticastGroup() => "RejectMulticastGroup".to_string(),  // variant 48
            Self::SuspendMulticastGroup(_) => "SuspendMulticastGroup".to_string(), // variant 49
            Self::ReactivateMulticastGroup(_) => "ReactivateMulticastGroup".to_string(), // variant 50
            Self::DeleteMulticastGroup(_) => "DeleteMulticastGroup".to_string(), // variant 51
            Self::UpdateMulticastGroup(_) => "UpdateMulticastGroup".to_string(), // variant 52
            Self::DeactivateMulticastGroup() => "DeactivateMulticastGroup".to_string(), // variant 53

            Self::AddMulticastGroupPubAllowlist(_) => "AddMulticastGroupPubAllowlist".to_string(), // variant 54
            Self::RemoveMulticastGroupPubAllowlist(_) => {
                "RemoveMulticastGroupPubAllowlist".to_string()
            } // variant 55
            Self::AddMulticastGroupSubAllowlist(_) => "AddMulticastGroupSubAllowlist".to_string(), // variant 56
            Self::RemoveMulticastGroupSubAllowlist(_) => {
                "RemoveMulticastGroupSubAllowlist".to_string()
            } // variant 57

            Self::UpdateMulticastGroupRoles(_) => "UpdateMulticastGroupRoles".to_string(), // variant 58
            Self::CreateSubscribeUser(_) => "CreateSubscribeUser".to_string(), // variant 59

            Self::CreateContributor(_) => "CreateContributor".to_string(), // variant 60
            Self::UpdateContributor(_) => "UpdateContributor".to_string(), // variant 61
            Self::SuspendContributor(_) => "SuspendContributor".to_string(), // variant 62
            Self::ResumeContributor(_) => "ResumeContributor".to_string(), // variant 63
            Self::DeleteContributor(_) => "DeleteContributor".to_string(), // variant 64

            Self::SetDeviceExchange(_) => "SetDeviceExchange".to_string(), // variant 65
            Self::AcceptLink(_) => "AcceptLink".to_string(),               // variant 66
            Self::SetAccessPass(_) => "SetAccessPass".to_string(),         // variant 67
            Self::SetAirdrop(_) => "SetAirdrop".to_string(),               // variant 68
            Self::CloseAccessPass(_) => "CloseAccessPass".to_string(),     // variant 69
            Self::CheckStatusAccessPass(_) => "CheckStatusAccessPass".to_string(), // variant 70
            Self::CheckUserAccessPass(_) => "CheckUserAccessPass".to_string(), // variant 71

            Self::ActivateDeviceInterface() => "ActivateDeviceInterface".to_string(), // variant 72
            Self::CreateDeviceInterface(_) => "CreateDeviceInterface".to_string(),    // variant 73
            Self::DeleteDeviceInterface(_) => "DeleteDeviceInterface".to_string(),    // variant 74
            Self::RemoveDeviceInterface() => "RemoveDeviceInterface".to_string(),     // variant 75
            Self::UpdateDeviceInterface(_) => "UpdateDeviceInterface".to_string(),    // variant 76
            Self::UnlinkDeviceInterface() => "UnlinkDeviceInterface".to_string(),     // variant 77
            Self::RejectDeviceInterface() => "RejectDeviceInterface".to_string(),     // variant 78

            Self::SetMinVersion(_) => "SetMinVersion".to_string(), // variant 79
            Self::AllocateResource(_) => "AllocateResource".to_string(), // variant 80
            Self::CreateResource(_) => "CreateResource".to_string(), // variant 81
            Self::DeallocateResource(_) => "DeallocateResource".to_string(), // variant 82
            Self::SetDeviceHealth(_) => "SetDeviceHealth".to_string(), // variant 83
            Self::SetLinkHealth(_) => "SetLinkHealth".to_string(), // variant 84
            Self::CloseResource(_) => "CloseResource".to_string(), // variant 85

            Self::AddQaAllowlist(_) => "AddQaAllowlist".to_string(), // variant 86
            Self::RemoveQaAllowlist(_) => "RemoveQaAllowlist".to_string(), // variant 87

            Self::CreateTenant(_) => "CreateTenant".to_string(), // variant 88
            Self::UpdateTenant(_) => "UpdateTenant".to_string(), // variant 89
            Self::DeleteTenant(_) => "DeleteTenant".to_string(), // variant 90
            Self::TenantAddAdministrator(_) => "TenantAddAdministrator".to_string(), // variant 91
            Self::TenantRemoveAdministrator(_) => "TenantRemoveAdministrator".to_string(), // variant 92
            Self::UpdatePaymentStatus(_) => "UpdatePaymentStatus".to_string(), // variant 93
            Self::SetFeatureFlags(_) => "SetFeatureFlags".to_string(),         // variant 94

            Self::Deprecated95() => "Deprecated95".to_string(),
            Self::Deprecated96() => "Deprecated96".to_string(),

            Self::CreatePermission(_) => "CreatePermission".to_string(), // variant 97
            Self::UpdatePermission(_) => "UpdatePermission".to_string(), // variant 98
            Self::SuspendPermission(_) => "SuspendPermission".to_string(), // variant 99
            Self::ResumePermission(_) => "ResumePermission".to_string(), // variant 100
            Self::DeletePermission(_) => "DeletePermission".to_string(), // variant 101

            Self::Deprecated102() => "Deprecated102".to_string(),
            Self::Deprecated103() => "Deprecated103".to_string(),

            Self::CreateIndex(_) => "CreateIndex".to_string(), // variant 104
            Self::DeleteIndex(_) => "DeleteIndex".to_string(), // variant 105
            Self::SetUserBGPStatus(_) => "SetUserBGPStatus".to_string(), // variant 106

            Self::CreateTopology(_) => "CreateTopology".to_string(), // variant 107
            Self::DeleteTopology(_) => "DeleteTopology".to_string(), // variant 108
            Self::ClearTopology(_) => "ClearTopology".to_string(),   // variant 109
            Self::AssignTopologyNodeSegments(_) => "AssignTopologyNodeSegments".to_string(), // variant 110
            Self::Deprecated111() => "Deprecated111".to_string(), // variant 111

            Self::CreateFeed(_) => "CreateFeed".to_string(), // variant 112
            Self::WriteBondMirror(_) => "WriteBondMirror".to_string(), // variant 119
            Self::HaltFeed(_) => "HaltFeed".to_string(),     // variant 120
            Self::ResumeFeed(_) => "ResumeFeed".to_string(), // variant 121
            Self::RetireFeed(_) => "RetireFeed".to_string(), // variant 122
            Self::FinalizeFeedRetirement(_) => "FinalizeFeedRetirement".to_string(), // variant 123
            Self::ActivateFeed(_) => "ActivateFeed".to_string(), // variant 124
            Self::UpdateFeed(_) => "UpdateFeed".to_string(), // variant 113
            Self::DeleteFeed(_) => "DeleteFeed".to_string(), // variant 114
            Self::SetAccessPassFeeds(_) => "SetAccessPassFeeds".to_string(), // variant 115
            Self::SetAccessPassFlags(_) => "SetAccessPassFlags".to_string(), // variant 116
            Self::SubscribeFeed(_) => "SubscribeFeed".to_string(), // variant 117
            Self::UnsubscribeFeed(_) => "UnsubscribeFeed".to_string(), // variant 118

            Self::ClosePrepaidAccessPass(_) => "ClosePrepaidAccessPass".to_string(), // variant 125
            Self::CloseSolanaValidatorAccessPass(_) => "CloseSolanaValidatorAccessPass".to_string(), // variant 126
            Self::CloseSolanaRPCAccessPass(_) => "CloseSolanaRPCAccessPass".to_string(), // variant 127
            Self::CloseOthersAccessPass(_) => "CloseOthersAccessPass".to_string(), // variant 128
            Self::CloseEdgeSeatAccessPass(_) => "CloseEdgeSeatAccessPass".to_string(), // variant 129

            Self::DeletePrepaidUser(_) => "DeletePrepaidUser".to_string(), // variant 130
            Self::DeleteSolanaValidatorUser(_) => "DeleteSolanaValidatorUser".to_string(), // variant 131
            Self::DeleteSolanaRPCUser(_) => "DeleteSolanaRPCUser".to_string(), // variant 132
            Self::DeleteOthersUser(_) => "DeleteOthersUser".to_string(),       // variant 133
            Self::DeleteEdgeSeatUser(_) => "DeleteEdgeSeatUser".to_string(),   // variant 134
            Self::SetAccessPassCounts(_) => "SetAccessPassCounts".to_string(), // variant 135
            Self::AddAccessPassFeed(_) => "AddAccessPassFeed".to_string(),     // variant 136
            Self::RemoveAccessPassFeed(_) => "RemoveAccessPassFeed".to_string(), // variant 137
            Self::SetAccessPassFeedCaps(_) => "SetAccessPassFeedCaps".to_string(), // variant 138
        }
    }

    pub fn get_args(&self) -> String {
        match self {
            Self::Migrate(args) => format!("{args:?}"), // variant 0
            Self::InitGlobalState() => "".to_string(),  // variant 1
            Self::SetAuthority(args) => format!("{args:?}"), // variant 2
            Self::SetGlobalConfig(args) => format!("{args:?}"), // variant 3

            Self::AddFoundationAllowlist(args) => format!("{args:?}"), // variant 4
            Self::RemoveFoundationAllowlist(args) => format!("{args:?}"), // variant 5
            Self::AddDeviceAllowlist() => "".to_string(),              // variant 6
            Self::RemoveDeviceAllowlist() => "".to_string(),           // variant 7
            Self::AddUserAllowlist() => "".to_string(),                // variant 8
            Self::RemoveUserAllowlist() => "".to_string(),             // variant 9

            Self::CreateLocation(args) => format!("{args:?}"), // variant 10
            Self::UpdateLocation(args) => format!("{args:?}"), // variant 11
            Self::SuspendLocation(args) => format!("{args:?}"), // variant 12
            Self::ResumeLocation(args) => format!("{args:?}"), // variant 13
            Self::DeleteLocation(args) => format!("{args:?}"), // variant 14

            Self::CreateExchange(args) => format!("{args:?}"), // variant 15
            Self::UpdateExchange(args) => format!("{args:?}"), // variant 16
            Self::SuspendExchange(args) => format!("{args:?}"), // variant 17
            Self::ResumeExchange(args) => format!("{args:?}"), // variant 18
            Self::DeleteExchange(args) => format!("{args:?}"), // variant 19

            Self::CreateDevice(args) => format!("{args:?}"), // variant 20
            Self::ActivateDevice() => "".to_string(),        // variant 21
            Self::RejectDevice() => "".to_string(),          // variant 22
            Self::UpdateDevice(args) => format!("{args:?}"), // variant 23
            Self::SuspendDevice() => "".to_string(),         // variant 24
            Self::ResumeDevice() => "".to_string(),          // variant 25
            Self::DeleteDevice(args) => format!("{args:?}"), // variant 26
            Self::CloseAccountDevice() => "".to_string(),    // variant 27

            Self::CreateLink(args) => format!("{args:?}"), // variant 28
            Self::ActivateLink() => "".to_string(),        // variant 29
            Self::RejectLink() => "".to_string(),          // variant 30
            Self::UpdateLink(args) => format!("{args:?}"), // variant 31
            Self::SuspendLink() => "".to_string(),         // variant 32
            Self::ResumeLink() => "".to_string(),          // variant 33
            Self::DeleteLink(args) => format!("{args:?}"), // variant 34
            Self::CloseAccountLink() => "".to_string(),    // variant 35

            Self::CreateIbrlUser(args) => format!("{args:?}"), // variant 36
            Self::ActivateUser() => "".to_string(),            // variant 37
            Self::RejectUser() => "".to_string(),              // variant 38
            Self::UpdateUser(args) => format!("{args:?}"),     // variant 39
            Self::SuspendUser() => "".to_string(),             // variant 40
            Self::ResumeUser() => "".to_string(),              // variant 41
            Self::DeleteUser(args) => format!("{args:?}"),     // variant 42
            Self::CloseAccountUser() => "".to_string(),        // variant 43

            Self::RequestBanUser(args) => format!("{args:?}"), // variant 44
            Self::BanUser() => "".to_string(),                 // variant 45

            Self::CreateMulticastGroup(args) => format!("{args:?}"), // variant 46
            Self::ActivateMulticastGroup() => "".to_string(),        // variant 47
            Self::RejectMulticastGroup() => "".to_string(),          // variant 48
            Self::SuspendMulticastGroup(args) => format!("{args:?}"), // variant 49
            Self::ReactivateMulticastGroup(args) => format!("{args:?}"), // variant 50
            Self::DeleteMulticastGroup(args) => format!("{args:?}"), // variant 51
            Self::UpdateMulticastGroup(args) => format!("{args:?}"), // variant 52
            Self::DeactivateMulticastGroup() => "".to_string(),      // variant 53
            Self::UpdateMulticastGroupRoles(args) => format!("{args:?}"), // variant 54
            Self::AddMulticastGroupPubAllowlist(args) => format!("{args:?}"), // variant 55
            Self::RemoveMulticastGroupPubAllowlist(args) => format!("{args:?}"), // variant 56
            Self::AddMulticastGroupSubAllowlist(args) => format!("{args:?}"), // variant 57
            Self::RemoveMulticastGroupSubAllowlist(args) => format!("{args:?}"), // variant 58
            Self::CreateSubscribeUser(args) => format!("{args:?}"),  // variant 59

            Self::CreateContributor(args) => format!("{args:?}"), // variant 60
            Self::UpdateContributor(args) => format!("{args:?}"), // variant 61
            Self::SuspendContributor(args) => format!("{args:?}"), // variant 62
            Self::ResumeContributor(args) => format!("{args:?}"), // variant 63
            Self::DeleteContributor(args) => format!("{args:?}"), // variant 64

            Self::SetDeviceExchange(args) => format!("{args:?}"), // variant 65
            Self::AcceptLink(args) => format!("{args:?}"),        // variant 66
            Self::SetAccessPass(args) => format!("{args:?}"),     // variant 67
            Self::SetAirdrop(args) => format!("{args:?}"),        // variant 68
            Self::CloseAccessPass(args) => format!("{args:?}"),   // variant 69
            Self::CheckStatusAccessPass(args) => format!("{args:?}"), // variant 70
            Self::CheckUserAccessPass(args) => format!("{args:?}"), // variant 71

            Self::ActivateDeviceInterface() => "".to_string(), // variant 72
            Self::CreateDeviceInterface(args) => format!("{args:?}"), // variant 73
            Self::DeleteDeviceInterface(args) => format!("{args:?}"), // variant 74
            Self::RemoveDeviceInterface() => "".to_string(),   // variant 75
            Self::UpdateDeviceInterface(args) => format!("{args:?}"), // variant 76
            Self::UnlinkDeviceInterface() => "".to_string(),   // variant 77
            Self::RejectDeviceInterface() => "".to_string(),   // variant 78

            Self::SetMinVersion(args) => format!("{args:?}"), // variant 79
            Self::AllocateResource(args) => format!("{args:?}"), // variant 80
            Self::CreateResource(args) => format!("{args:?}"), // variant 81
            Self::DeallocateResource(args) => format!("{args:?}"), // variant 82
            Self::SetDeviceHealth(args) => format!("{args:?}"), // variant 83
            Self::SetLinkHealth(args) => format!("{args:?}"), // variant 84
            Self::CloseResource(args) => format!("{args:?}"), // variant 85

            Self::AddQaAllowlist(args) => format!("{args:?}"), // variant 86
            Self::RemoveQaAllowlist(args) => format!("{args:?}"), // variant 87

            Self::CreateTenant(args) => format!("{args:?}"), // variant 88
            Self::UpdateTenant(args) => format!("{args:?}"), // variant 89
            Self::DeleteTenant(args) => format!("{args:?}"), // variant 90
            Self::TenantAddAdministrator(args) => format!("{args:?}"), // variant 91
            Self::TenantRemoveAdministrator(args) => format!("{args:?}"), // variant 92
            Self::UpdatePaymentStatus(args) => format!("{args:?}"), // variant 93
            Self::SetFeatureFlags(args) => format!("{args:?}"), // variant 94

            Self::Deprecated95() => String::new(),
            Self::Deprecated96() => String::new(),

            Self::CreatePermission(args) => format!("{args:?}"), // variant 97
            Self::UpdatePermission(args) => format!("{args:?}"), // variant 98
            Self::SuspendPermission(args) => format!("{args:?}"), // variant 99
            Self::ResumePermission(args) => format!("{args:?}"), // variant 100
            Self::DeletePermission(args) => format!("{args:?}"), // variant 101

            Self::Deprecated102() => String::new(),
            Self::Deprecated103() => String::new(),

            Self::CreateIndex(args) => format!("{args:?}"), // variant 104
            Self::DeleteIndex(args) => format!("{args:?}"), // variant 105
            Self::SetUserBGPStatus(args) => format!("{args:?}"), // variant 106

            Self::CreateTopology(args) => format!("{args:?}"), // variant 107
            Self::DeleteTopology(args) => format!("{args:?}"), // variant 108
            Self::ClearTopology(args) => format!("{args:?}"),  // variant 109
            Self::AssignTopologyNodeSegments(args) => format!("{args:?}"), // variant 110
            Self::Deprecated111() => String::new(),            // variant 111

            Self::CreateFeed(args) => format!("{args:?}"), // variant 112
            Self::WriteBondMirror(args) => format!("{args:?}"), // variant 119
            Self::HaltFeed(args) => format!("{args:?}"),   // variant 120
            Self::ResumeFeed(args) => format!("{args:?}"), // variant 121
            Self::RetireFeed(args) => format!("{args:?}"), // variant 122
            Self::FinalizeFeedRetirement(args) => format!("{args:?}"), // variant 123
            Self::ActivateFeed(args) => format!("{args:?}"), // variant 124
            Self::UpdateFeed(args) => format!("{args:?}"), // variant 113
            Self::DeleteFeed(args) => format!("{args:?}"), // variant 114
            Self::SetAccessPassFeeds(args) => format!("{args:?}"), // variant 115
            Self::SetAccessPassFlags(args) => format!("{args:?}"), // variant 116
            Self::SubscribeFeed(args) => format!("{args:?}"), // variant 117
            Self::UnsubscribeFeed(args) => format!("{args:?}"), // variant 118

            Self::ClosePrepaidAccessPass(args) => format!("{args:?}"), // variant 125
            Self::CloseSolanaValidatorAccessPass(args) => format!("{args:?}"), // variant 126
            Self::CloseSolanaRPCAccessPass(args) => format!("{args:?}"), // variant 127
            Self::CloseOthersAccessPass(args) => format!("{args:?}"),  // variant 128
            Self::CloseEdgeSeatAccessPass(args) => format!("{args:?}"), // variant 129

            Self::DeletePrepaidUser(args) => format!("{args:?}"), // variant 130
            Self::DeleteSolanaValidatorUser(args) => format!("{args:?}"), // variant 131
            Self::DeleteSolanaRPCUser(args) => format!("{args:?}"), // variant 132
            Self::DeleteOthersUser(args) => format!("{args:?}"),  // variant 133
            Self::DeleteEdgeSeatUser(args) => format!("{args:?}"), // variant 134
            Self::SetAccessPassCounts(args) => format!("{args:?}"), // variant 135
            Self::AddAccessPassFeed(args) => format!("{args:?}"), // variant 136
            Self::RemoveAccessPassFeed(args) => format!("{args:?}"), // variant 137
            Self::SetAccessPassFeedCaps(args) => format!("{args:?}"), // variant 138
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        processors::exchange::setdevice::SetDeviceOption,
        resource::{IdOrIp, ResourceType},
        state::{
            device::{DeviceHealth, DeviceType},
            interface::{LoopbackType, RoutingMode},
            link::{LinkHealth, LinkLinkType},
            permission::permission_flags,
            user::{BGPStatus, UserCYOA, UserType},
        },
    };
    use solana_program::pubkey::Pubkey;
    use std::net::Ipv4Addr;

    use super::*;

    fn test_instruction(instruction: DoubleZeroInstruction, expected_name: &str) {
        let unpacked = DoubleZeroInstruction::unpack(&instruction.pack()).unwrap();
        assert_eq!(instruction, unpacked, "Instruction mismatch");
        assert_eq!(
            expected_name,
            unpacked.get_name(),
            "Instruction name mismatch"
        );
    }

    #[test]
    fn test_doublezero_instruction() {
        test_instruction(DoubleZeroInstruction::Migrate(MigrateArgs {}), "Migrate");
        test_instruction(DoubleZeroInstruction::InitGlobalState(), "InitGlobalState");
        test_instruction(
            DoubleZeroInstruction::SetGlobalConfig(SetGlobalConfigArgs {
                local_asn: 100,
                remote_asn: 200,
                device_tunnel_block: "1.2.3.4/1".parse().unwrap(),
                user_tunnel_block: "1.2.3.4/1".parse().unwrap(),
                multicastgroup_block: "1.2.3.4/1".parse().unwrap(),
                multicast_publisher_block: "148.51.120.0/21".parse().unwrap(),
                next_bgp_community: None,
            }),
            "SetGlobalConfig",
        );
        test_instruction(
            DoubleZeroInstruction::CreateLocation(LocationCreateArgs {
                lat: 1.0,
                lng: 2.0,
                loc_id: 123,
                code: "test".to_string(),
                name: "test".to_string(),
                country: "US".to_string(),
            }),
            "CreateLocation",
        );
        test_instruction(
            DoubleZeroInstruction::UpdateLocation(LocationUpdateArgs {
                lat: Some(1.0),
                lng: Some(2.0),
                loc_id: Some(123),
                code: Some("test".to_string()),
                name: Some("test".to_string()),
                country: Some("US".to_string()),
            }),
            "UpdateLocation",
        );
        test_instruction(
            DoubleZeroInstruction::SuspendLocation(LocationSuspendArgs {}),
            "SuspendLocation",
        );
        test_instruction(
            DoubleZeroInstruction::ResumeLocation(LocationResumeArgs {}),
            "ResumeLocation",
        );
        test_instruction(
            DoubleZeroInstruction::DeleteLocation(LocationDeleteArgs {}),
            "DeleteLocation",
        );
        test_instruction(
            DoubleZeroInstruction::CreateExchange(ExchangeCreateArgs {
                code: "test".to_string(),
                name: "test".to_string(),
                lat: 1.0,
                lng: 2.0,
                reserved: 0,
            }),
            "CreateExchange",
        );
        test_instruction(
            DoubleZeroInstruction::UpdateExchange(ExchangeUpdateArgs {
                lat: Some(1.0),
                lng: Some(2.0),
                bgp_community: Some(123),
                code: Some("test".to_string()),
                name: Some("test".to_string()),
            }),
            "UpdateExchange",
        );
        test_instruction(
            DoubleZeroInstruction::SuspendExchange(ExchangeSuspendArgs {}),
            "SuspendExchange",
        );
        test_instruction(
            DoubleZeroInstruction::ResumeExchange(ExchangeResumeArgs {}),
            "ResumeExchange",
        );
        test_instruction(
            DoubleZeroInstruction::DeleteExchange(ExchangeDeleteArgs {}),
            "DeleteExchange",
        );
        test_instruction(
            DoubleZeroInstruction::CreateDevice(DeviceCreateArgs {
                code: "test".to_string(),
                public_ip: [1, 2, 3, 4].into(),
                device_type: DeviceType::Hybrid,
                dz_prefixes: "1.2.3.4/1".parse().unwrap(),
                metrics_publisher_pk: Pubkey::new_unique(),
                mgmt_vrf: "mgmt".to_string(),
                desired_status: None,
                resource_count: 0,
                agent_ip: std::net::Ipv4Addr::UNSPECIFIED,
            }),
            "CreateDevice",
        );
        test_instruction(DoubleZeroInstruction::ActivateDevice(), "ActivateDevice");
        test_instruction(
            DoubleZeroInstruction::UpdateDevice(DeviceUpdateArgs {
                code: Some("test".to_string()),
                public_ip: Some([1, 2, 3, 4].into()),
                contributor_pk: Some(Pubkey::new_unique()),
                device_type: Some(DeviceType::Hybrid),
                dz_prefixes: Some("1.2.3.4/1".parse().unwrap()),
                metrics_publisher_pk: Some(Pubkey::new_unique()),
                mgmt_vrf: Some("mgmt".to_string()),
                max_users: None,
                users_count: None,
                status: None,
                desired_status: None,
                reference_count: None,
                resource_count: 0,
                max_unicast_users: None,
                max_multicast_subscribers: None,
                unicast_users_count: None,
                max_multicast_publishers: None,
                multicast_subscribers_count: None,
                multicast_publishers_count: None,
                agent_ip: None,
            }),
            "UpdateDevice",
        );
        test_instruction(DoubleZeroInstruction::SuspendDevice(), "SuspendDevice");
        test_instruction(DoubleZeroInstruction::ResumeDevice(), "ResumeDevice");
        test_instruction(
            DoubleZeroInstruction::DeleteDevice(DeviceDeleteArgs::default()),
            "DeleteDevice",
        );
        test_instruction(
            DoubleZeroInstruction::CreateLink(LinkCreateArgs {
                code: "test".to_string(),
                link_type: LinkLinkType::WAN,
                bandwidth: 100,
                mtu: 1500,
                delay_ns: 10_000_000,
                jitter_ns: 1_000_000,
                side_a_iface_name: "eth0".to_string(),
                side_z_iface_name: Some("eth1".to_string()),
                desired_status: None,
                use_onchain_allocation: false,
            }),
            "CreateLink",
        );
        test_instruction(DoubleZeroInstruction::ActivateLink(), "ActivateLink");
        test_instruction(
            DoubleZeroInstruction::UpdateLink(LinkUpdateArgs {
                code: Some("test".to_string()),
                contributor_pk: Some(Pubkey::new_unique()),
                tunnel_type: Some(LinkLinkType::WAN),
                bandwidth: Some(100),
                mtu: Some(1500),
                delay_ns: Some(10000),
                jitter_ns: Some(100),
                delay_override_ns: Some(0),
                status: None,
                desired_status: None,
                tunnel_id: None,
                tunnel_net: None,
                use_onchain_allocation: false,
                link_topologies: None,
                unicast_drained: None,
            }),
            "UpdateLink",
        );
        test_instruction(DoubleZeroInstruction::SuspendLink(), "SuspendLink");
        test_instruction(DoubleZeroInstruction::ResumeLink(), "ResumeLink");
        test_instruction(
            DoubleZeroInstruction::DeleteLink(LinkDeleteArgs {
                use_onchain_deallocation: false,
            }),
            "DeleteLink",
        );
        test_instruction(
            DoubleZeroInstruction::CreateIbrlUser(UserCreateIbrlArgs {
                user_type: UserType::IBRL,
                cyoa_type: UserCYOA::GREOverDIA,
                client_ip: [1, 2, 3, 4].into(),
                tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
                dz_prefix_count: 0,
                ip_proof: None,
            }),
            "CreateIbrlUser",
        );
        test_instruction(DoubleZeroInstruction::ActivateUser(), "ActivateUser");
        test_instruction(
            DoubleZeroInstruction::UpdateUser(UserUpdateArgs {
                user_type: Some(UserType::IBRL),
                cyoa_type: Some(UserCYOA::GREOverDIA),
                dz_ip: Some([1, 2, 3, 4].into()),
                tunnel_id: Some(1),
                tunnel_net: Some("1.2.3.4/1".parse().unwrap()),
                validator_pubkey: Some(Pubkey::new_unique()),
                tenant_pk: Some(Pubkey::new_unique()),
                dz_prefix_count: 0,
                multicast_publisher_count: 0,
                tunnel_endpoint: None,
            }),
            "UpdateUser",
        );
        test_instruction(DoubleZeroInstruction::SuspendUser(), "SuspendUser");
        test_instruction(DoubleZeroInstruction::ResumeUser(), "ResumeUser");
        test_instruction(
            DoubleZeroInstruction::DeleteUser(UserDeleteArgs {
                dz_prefix_count: 0,
                multicast_publisher_count: 0,
            }),
            "DeleteUser",
        );
        test_instruction(
            DoubleZeroInstruction::CloseAccountDevice(),
            "CloseAccountDevice",
        );
        test_instruction(
            DoubleZeroInstruction::CloseAccountLink(),
            "CloseAccountLink",
        );
        test_instruction(
            DoubleZeroInstruction::CloseAccountUser(),
            "CloseAccountUser",
        );
        test_instruction(DoubleZeroInstruction::RejectDevice(), "RejectDevice");
        test_instruction(DoubleZeroInstruction::RejectLink(), "RejectLink");
        test_instruction(DoubleZeroInstruction::RejectUser(), "RejectUser");
        test_instruction(
            DoubleZeroInstruction::AddFoundationAllowlist(AddFoundationAllowlistArgs {
                pubkey: Pubkey::new_unique(),
            }),
            "AddFoundationAllowlist",
        );
        test_instruction(
            DoubleZeroInstruction::RemoveFoundationAllowlist(RemoveFoundationAllowlistArgs {
                pubkey: Pubkey::new_unique(),
            }),
            "RemoveFoundationAllowlist",
        );
        test_instruction(
            DoubleZeroInstruction::AddQaAllowlist(AddQaAllowlistArgs {
                pubkey: Pubkey::new_unique(),
            }),
            "AddQaAllowlist",
        );
        test_instruction(
            DoubleZeroInstruction::RemoveQaAllowlist(RemoveQaAllowlistArgs {
                pubkey: Pubkey::new_unique(),
            }),
            "RemoveQaAllowlist",
        );
        test_instruction(
            DoubleZeroInstruction::AddDeviceAllowlist(),
            "AddDeviceAllowlist",
        );
        test_instruction(
            DoubleZeroInstruction::RemoveDeviceAllowlist(),
            "RemoveDeviceAllowlist",
        );
        test_instruction(
            DoubleZeroInstruction::AddUserAllowlist(),
            "AddUserAllowlist",
        );
        test_instruction(
            DoubleZeroInstruction::RemoveUserAllowlist(),
            "RemoveUserAllowlist",
        );
        test_instruction(
            DoubleZeroInstruction::RequestBanUser(UserRequestBanArgs::default()),
            "RequestBanUser",
        );
        test_instruction(DoubleZeroInstruction::BanUser(), "BanUser");

        test_instruction(
            DoubleZeroInstruction::CreateMulticastGroup(MulticastGroupCreateArgs {
                max_bandwidth: 1000,
                code: "test".to_string(),
                owner: Pubkey::new_unique(),
                use_onchain_allocation: false,
                bond_ref: Pubkey::default(),
            }),
            "CreateMulticastGroup",
        );

        test_instruction(
            DoubleZeroInstruction::ActivateMulticastGroup(),
            "ActivateMulticastGroup",
        );

        test_instruction(
            DoubleZeroInstruction::RejectMulticastGroup(),
            "RejectMulticastGroup",
        );

        test_instruction(
            DoubleZeroInstruction::UpdateMulticastGroup(MulticastGroupUpdateArgs {
                multicast_ip: Some([1, 2, 3, 4].into()),
                max_bandwidth: Some(1000),
                code: Some("test".to_string()),
                publisher_count: None,
                subscriber_count: None,
                use_onchain_allocation: false,
                owner: None,
                private: None,
                max_publishers: None,
                max_subscribers: None,
                feed_count: None,
                expected_private_caps_hash: None,
                autosubscribe: Some(0x03),
                expected_code: None,
            }),
            "UpdateMulticastGroup",
        );

        test_instruction(
            DoubleZeroInstruction::SuspendMulticastGroup(MulticastGroupSuspendArgs {}),
            "SuspendMulticastGroup",
        );

        test_instruction(
            DoubleZeroInstruction::ReactivateMulticastGroup(MulticastGroupReactivateArgs {}),
            "ReactivateMulticastGroup",
        );

        test_instruction(
            DoubleZeroInstruction::DeleteMulticastGroup(MulticastGroupDeleteArgs {
                use_onchain_deallocation: false,
            }),
            "DeleteMulticastGroup",
        );

        test_instruction(
            DoubleZeroInstruction::DeactivateMulticastGroup(),
            "DeactivateMulticastGroup",
        );

        test_instruction(
            DoubleZeroInstruction::AddMulticastGroupPubAllowlist(
                AddMulticastGroupPubAllowlistArgs {
                    client_ip: [1, 2, 3, 4].into(),
                    user_payer: Pubkey::new_unique(),
                },
            ),
            "AddMulticastGroupPubAllowlist",
        );
        test_instruction(
            DoubleZeroInstruction::RemoveMulticastGroupPubAllowlist(
                RemoveMulticastGroupPubAllowlistArgs {
                    client_ip: [1, 2, 3, 4].into(),
                    user_payer: Pubkey::new_unique(),
                },
            ),
            "RemoveMulticastGroupPubAllowlist",
        );
        test_instruction(
            DoubleZeroInstruction::AddMulticastGroupSubAllowlist(
                AddMulticastGroupSubAllowlistArgs {
                    client_ip: [1, 2, 3, 4].into(),
                    user_payer: Pubkey::new_unique(),
                },
            ),
            "AddMulticastGroupSubAllowlist",
        );
        test_instruction(
            DoubleZeroInstruction::RemoveMulticastGroupSubAllowlist(
                RemoveMulticastGroupSubAllowlistArgs {
                    client_ip: [1, 2, 3, 4].into(),
                    user_payer: Pubkey::new_unique(),
                },
            ),
            "RemoveMulticastGroupSubAllowlist",
        );
        test_instruction(
            DoubleZeroInstruction::UpdateMulticastGroupRoles(UpdateMulticastGroupRolesArgs {
                client_ip: [1, 2, 3, 4].into(),
                publisher: false,
                subscriber: true,
                use_onchain_allocation: false,
                extra_group_count: 0,
            }),
            "UpdateMulticastGroupRoles",
        );
        test_instruction(
            DoubleZeroInstruction::CreateSubscribeUser(UserCreateSubscribeArgs {
                user_type: UserType::IBRL,
                cyoa_type: UserCYOA::GREOverDIA,
                client_ip: [1, 2, 3, 4].into(),
                publisher: false,
                subscriber: true,
                tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
                dz_prefix_count: 0,
                owner: Pubkey::default(),
                ip_proof: None,
                extra_group_count: 0,
            }),
            "CreateSubscribeUser",
        );
        test_instruction(
            DoubleZeroInstruction::CreateContributor(ContributorCreateArgs {
                code: "test".to_string(),
            }),
            "CreateContributor",
        );
        test_instruction(
            DoubleZeroInstruction::UpdateContributor(ContributorUpdateArgs {
                code: Some("test".to_string()),
                owner: Some(Pubkey::new_unique()),
                ops_manager_pk: Some(Pubkey::new_unique()),
            }),
            "UpdateContributor",
        );
        test_instruction(
            DoubleZeroInstruction::SuspendContributor(ContributorSuspendArgs {}),
            "SuspendContributor",
        );
        test_instruction(
            DoubleZeroInstruction::ResumeContributor(ContributorResumeArgs {}),
            "ResumeContributor",
        );
        test_instruction(
            DoubleZeroInstruction::DeleteContributor(ContributorDeleteArgs {}),
            "DeleteContributor",
        );
        test_instruction(
            DoubleZeroInstruction::AcceptLink(LinkAcceptArgs {
                side_z_iface_name: "AcceptLink".to_string(),
                use_onchain_allocation: false,
            }),
            "AcceptLink",
        );
        test_instruction(
            DoubleZeroInstruction::SetDeviceExchange(ExchangeSetDeviceArgs {
                index: 1,
                set: SetDeviceOption::Set,
            }),
            "SetDeviceExchange",
        );
        test_instruction(
            DoubleZeroInstruction::SetAccessPass(SetAccessPassArgs {
                accesspass_type: crate::state::accesspass::AccessPassType::SolanaValidator(
                    Pubkey::new_unique(),
                ),
                client_ip: [1, 2, 3, 4].into(),
                last_access_epoch: 123,
                allow_multiple_ip: false,
                max_unicast_users: 1,
                max_public_multicast_users: 1,
                private_group_users: 0,
            }),
            "SetAccessPass",
        );
        test_instruction(
            DoubleZeroInstruction::SetAirdrop(SetAirdropArgs {
                contributor_airdrop_lamports: Some(1),
                user_airdrop_lamports: Some(2),
            }),
            "SetAirdrop",
        );
        test_instruction(
            DoubleZeroInstruction::CloseAccessPass(CloseAccessPassArgs {}),
            "CloseAccessPass",
        );
        test_instruction(
            DoubleZeroInstruction::ClosePrepaidAccessPass(CloseAccessPassArgs {}),
            "ClosePrepaidAccessPass",
        );
        test_instruction(
            DoubleZeroInstruction::CloseSolanaValidatorAccessPass(CloseAccessPassArgs {}),
            "CloseSolanaValidatorAccessPass",
        );
        test_instruction(
            DoubleZeroInstruction::CloseSolanaRPCAccessPass(CloseAccessPassArgs {}),
            "CloseSolanaRPCAccessPass",
        );
        test_instruction(
            DoubleZeroInstruction::CloseOthersAccessPass(CloseAccessPassArgs {}),
            "CloseOthersAccessPass",
        );
        test_instruction(
            DoubleZeroInstruction::CloseEdgeSeatAccessPass(CloseAccessPassArgs {}),
            "CloseEdgeSeatAccessPass",
        );
        test_instruction(
            DoubleZeroInstruction::DeletePrepaidUser(UserDeleteArgs {
                dz_prefix_count: 0,
                multicast_publisher_count: 0,
            }),
            "DeletePrepaidUser",
        );
        test_instruction(
            DoubleZeroInstruction::DeleteSolanaValidatorUser(UserDeleteArgs {
                dz_prefix_count: 0,
                multicast_publisher_count: 0,
            }),
            "DeleteSolanaValidatorUser",
        );
        test_instruction(
            DoubleZeroInstruction::DeleteSolanaRPCUser(UserDeleteArgs {
                dz_prefix_count: 0,
                multicast_publisher_count: 0,
            }),
            "DeleteSolanaRPCUser",
        );
        test_instruction(
            DoubleZeroInstruction::DeleteOthersUser(UserDeleteArgs {
                dz_prefix_count: 0,
                multicast_publisher_count: 0,
            }),
            "DeleteOthersUser",
        );
        test_instruction(
            DoubleZeroInstruction::DeleteEdgeSeatUser(UserDeleteArgs {
                dz_prefix_count: 0,
                multicast_publisher_count: 0,
            }),
            "DeleteEdgeSeatUser",
        );
        test_instruction(
            DoubleZeroInstruction::SetAccessPassCounts(SetAccessPassCountsArgs {
                expected_connection_count: 3,
                expected_unicast_user_count: 1,
                expected_public_multicast_user_count: 1,
                unicast_user_count: 2,
                public_multicast_user_count: 1,
                private_multicast_user_count: 0,
            }),
            "SetAccessPassCounts",
        );
        test_instruction(
            DoubleZeroInstruction::AddAccessPassFeed(AddAccessPassFeedArgs {
                client_ip: [1, 2, 3, 4].into(),
                user_payer: Pubkey::new_unique(),
                seat: crate::processors::accesspass::set_feeds::FeedSeatConfig {
                    max_users: 2,
                    max_future_users: 3,
                    anniversary_day: 15,
                    window_end: 1_900_000_000,
                    terminates_at: 1_900_000_000,
                },
            }),
            "AddAccessPassFeed",
        );
        test_instruction(
            DoubleZeroInstruction::RemoveAccessPassFeed(RemoveAccessPassFeedArgs {
                client_ip: [1, 2, 3, 4].into(),
                user_payer: Pubkey::new_unique(),
                feed_key: Pubkey::new_unique(),
            }),
            "RemoveAccessPassFeed",
        );
        test_instruction(
            DoubleZeroInstruction::SetAccessPassFeedCaps(SetAccessPassFeedCapsArgs {
                client_ip: [1, 2, 3, 4].into(),
                user_payer: Pubkey::new_unique(),
                feed_key: Pubkey::new_unique(),
                max_users: 3,
                max_future_users: 5,
            }),
            "SetAccessPassFeedCaps",
        );
        test_instruction(
            DoubleZeroInstruction::CheckStatusAccessPass(CheckStatusAccessPassArgs {}),
            "CheckStatusAccessPass",
        );
        test_instruction(
            DoubleZeroInstruction::CheckUserAccessPass(CheckUserAccessPassArgs {}),
            "CheckUserAccessPass",
        );
        test_instruction(
            DoubleZeroInstruction::ActivateDeviceInterface(),
            "ActivateDeviceInterface",
        );
        test_instruction(
            DoubleZeroInstruction::CreateDeviceInterface(DeviceInterfaceCreateArgs {
                name: "name".to_string(),
                interface_dia: crate::state::interface::InterfaceDIA::None,
                interface_cyoa: crate::state::interface::InterfaceCYOA::None,
                bandwidth: 0,
                cir: 0,
                mtu: 1500,
                routing_mode: RoutingMode::Static,
                loopback_type: LoopbackType::None,
                ip_net: None,
                vlan_id: 0,
                user_tunnel_endpoint: false,
                use_onchain_allocation: false,
                topology_count: 0,
            }),
            "CreateDeviceInterface",
        );
        test_instruction(
            DoubleZeroInstruction::DeleteDeviceInterface(DeviceInterfaceDeleteArgs {
                name: "name".to_string(),
                use_onchain_deallocation: false,
            }),
            "DeleteDeviceInterface",
        );
        test_instruction(
            DoubleZeroInstruction::RemoveDeviceInterface(),
            "RemoveDeviceInterface",
        );
        test_instruction(
            DoubleZeroInstruction::UpdateDeviceInterface(DeviceInterfaceUpdateArgs {
                name: "name".to_string(),
                loopback_type: Some(LoopbackType::None),
                interface_dia: Some(crate::state::interface::InterfaceDIA::None),
                interface_cyoa: Some(crate::state::interface::InterfaceCYOA::None),
                bandwidth: Some(0),
                cir: Some(0),
                mtu: Some(1500),
                routing_mode: Some(RoutingMode::Static),
                vlan_id: Some(0),
                user_tunnel_endpoint: Some(false),
                ip_net: Some("10.0.0.0/3".parse().unwrap()),
                node_segment_idx: Some(1),
                status: None,
                topology_count: 0,
                update_topologies: false,
            }),
            "UpdateDeviceInterface",
        );
        test_instruction(
            DoubleZeroInstruction::UnlinkDeviceInterface(),
            "UnlinkDeviceInterface",
        );
        test_instruction(
            DoubleZeroInstruction::RejectDeviceInterface(),
            "RejectDeviceInterface",
        );
        test_instruction(
            DoubleZeroInstruction::SetMinVersion(SetVersionArgs {
                min_compatible_version: "1.0.0".parse().unwrap(),
            }),
            "SetMinVersion",
        );
        test_instruction(
            DoubleZeroInstruction::AllocateResource(ResourceAllocateArgs {
                resource_type: ResourceType::DeviceTunnelBlock,
                requested: None,
            }),
            "AllocateResource",
        );
        test_instruction(
            DoubleZeroInstruction::CreateResource(ResourceCreateArgs {
                resource_type: ResourceType::DeviceTunnelBlock,
            }),
            "CreateResource",
        );
        test_instruction(
            DoubleZeroInstruction::DeallocateResource(ResourceDeallocateArgs {
                resource_type: ResourceType::DeviceTunnelBlock,
                value: IdOrIp::Id(1),
            }),
            "DeallocateResource",
        );
        test_instruction(
            DoubleZeroInstruction::CloseResource(ResourceExtensionCloseAccountArgs {}),
            "CloseResource",
        );
        test_instruction(
            DoubleZeroInstruction::SetDeviceHealth(DeviceSetHealthArgs {
                health: DeviceHealth::Pending,
            }),
            "SetDeviceHealth",
        );
        test_instruction(
            DoubleZeroInstruction::SetLinkHealth(LinkSetHealthArgs {
                health: LinkHealth::Pending,
            }),
            "SetLinkHealth",
        );
        test_instruction(
            DoubleZeroInstruction::CreateTenant(TenantCreateArgs {
                code: "test".to_string(),
                administrator: Pubkey::new_unique(),
                token_account: None,
                metro_routing: true,
                route_liveness: false,
            }),
            "CreateTenant",
        );
        test_instruction(
            DoubleZeroInstruction::UpdateTenant(TenantUpdateArgs {
                vrf_id: Some(200),
                token_account: Some(Pubkey::new_unique()),
                metro_routing: Some(true),
                route_liveness: Some(false),
                billing: None,
                include_topologies: None,
                reference_count: None,
            }),
            "UpdateTenant",
        );
        test_instruction(
            DoubleZeroInstruction::UpdatePaymentStatus(UpdatePaymentStatusArgs {
                payment_status: 1,
                last_deduction_dz_epoch: None,
            }),
            "UpdatePaymentStatus",
        );
        test_instruction(
            DoubleZeroInstruction::SetFeatureFlags(SetFeatureFlagsArgs { feature_flags: 1 }),
            "SetFeatureFlags",
        );
        test_instruction(
            DoubleZeroInstruction::CreatePermission(PermissionCreateArgs {
                user_payer: Pubkey::new_unique(),
                permissions: permission_flags::USER_ADMIN | permission_flags::NETWORK_ADMIN,
            }),
            "CreatePermission",
        );
        test_instruction(
            DoubleZeroInstruction::UpdatePermission(PermissionUpdateArgs {
                add: permission_flags::FOUNDATION,
                remove: 0,
            }),
            "UpdatePermission",
        );
        test_instruction(
            DoubleZeroInstruction::SuspendPermission(PermissionSuspendArgs {}),
            "SuspendPermission",
        );
        test_instruction(
            DoubleZeroInstruction::ResumePermission(PermissionResumeArgs {}),
            "ResumePermission",
        );
        test_instruction(
            DoubleZeroInstruction::DeletePermission(PermissionDeleteArgs {}),
            "DeletePermission",
        );
        test_instruction(
            DoubleZeroInstruction::SetUserBGPStatus(SetUserBGPStatusArgs {
                bgp_status: BGPStatus::Up,
                bgp_rtt_ns: 0,
            }),
            "SetUserBGPStatus",
        );
        test_instruction(
            DoubleZeroInstruction::CreateTopology(TopologyCreateArgs {
                name: "unicast-default".to_string(),
                constraint: crate::state::topology::TopologyConstraint::IncludeAny,
            }),
            "CreateTopology",
        );
        test_instruction(
            DoubleZeroInstruction::DeleteTopology(TopologyDeleteArgs {
                name: "unicast-default".to_string(),
            }),
            "DeleteTopology",
        );
        test_instruction(
            DoubleZeroInstruction::ClearTopology(TopologyClearArgs {
                name: "unicast-default".to_string(),
            }),
            "ClearTopology",
        );
        test_instruction(
            DoubleZeroInstruction::AssignTopologyNodeSegments(AssignTopologyNodeSegmentsArgs {
                name: "unicast-default".to_string(),
            }),
            "AssignTopologyNodeSegments",
        );
        test_instruction(
            DoubleZeroInstruction::CreateFeed(FeedCreateArgs {
                code: "shreds".to_string(),
                name: "Shreds".to_string(),
                exchange: Pubkey::new_unique(),
                group_count: 1,
                ..Default::default()
            }),
            "CreateFeed",
        );
        test_instruction(
            DoubleZeroInstruction::UpdateFeed(FeedUpdateArgs {
                name: Some("Shreds".to_string()),
                added_group_count: 1,
                removed_group_count: 1,
                expected_groups_hash: [7; 32],
                feed_chain: None,
                expected_name: None,
            }),
            "UpdateFeed",
        );
        test_instruction(
            DoubleZeroInstruction::DeleteFeed(FeedDeleteArgs {}),
            "DeleteFeed",
        );
        test_instruction(
            DoubleZeroInstruction::SetAccessPassFeeds(SetAccessPassFeedsArgs {
                client_ip: Ipv4Addr::UNSPECIFIED,
                user_payer: Pubkey::new_unique(),
                feeds: vec![crate::processors::accesspass::set_feeds::FeedSeatConfig {
                    max_users: 4,
                    max_future_users: 8,
                    anniversary_day: 15,
                    window_end: 1_800_000_000,
                    terminates_at: 1_900_000_000,
                }],
            }),
            "SetAccessPassFeeds",
        );
        // Each field is tri-state, so cover a mixed payload, both-Some, and all-None.
        test_instruction(
            DoubleZeroInstruction::SetAccessPassFlags(SetAccessPassFlagsArgs {
                allow_multiple_ip: None,
                dzf_locked: Some(true),
            }),
            "SetAccessPassFlags",
        );
        test_instruction(
            DoubleZeroInstruction::SetAccessPassFlags(SetAccessPassFlagsArgs {
                allow_multiple_ip: Some(true),
                dzf_locked: Some(false),
            }),
            "SetAccessPassFlags",
        );
        test_instruction(
            DoubleZeroInstruction::SetAccessPassFlags(SetAccessPassFlagsArgs {
                allow_multiple_ip: None,
                dzf_locked: None,
            }),
            "SetAccessPassFlags",
        );
    }
}
