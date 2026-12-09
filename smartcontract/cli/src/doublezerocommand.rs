use doublezero_config::Environment;
use doublezero_sdk::{
    commands::{
        accesspass::{
            add_feed::AddAccessPassFeedCommand,
            close::CloseAccessPassCommand,
            get::{resolve_user_accesspass, GetAccessPassCommand, ResolveAccessPassCommand},
            list::ListAccessPassCommand,
            remove_feed::RemoveAccessPassFeedCommand,
            set::SetAccessPassCommand,
            set_counts::SetAccessPassCountsCommand,
            set_feed_caps::SetAccessPassFeedCapsCommand,
            set_feeds::SetAccessPassFeedsCommand,
            set_flags::SetAccessPassFlagsCommand,
        },
        allowlist::{
            foundation::{
                add::AddFoundationAllowlistCommand, list::ListFoundationAllowlistCommand,
                remove::RemoveFoundationAllowlistCommand,
            },
            qa::{
                add::AddQaAllowlistCommand, list::ListQaAllowlistCommand,
                remove::RemoveQaAllowlistCommand,
            },
        },
        contributor::{
            create::CreateContributorCommand, delete::DeleteContributorCommand,
            get::GetContributorCommand, list::ListContributorCommand,
            resume::ResumeContributorCommand, suspend::SuspendContributorCommand,
            update::UpdateContributorCommand,
        },
        device::{
            create::CreateDeviceCommand,
            delete::DeleteDeviceCommand,
            get::GetDeviceCommand,
            interface::{
                create::CreateDeviceInterfaceCommand, delete::DeleteDeviceInterfaceCommand,
                update::UpdateDeviceInterfaceCommand,
            },
            list::ListDeviceCommand,
            sethealth::SetDeviceHealthCommand,
            update::UpdateDeviceCommand,
        },
        exchange::{
            create::CreateExchangeCommand, delete::DeleteExchangeCommand, get::GetExchangeCommand,
            list::ListExchangeCommand, setdevice::SetDeviceExchangeCommand,
            update::UpdateExchangeCommand,
        },
        feed::{
            activate::ActivateFeedCommand, create::CreateFeedCommand, delete::DeleteFeedCommand,
            finalize_retirement::FinalizeFeedRetirementCommand, get::GetFeedCommand,
            halt::HaltFeedCommand, list::ListFeedCommand, resume::ResumeFeedCommand,
            retire::RetireFeedCommand, update::UpdateFeedCommand,
        },
        globalconfig::set::SetGlobalConfigCommand,
        globalstate::{
            init::InitGlobalStateCommand, setairdrop::SetAirdropCommand,
            setauthority::SetAuthorityCommand, setfeatureflags::SetFeatureFlagsCommand,
            setversion::SetVersionCommand,
        },
        index::create::CreateIndexCommand,
        link::{
            accept::AcceptLinkCommand, create::CreateLinkCommand, delete::DeleteLinkCommand,
            get::GetLinkCommand, latency::LatencyLinkCommand, list::ListLinkCommand,
            sethealth::SetLinkHealthCommand, update::UpdateLinkCommand,
        },
        location::{
            create::CreateLocationCommand, delete::DeleteLocationCommand, get::GetLocationCommand,
            list::ListLocationCommand, update::UpdateLocationCommand,
        },
        migrate::MigrateCommand,
        multicastgroup::{
            allowlist::{
                publisher::{
                    add::AddMulticastGroupPubAllowlistCommand,
                    remove::RemoveMulticastGroupPubAllowlistCommand,
                },
                subscriber::{
                    add::AddMulticastGroupSubAllowlistCommand,
                    remove::RemoveMulticastGroupSubAllowlistCommand,
                },
            },
            create::CreateMulticastGroupCommand,
            delete::DeleteMulticastGroupCommand,
            get::GetMulticastGroupCommand,
            list::ListMulticastGroupCommand,
            subscribe::UpdateMulticastGroupRolesCommand,
            subscribe_feed::SubscribeFeedCommand,
            unsubscribe_feed::UnsubscribeFeedCommand,
            update::UpdateMulticastGroupCommand,
        },
        permission::{
            create::CreatePermissionCommand, delete::DeletePermissionCommand,
            get::GetPermissionCommand, list::ListPermissionCommand,
            resume::ResumePermissionCommand, suspend::SuspendPermissionCommand,
            update::UpdatePermissionCommand,
        },
        programconfig::get::GetProgramConfigCommand,
        resource::{
            allocate::AllocateResourceCommand,
            closeaccount::{CloseResourceByPubkeyCommand, CloseResourceCommand},
            create::CreateResourceCommand,
            deallocate::DeallocateResourceCommand,
            get::GetResourceCommand,
        },
        tenant::{
            add_administrator::AddAdministratorTenantCommand, create::CreateTenantCommand,
            delete::DeleteTenantCommand, get::GetTenantCommand, list::ListTenantCommand,
            remove_administrator::RemoveAdministratorTenantCommand, update::UpdateTenantCommand,
            update_payment_status::UpdatePaymentStatusCommand,
        },
        topology::{
            assign_node_segments::AssignTopologyNodeSegmentsCommand,
            clear::ClearTopologyCommand,
            create::{CreateTopologyCommand, CreateTopologyResult},
            delete::DeleteTopologyCommand,
            list::ListTopologyCommand,
        },
        user::{
            create::CreateUserCommand, create_subscribe::CreateSubscribeUserCommand,
            delete::DeleteUserCommand, get::GetUserCommand, list::ListUserCommand,
            requestban::RequestBanUserCommand, update::UpdateUserCommand,
        },
    },
    telemetry::LinkLatencyStats,
    DZClient, DZTransaction, Device, DoubleZeroClient, Exchange, Feed, GetGlobalConfigCommand,
    GetGlobalStateCommand, GlobalConfig, GlobalState, Link, Location, MulticastGroup,
    ResourceExtensionOwned, TopologyInfo, User,
};
use doublezero_serviceability::state::{
    accesspass::AccessPass, accountdata::AccountData, contributor::Contributor,
    permission::Permission, programconfig::ProgramConfig, tenant::Tenant,
};
use mockall::automock;
use solana_client::rpc_config::RpcProgramAccountsConfig;
use solana_sdk::{account::Account, pubkey::Pubkey, signature::Signature};
use std::collections::HashMap;

#[automock]
pub trait CliCommand {
    fn check_requirements(&self, checks: u8) -> eyre::Result<()>;

    /// Whether a keypair source is available (CLI flag, env var, or piped stdin).
    ///
    /// Used by pre-flight checks to skip the default-path keypair file check
    /// when an alternative source is present. Default is `false`; the binary
    /// sets it at startup based on resolved inputs.
    fn has_keypair_source(&self) -> bool {
        false
    }

    fn get_program_config(
        &self,
        cmd: GetProgramConfigCommand,
    ) -> eyre::Result<(Pubkey, ProgramConfig)>;

    fn get_program_id(&self) -> Pubkey;
    fn get_environment(&self) -> Environment;
    fn get_payer(&self) -> Pubkey;
    fn get_balance(&self) -> eyre::Result<u64>;
    fn get_epoch(&self) -> eyre::Result<u64>;
    fn get_block_time(&self, slot: u64) -> eyre::Result<Option<i64>>;
    fn get_logs(&self, pubkey: &Pubkey) -> eyre::Result<Vec<String>>;
    fn get_account(&self, pubkey: Pubkey) -> eyre::Result<Account>;
    fn get_minimum_balance_for_rent_exemption(&self, data_len: usize) -> eyre::Result<u64>;
    fn get_multiple_accounts(&self, pubkeys: Vec<Pubkey>) -> eyre::Result<Vec<Option<Account>>>;
    fn transfer_sol(&self, to: Pubkey, lamports: u64) -> eyre::Result<Signature>;
    fn get_all(&self) -> eyre::Result<HashMap<Box<Pubkey>, Box<AccountData>>>;
    fn get_account_data(&self, pubkey: Pubkey) -> eyre::Result<AccountData>;
    fn get_transactions(&self, pubkey: Pubkey) -> eyre::Result<Vec<DZTransaction>>;
    fn get_program_accounts(
        &self,
        program_id: &Pubkey,
        config: RpcProgramAccountsConfig,
    ) -> eyre::Result<Vec<(Pubkey, Account)>>;

    fn init_globalstate(&self, cmd: InitGlobalStateCommand) -> eyre::Result<Signature>;
    fn migrate(&self, cmd: MigrateCommand) -> eyre::Result<Vec<Signature>>;
    fn get_globalstate(&self, cmd: GetGlobalStateCommand) -> eyre::Result<(Pubkey, GlobalState)>;
    fn get_globalconfig(&self, cmd: GetGlobalConfigCommand)
        -> eyre::Result<(Pubkey, GlobalConfig)>;
    fn set_airdrop(&self, cmd: SetAirdropCommand) -> eyre::Result<Signature>;
    fn set_authority(&self, cmd: SetAuthorityCommand) -> eyre::Result<Signature>;
    fn set_globalconfig(&self, cmd: SetGlobalConfigCommand) -> eyre::Result<Signature>;
    fn set_minversion(&self, cmd: SetVersionCommand) -> eyre::Result<Signature>;
    fn set_feature_flags(&self, cmd: SetFeatureFlagsCommand) -> eyre::Result<Signature>;

    fn create_location(&self, cmd: CreateLocationCommand) -> eyre::Result<(Signature, Pubkey)>;
    fn get_location(&self, cmd: GetLocationCommand) -> eyre::Result<(Pubkey, Location)>;
    fn list_location(&self, cmd: ListLocationCommand) -> eyre::Result<HashMap<Pubkey, Location>>;
    fn update_location(&self, cmd: UpdateLocationCommand) -> eyre::Result<Signature>;
    fn delete_location(&self, cmd: DeleteLocationCommand) -> eyre::Result<Signature>;

    fn create_exchange(&self, cmd: CreateExchangeCommand) -> eyre::Result<(Signature, Pubkey)>;
    fn get_exchange(&self, cmd: GetExchangeCommand) -> eyre::Result<(Pubkey, Exchange)>;
    fn list_exchange(&self, cmd: ListExchangeCommand) -> eyre::Result<HashMap<Pubkey, Exchange>>;
    fn update_exchange(&self, cmd: UpdateExchangeCommand) -> eyre::Result<Signature>;
    fn delete_exchange(&self, cmd: DeleteExchangeCommand) -> eyre::Result<Signature>;
    fn setdevice_exchange(&self, cmd: SetDeviceExchangeCommand) -> eyre::Result<Signature>;

    fn create_feed(&self, cmd: CreateFeedCommand) -> eyre::Result<(Signature, Pubkey)>;
    fn get_feed(&self, cmd: GetFeedCommand) -> eyre::Result<(Pubkey, Feed)>;
    fn list_feed(&self, cmd: ListFeedCommand) -> eyre::Result<HashMap<Pubkey, Feed>>;
    fn update_feed(&self, cmd: UpdateFeedCommand) -> eyre::Result<Signature>;
    fn delete_feed(&self, cmd: DeleteFeedCommand) -> eyre::Result<Signature>;
    fn activate_feed(&self, cmd: ActivateFeedCommand) -> eyre::Result<Signature>;
    fn halt_feed(&self, cmd: HaltFeedCommand) -> eyre::Result<Signature>;
    fn resume_feed(&self, cmd: ResumeFeedCommand) -> eyre::Result<Signature>;
    fn retire_feed(&self, cmd: RetireFeedCommand) -> eyre::Result<Signature>;
    fn finalize_feed_retirement(
        &self,
        cmd: FinalizeFeedRetirementCommand,
    ) -> eyre::Result<Signature>;

    fn create_contributor(
        &self,
        cmd: CreateContributorCommand,
    ) -> eyre::Result<(Signature, Pubkey)>;
    fn get_contributor(&self, cmd: GetContributorCommand) -> eyre::Result<(Pubkey, Contributor)>;
    fn suspend_contributor(&self, cmd: SuspendContributorCommand) -> eyre::Result<Signature>;
    fn resume_contributor(&self, cmd: ResumeContributorCommand) -> eyre::Result<Signature>;
    fn list_contributor(
        &self,
        cmd: ListContributorCommand,
    ) -> eyre::Result<HashMap<Pubkey, Contributor>>;
    fn update_contributor(&self, cmd: UpdateContributorCommand) -> eyre::Result<Signature>;
    fn delete_contributor(&self, cmd: DeleteContributorCommand) -> eyre::Result<Signature>;

    fn create_permission(&self, cmd: CreatePermissionCommand) -> eyre::Result<(Signature, Pubkey)>;
    fn get_permission(&self, cmd: GetPermissionCommand) -> eyre::Result<(Pubkey, Permission)>;
    fn list_permission(
        &self,
        cmd: ListPermissionCommand,
    ) -> eyre::Result<HashMap<Pubkey, Permission>>;
    fn update_permission(&self, cmd: UpdatePermissionCommand) -> eyre::Result<Signature>;
    fn suspend_permission(&self, cmd: SuspendPermissionCommand) -> eyre::Result<Signature>;
    fn resume_permission(&self, cmd: ResumePermissionCommand) -> eyre::Result<Signature>;
    fn delete_permission(&self, cmd: DeletePermissionCommand) -> eyre::Result<Signature>;
    fn create_tenant(&self, cmd: CreateTenantCommand) -> eyre::Result<(Signature, Pubkey)>;
    fn get_tenant(&self, cmd: GetTenantCommand) -> eyre::Result<(Pubkey, Tenant)>;
    fn list_tenant(&self, cmd: ListTenantCommand) -> eyre::Result<HashMap<Pubkey, Tenant>>;
    fn update_tenant(&self, cmd: UpdateTenantCommand) -> eyre::Result<Signature>;
    fn delete_tenant(&self, cmd: DeleteTenantCommand) -> eyre::Result<Signature>;
    fn add_administrator_tenant(
        &self,
        cmd: AddAdministratorTenantCommand,
    ) -> eyre::Result<Signature>;
    fn remove_administrator_tenant(
        &self,
        cmd: RemoveAdministratorTenantCommand,
    ) -> eyre::Result<Signature>;
    fn update_payment_status_tenant(
        &self,
        cmd: UpdatePaymentStatusCommand,
    ) -> eyre::Result<Signature>;

    fn create_device(&self, cmd: CreateDeviceCommand) -> eyre::Result<(Signature, Pubkey)>;
    fn get_device(&self, cmd: GetDeviceCommand) -> eyre::Result<(Pubkey, Device)>;
    fn list_device(&self, cmd: ListDeviceCommand) -> eyre::Result<HashMap<Pubkey, Device>>;
    fn update_device(&self, cmd: UpdateDeviceCommand) -> eyre::Result<Signature>;
    fn delete_device(&self, cmd: DeleteDeviceCommand) -> eyre::Result<Signature>;
    fn set_device_health(&self, cmd: SetDeviceHealthCommand) -> eyre::Result<Signature>;

    fn create_device_interface(
        &self,
        cmd: CreateDeviceInterfaceCommand,
    ) -> eyre::Result<(Signature, Pubkey)>;
    fn delete_device_interface(&self, cmd: DeleteDeviceInterfaceCommand)
        -> eyre::Result<Signature>;
    fn update_device_interface(&self, cmd: UpdateDeviceInterfaceCommand)
        -> eyre::Result<Signature>;

    fn create_link(&self, cmd: CreateLinkCommand) -> eyre::Result<(Signature, Pubkey)>;
    fn accept_link(&self, cmd: AcceptLinkCommand) -> eyre::Result<Signature>;
    fn get_link(&self, cmd: GetLinkCommand) -> eyre::Result<(Pubkey, Link)>;
    fn list_link(&self, cmd: ListLinkCommand) -> eyre::Result<HashMap<Pubkey, Link>>;
    fn update_link(&self, cmd: UpdateLinkCommand) -> eyre::Result<Signature>;
    fn delete_link(&self, cmd: DeleteLinkCommand) -> eyre::Result<Signature>;
    fn latency_link(&self, cmd: LatencyLinkCommand) -> eyre::Result<Vec<LinkLatencyStats>>;
    fn set_link_health(&self, cmd: SetLinkHealthCommand) -> eyre::Result<Signature>;

    fn create_user(&self, cmd: CreateUserCommand) -> eyre::Result<(Signature, Pubkey)>;
    fn create_subscribe_user(
        &self,
        cmd: CreateSubscribeUserCommand,
    ) -> eyre::Result<(Signature, Pubkey)>;
    fn create_subscribe_user_transaction_size(
        &self,
        cmd: CreateSubscribeUserCommand,
    ) -> eyre::Result<usize>;
    fn get_user(&self, cmd: GetUserCommand) -> eyre::Result<(Pubkey, User)>;
    fn list_user(&self, cmd: ListUserCommand) -> eyre::Result<HashMap<Pubkey, User>>;
    fn update_user(&self, cmd: UpdateUserCommand) -> eyre::Result<Signature>;
    fn delete_user(&self, cmd: DeleteUserCommand) -> eyre::Result<Signature>;
    fn request_ban_user(&self, cmd: RequestBanUserCommand) -> eyre::Result<Signature>;

    fn list_foundation_allowlist(
        &self,
        cmd: ListFoundationAllowlistCommand,
    ) -> eyre::Result<Vec<Pubkey>>;
    fn add_foundation_allowlist(
        &self,
        cmd: AddFoundationAllowlistCommand,
    ) -> eyre::Result<Signature>;
    fn remove_foundation_allowlist(
        &self,
        cmd: RemoveFoundationAllowlistCommand,
    ) -> eyre::Result<Signature>;
    fn list_qa_allowlist(&self, cmd: ListQaAllowlistCommand) -> eyre::Result<Vec<Pubkey>>;
    fn add_qa_allowlist(&self, cmd: AddQaAllowlistCommand) -> eyre::Result<Signature>;
    fn remove_qa_allowlist(&self, cmd: RemoveQaAllowlistCommand) -> eyre::Result<Signature>;
    fn create_multicastgroup(
        &self,
        cmd: CreateMulticastGroupCommand,
    ) -> eyre::Result<(Signature, Pubkey)>;
    fn create_index(&self, cmd: CreateIndexCommand) -> eyre::Result<(Signature, Pubkey)>;
    fn get_multicastgroup(
        &self,
        cmd: GetMulticastGroupCommand,
    ) -> eyre::Result<(Pubkey, MulticastGroup)>;
    fn list_multicastgroup(
        &self,
        cmd: ListMulticastGroupCommand,
    ) -> eyre::Result<HashMap<Pubkey, MulticastGroup>>;
    fn update_multicastgroup(&self, cmd: UpdateMulticastGroupCommand) -> eyre::Result<Signature>;
    fn delete_multicastgroup(&self, cmd: DeleteMulticastGroupCommand) -> eyre::Result<Signature>;
    fn update_multicastgroup_roles(
        &self,
        cmd: UpdateMulticastGroupRolesCommand,
    ) -> eyre::Result<Signature>;
    fn subscribe_feed(&self, cmd: SubscribeFeedCommand) -> eyre::Result<Signature>;
    fn unsubscribe_feed(&self, cmd: UnsubscribeFeedCommand) -> eyre::Result<Signature>;
    fn add_multicastgroup_pub_allowlist(
        &self,
        cmd: AddMulticastGroupPubAllowlistCommand,
    ) -> eyre::Result<Signature>;
    fn remove_multicastgroup_pub_allowlist(
        &self,
        cmd: RemoveMulticastGroupPubAllowlistCommand,
    ) -> eyre::Result<Signature>;
    fn add_multicastgroup_sub_allowlist(
        &self,
        cmd: AddMulticastGroupSubAllowlistCommand,
    ) -> eyre::Result<Signature>;
    fn remove_multicastgroup_sub_allowlist(
        &self,
        cmd: RemoveMulticastGroupSubAllowlistCommand,
    ) -> eyre::Result<Signature>;
    fn set_accesspass(&self, cmd: SetAccessPassCommand) -> eyre::Result<Signature>;
    fn set_accesspass_flags(&self, cmd: SetAccessPassFlagsCommand) -> eyre::Result<Signature>;
    fn set_accesspass_counts(&self, cmd: SetAccessPassCountsCommand) -> eyre::Result<Signature>;
    fn set_accesspass_feeds(&self, cmd: SetAccessPassFeedsCommand) -> eyre::Result<Signature>;
    fn add_accesspass_feed(&self, cmd: AddAccessPassFeedCommand) -> eyre::Result<Signature>;
    fn remove_accesspass_feed(&self, cmd: RemoveAccessPassFeedCommand) -> eyre::Result<Signature>;
    fn set_accesspass_feed_caps(
        &self,
        cmd: SetAccessPassFeedCapsCommand,
    ) -> eyre::Result<Signature>;
    fn resolve_accesspass(
        &self,
        cmd: ResolveAccessPassCommand,
    ) -> eyre::Result<Option<(Pubkey, AccessPass)>>;
    fn resolve_user_accesspass(
        &self,
        user_pk: Pubkey,
        user: &User,
        selected_accesspass_pk: Option<Pubkey>,
    ) -> eyre::Result<(Pubkey, AccessPass)>;
    fn get_accesspass(
        &self,
        cmd: GetAccessPassCommand,
    ) -> eyre::Result<Option<(Pubkey, AccessPass)>>;
    fn list_accesspass(
        &self,
        cmd: ListAccessPassCommand,
    ) -> eyre::Result<HashMap<Pubkey, AccessPass>>;
    fn close_accesspass(&self, cmd: CloseAccessPassCommand) -> eyre::Result<Signature>;

    fn allocate_resource(&self, cmd: AllocateResourceCommand) -> eyre::Result<Signature>;
    fn create_resource(&self, cmd: CreateResourceCommand) -> eyre::Result<Signature>;
    fn deallocate_resource(&self, cmd: DeallocateResourceCommand) -> eyre::Result<Signature>;
    fn get_resource(
        &self,
        cmd: GetResourceCommand,
    ) -> eyre::Result<(Pubkey, ResourceExtensionOwned)>;
    fn close_resource(&self, cmd: CloseResourceCommand) -> eyre::Result<Signature>;
    fn close_resource_by_pubkey(
        &self,
        cmd: CloseResourceByPubkeyCommand,
    ) -> eyre::Result<Signature>;

    fn create_topology(&self, cmd: CreateTopologyCommand) -> eyre::Result<CreateTopologyResult>;
    fn delete_topology(&self, cmd: DeleteTopologyCommand) -> eyre::Result<Signature>;
    fn clear_topology(&self, cmd: ClearTopologyCommand) -> eyre::Result<Vec<Signature>>;
    fn assign_topology_node_segments(
        &self,
        cmd: AssignTopologyNodeSegmentsCommand,
    ) -> eyre::Result<Vec<Signature>>;
    fn list_topology(
        &self,
        cmd: ListTopologyCommand,
    ) -> eyre::Result<HashMap<Pubkey, TopologyInfo>>;
}

pub struct CliCommandImpl<'a> {
    client: &'a DZClient,
    keypair_source: bool,
}

impl CliCommandImpl<'_> {
    pub fn new(client: &DZClient) -> CliCommandImpl<'_> {
        CliCommandImpl {
            client,
            keypair_source: false,
        }
    }

    pub fn with_keypair_source(mut self, has: bool) -> Self {
        self.keypair_source = has;
        self
    }
}

impl CliCommand for CliCommandImpl<'_> {
    fn check_requirements(&self, checks: u8) -> eyre::Result<()> {
        crate::requirements::check_requirements(self, None, checks)
    }

    fn has_keypair_source(&self) -> bool {
        self.keypair_source
    }

    fn get_program_config(
        &self,
        cmd: GetProgramConfigCommand,
    ) -> eyre::Result<(Pubkey, ProgramConfig)> {
        cmd.execute(self.client)
    }

    fn get_program_id(&self) -> Pubkey {
        *self.client.get_program_id()
    }
    fn get_environment(&self) -> Environment {
        self.client.get_environment()
    }
    fn get_payer(&self) -> Pubkey {
        self.client.get_payer()
    }
    fn get_balance(&self) -> eyre::Result<u64> {
        self.client.get_balance()
    }
    fn get_epoch(&self) -> eyre::Result<u64> {
        self.client.get_epoch()
    }
    fn get_block_time(&self, slot: u64) -> eyre::Result<Option<i64>> {
        self.client.get_block_time(slot)
    }
    fn get_logs(&self, pubkey: &Pubkey) -> eyre::Result<Vec<String>> {
        self.client.get_logs(pubkey)
    }
    fn get_account(&self, pubkey: Pubkey) -> eyre::Result<Account> {
        self.client.get_account(pubkey)
    }
    fn get_minimum_balance_for_rent_exemption(&self, data_len: usize) -> eyre::Result<u64> {
        self.client.get_minimum_balance_for_rent_exemption(data_len)
    }

    fn get_multiple_accounts(&self, pubkeys: Vec<Pubkey>) -> eyre::Result<Vec<Option<Account>>> {
        self.client.get_multiple_accounts(&pubkeys)
    }

    fn transfer_sol(&self, to: Pubkey, lamports: u64) -> eyre::Result<Signature> {
        self.client.transfer_sol(to, lamports)
    }
    fn get_all(&self) -> eyre::Result<HashMap<Box<Pubkey>, Box<AccountData>>> {
        self.client.get_all()
    }
    fn get_account_data(&self, pubkey: Pubkey) -> eyre::Result<AccountData> {
        self.client.get(pubkey)
    }
    fn get_transactions(&self, pubkey: Pubkey) -> eyre::Result<Vec<DZTransaction>> {
        self.client.get_transactions(pubkey)
    }
    fn get_program_accounts(
        &self,
        program_id: &Pubkey,
        config: RpcProgramAccountsConfig,
    ) -> eyre::Result<Vec<(Pubkey, Account)>> {
        self.client.get_program_accounts(program_id, config)
    }

    fn init_globalstate(&self, cmd: InitGlobalStateCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn migrate(&self, cmd: MigrateCommand) -> eyre::Result<Vec<Signature>> {
        cmd.execute(self.client)
    }
    fn get_globalstate(&self, cmd: GetGlobalStateCommand) -> eyre::Result<(Pubkey, GlobalState)> {
        cmd.execute(self.client)
    }
    fn get_globalconfig(
        &self,
        cmd: GetGlobalConfigCommand,
    ) -> eyre::Result<(Pubkey, GlobalConfig)> {
        cmd.execute(self.client)
    }
    fn set_airdrop(&self, cmd: SetAirdropCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn set_authority(&self, cmd: SetAuthorityCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn set_globalconfig(&self, cmd: SetGlobalConfigCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn set_minversion(&self, cmd: SetVersionCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn set_feature_flags(&self, cmd: SetFeatureFlagsCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }

    fn create_location(&self, cmd: CreateLocationCommand) -> eyre::Result<(Signature, Pubkey)> {
        cmd.execute(self.client)
    }
    fn get_location(&self, cmd: GetLocationCommand) -> eyre::Result<(Pubkey, Location)> {
        cmd.execute(self.client)
    }
    fn list_location(&self, cmd: ListLocationCommand) -> eyre::Result<HashMap<Pubkey, Location>> {
        cmd.execute(self.client)
    }
    fn update_location(&self, cmd: UpdateLocationCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn delete_location(&self, cmd: DeleteLocationCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn create_exchange(&self, cmd: CreateExchangeCommand) -> eyre::Result<(Signature, Pubkey)> {
        cmd.execute(self.client)
    }
    fn get_exchange(&self, cmd: GetExchangeCommand) -> eyre::Result<(Pubkey, Exchange)> {
        cmd.execute(self.client)
    }
    fn list_exchange(&self, cmd: ListExchangeCommand) -> eyre::Result<HashMap<Pubkey, Exchange>> {
        cmd.execute(self.client)
    }
    fn update_exchange(&self, cmd: UpdateExchangeCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn delete_exchange(&self, cmd: DeleteExchangeCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn setdevice_exchange(&self, cmd: SetDeviceExchangeCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn create_feed(&self, cmd: CreateFeedCommand) -> eyre::Result<(Signature, Pubkey)> {
        cmd.execute(self.client)
    }
    fn get_feed(&self, cmd: GetFeedCommand) -> eyre::Result<(Pubkey, Feed)> {
        cmd.execute(self.client)
    }
    fn list_feed(&self, cmd: ListFeedCommand) -> eyre::Result<HashMap<Pubkey, Feed>> {
        cmd.execute(self.client)
    }
    fn update_feed(&self, cmd: UpdateFeedCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn delete_feed(&self, cmd: DeleteFeedCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn activate_feed(&self, cmd: ActivateFeedCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn halt_feed(&self, cmd: HaltFeedCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn resume_feed(&self, cmd: ResumeFeedCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn retire_feed(&self, cmd: RetireFeedCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn finalize_feed_retirement(
        &self,
        cmd: FinalizeFeedRetirementCommand,
    ) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn create_contributor(
        &self,
        cmd: CreateContributorCommand,
    ) -> eyre::Result<(Signature, Pubkey)> {
        cmd.execute(self.client)
    }
    fn get_contributor(&self, cmd: GetContributorCommand) -> eyre::Result<(Pubkey, Contributor)> {
        cmd.execute(self.client)
    }
    fn suspend_contributor(&self, cmd: SuspendContributorCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn resume_contributor(&self, cmd: ResumeContributorCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn list_contributor(
        &self,
        cmd: ListContributorCommand,
    ) -> eyre::Result<HashMap<Pubkey, Contributor>> {
        cmd.execute(self.client)
    }
    fn update_contributor(&self, cmd: UpdateContributorCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn delete_contributor(&self, cmd: DeleteContributorCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }

    fn create_permission(&self, cmd: CreatePermissionCommand) -> eyre::Result<(Signature, Pubkey)> {
        cmd.execute(self.client)
    }
    fn get_permission(&self, cmd: GetPermissionCommand) -> eyre::Result<(Pubkey, Permission)> {
        cmd.execute(self.client)
    }
    fn list_permission(
        &self,
        cmd: ListPermissionCommand,
    ) -> eyre::Result<HashMap<Pubkey, Permission>> {
        cmd.execute(self.client)
    }
    fn update_permission(&self, cmd: UpdatePermissionCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn suspend_permission(&self, cmd: SuspendPermissionCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn resume_permission(&self, cmd: ResumePermissionCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn delete_permission(&self, cmd: DeletePermissionCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn create_tenant(&self, cmd: CreateTenantCommand) -> eyre::Result<(Signature, Pubkey)> {
        cmd.execute(self.client)
    }
    fn get_tenant(&self, cmd: GetTenantCommand) -> eyre::Result<(Pubkey, Tenant)> {
        cmd.execute(self.client)
    }
    fn list_tenant(&self, cmd: ListTenantCommand) -> eyre::Result<HashMap<Pubkey, Tenant>> {
        cmd.execute(self.client)
    }
    fn update_tenant(&self, cmd: UpdateTenantCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn delete_tenant(&self, cmd: DeleteTenantCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn add_administrator_tenant(
        &self,
        cmd: AddAdministratorTenantCommand,
    ) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn remove_administrator_tenant(
        &self,
        cmd: RemoveAdministratorTenantCommand,
    ) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn update_payment_status_tenant(
        &self,
        cmd: UpdatePaymentStatusCommand,
    ) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }

    fn create_device(&self, cmd: CreateDeviceCommand) -> eyre::Result<(Signature, Pubkey)> {
        cmd.execute(self.client)
    }
    fn get_device(&self, cmd: GetDeviceCommand) -> eyre::Result<(Pubkey, Device)> {
        cmd.execute(self.client)
    }
    fn list_device(&self, cmd: ListDeviceCommand) -> eyre::Result<HashMap<Pubkey, Device>> {
        cmd.execute(self.client)
    }
    fn update_device(&self, cmd: UpdateDeviceCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn delete_device(&self, cmd: DeleteDeviceCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn set_device_health(&self, cmd: SetDeviceHealthCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn create_device_interface(
        &self,
        cmd: CreateDeviceInterfaceCommand,
    ) -> eyre::Result<(Signature, Pubkey)> {
        cmd.execute(self.client)
    }
    fn delete_device_interface(
        &self,
        cmd: DeleteDeviceInterfaceCommand,
    ) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn update_device_interface(
        &self,
        cmd: UpdateDeviceInterfaceCommand,
    ) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn create_link(&self, cmd: CreateLinkCommand) -> eyre::Result<(Signature, Pubkey)> {
        cmd.execute(self.client)
    }
    fn accept_link(&self, cmd: AcceptLinkCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn get_link(&self, cmd: GetLinkCommand) -> eyre::Result<(Pubkey, Link)> {
        cmd.execute(self.client)
    }
    fn list_link(&self, cmd: ListLinkCommand) -> eyre::Result<HashMap<Pubkey, Link>> {
        cmd.execute(self.client)
    }
    fn update_link(&self, cmd: UpdateLinkCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn delete_link(&self, cmd: DeleteLinkCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn latency_link(&self, cmd: LatencyLinkCommand) -> eyre::Result<Vec<LinkLatencyStats>> {
        cmd.execute(self.client)
    }
    fn set_link_health(&self, cmd: SetLinkHealthCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn create_user(&self, cmd: CreateUserCommand) -> eyre::Result<(Signature, Pubkey)> {
        cmd.execute(self.client)
    }
    fn create_subscribe_user(
        &self,
        cmd: CreateSubscribeUserCommand,
    ) -> eyre::Result<(Signature, Pubkey)> {
        cmd.execute(self.client)
    }
    fn create_subscribe_user_transaction_size(
        &self,
        cmd: CreateSubscribeUserCommand,
    ) -> eyre::Result<usize> {
        cmd.transaction_size(self.client)
    }
    fn get_user(&self, cmd: GetUserCommand) -> eyre::Result<(Pubkey, User)> {
        cmd.execute(self.client)
    }
    fn list_user(&self, cmd: ListUserCommand) -> eyre::Result<HashMap<Pubkey, User>> {
        cmd.execute(self.client)
    }
    fn update_user(&self, cmd: UpdateUserCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn delete_user(&self, cmd: DeleteUserCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn request_ban_user(&self, cmd: RequestBanUserCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn list_foundation_allowlist(
        &self,
        cmd: ListFoundationAllowlistCommand,
    ) -> eyre::Result<Vec<Pubkey>> {
        cmd.execute(self.client)
    }
    fn add_foundation_allowlist(
        &self,
        cmd: AddFoundationAllowlistCommand,
    ) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn remove_foundation_allowlist(
        &self,
        cmd: RemoveFoundationAllowlistCommand,
    ) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn list_qa_allowlist(&self, cmd: ListQaAllowlistCommand) -> eyre::Result<Vec<Pubkey>> {
        cmd.execute(self.client)
    }
    fn add_qa_allowlist(&self, cmd: AddQaAllowlistCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn remove_qa_allowlist(&self, cmd: RemoveQaAllowlistCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn create_multicastgroup(
        &self,
        cmd: CreateMulticastGroupCommand,
    ) -> eyre::Result<(Signature, Pubkey)> {
        cmd.execute(self.client)
    }
    fn create_index(&self, cmd: CreateIndexCommand) -> eyre::Result<(Signature, Pubkey)> {
        cmd.execute(self.client)
    }
    fn get_multicastgroup(
        &self,
        cmd: GetMulticastGroupCommand,
    ) -> eyre::Result<(Pubkey, MulticastGroup)> {
        cmd.execute(self.client)
    }
    fn list_multicastgroup(
        &self,
        cmd: ListMulticastGroupCommand,
    ) -> eyre::Result<HashMap<Pubkey, MulticastGroup>> {
        cmd.execute(self.client)
    }
    fn update_multicastgroup(&self, cmd: UpdateMulticastGroupCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn delete_multicastgroup(&self, cmd: DeleteMulticastGroupCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn update_multicastgroup_roles(
        &self,
        cmd: UpdateMulticastGroupRolesCommand,
    ) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn subscribe_feed(&self, cmd: SubscribeFeedCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn unsubscribe_feed(&self, cmd: UnsubscribeFeedCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn add_multicastgroup_pub_allowlist(
        &self,
        cmd: AddMulticastGroupPubAllowlistCommand,
    ) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn remove_multicastgroup_pub_allowlist(
        &self,
        cmd: RemoveMulticastGroupPubAllowlistCommand,
    ) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn add_multicastgroup_sub_allowlist(
        &self,
        cmd: AddMulticastGroupSubAllowlistCommand,
    ) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn remove_multicastgroup_sub_allowlist(
        &self,
        cmd: RemoveMulticastGroupSubAllowlistCommand,
    ) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn set_accesspass(&self, cmd: SetAccessPassCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn set_accesspass_flags(&self, cmd: SetAccessPassFlagsCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn set_accesspass_counts(&self, cmd: SetAccessPassCountsCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn set_accesspass_feeds(&self, cmd: SetAccessPassFeedsCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn add_accesspass_feed(&self, cmd: AddAccessPassFeedCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn remove_accesspass_feed(&self, cmd: RemoveAccessPassFeedCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn set_accesspass_feed_caps(
        &self,
        cmd: SetAccessPassFeedCapsCommand,
    ) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn resolve_accesspass(
        &self,
        cmd: ResolveAccessPassCommand,
    ) -> eyre::Result<Option<(Pubkey, AccessPass)>> {
        cmd.execute(self.client)
    }
    fn resolve_user_accesspass(
        &self,
        user_pk: Pubkey,
        user: &User,
        selected_accesspass_pk: Option<Pubkey>,
    ) -> eyre::Result<(Pubkey, AccessPass)> {
        resolve_user_accesspass(self.client, user_pk, user, selected_accesspass_pk)
    }
    fn get_accesspass(
        &self,
        cmd: GetAccessPassCommand,
    ) -> eyre::Result<Option<(Pubkey, AccessPass)>> {
        cmd.execute(self.client)
    }
    fn list_accesspass(
        &self,
        cmd: ListAccessPassCommand,
    ) -> eyre::Result<HashMap<Pubkey, AccessPass>> {
        cmd.execute(self.client)
    }
    fn close_accesspass(&self, cmd: CloseAccessPassCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn allocate_resource(&self, cmd: AllocateResourceCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn create_resource(&self, cmd: CreateResourceCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn deallocate_resource(&self, cmd: DeallocateResourceCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn get_resource(
        &self,
        cmd: GetResourceCommand,
    ) -> eyre::Result<(Pubkey, ResourceExtensionOwned)> {
        cmd.execute(self.client)
    }
    fn close_resource(&self, cmd: CloseResourceCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn close_resource_by_pubkey(
        &self,
        cmd: CloseResourceByPubkeyCommand,
    ) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn create_topology(&self, cmd: CreateTopologyCommand) -> eyre::Result<CreateTopologyResult> {
        cmd.execute(self.client)
    }
    fn delete_topology(&self, cmd: DeleteTopologyCommand) -> eyre::Result<Signature> {
        cmd.execute(self.client)
    }
    fn clear_topology(&self, cmd: ClearTopologyCommand) -> eyre::Result<Vec<Signature>> {
        cmd.execute(self.client)
    }
    fn assign_topology_node_segments(
        &self,
        cmd: AssignTopologyNodeSegmentsCommand,
    ) -> eyre::Result<Vec<Signature>> {
        cmd.execute(self.client)
    }
    fn list_topology(
        &self,
        cmd: ListTopologyCommand,
    ) -> eyre::Result<HashMap<Pubkey, TopologyInfo>> {
        cmd.execute(self.client)
    }
}
