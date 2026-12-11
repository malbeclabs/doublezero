use crate::{
    error::DoubleZeroError,
    instructions::*,
    processors::{
        accesspass::{
            add_feed::process_add_access_pass_feed, check_status::process_check_status_access_pass,
            close::process_close_access_pass, remove_feed::process_remove_access_pass_feed,
            set::process_set_access_pass, set_counts::process_set_access_pass_counts,
            set_feed_caps::process_set_access_pass_feed_caps,
            set_feeds::process_set_access_pass_feeds, set_flags::process_set_access_pass_flags,
        },
        allowlist::{
            foundation::{
                add::process_add_foundation_allowlist_globalconfig,
                remove::process_remove_foundation_allowlist_globalconfig,
            },
            qa::{
                add::process_add_qa_allowlist_globalconfig,
                remove::process_remove_qa_allowlist_globalconfig,
            },
        },
        bond_mirror::write::process_write_bond_mirror,
        contributor::{
            create::process_create_contributor, delete::process_delete_contributor,
            resume::process_resume_contributor, suspend::process_suspend_contributor,
            update::process_update_contributor,
        },
        device::{
            create::process_create_device,
            delete::process_delete_device,
            interface::{
                create::process_create_device_interface, delete::process_delete_device_interface,
                update::process_update_device_interface,
            },
            sethealth::process_set_health_device,
            update::process_update_device,
        },
        exchange::{
            create::process_create_exchange, delete::process_delete_exchange,
            resume::process_resume_exchange, setdevice::process_setdevice_exchange,
            suspend::process_suspend_exchange, update::process_update_exchange,
        },
        feed::{
            activate::process_activate_feed, create::process_create_feed,
            delete::process_delete_feed, finalize_retirement::process_finalize_feed_retirement,
            halt::process_halt_feed, resume::process_resume_feed, retire::process_retire_feed,
            update::process_update_feed,
        },
        globalconfig::set::process_set_globalconfig,
        globalstate::{
            initialize::initialize_global_state, setairdrop::process_set_airdrop,
            setauthority::process_set_authority, setfeatureflags::process_set_feature_flags,
            setversion::process_set_version,
        },
        index::{create::process_create_index, delete::process_delete_index},
        link::{
            accept::process_accept_link, create::process_create_link, delete::process_delete_link,
            sethealth::process_set_health_link, update::process_update_link,
        },
        location::{
            create::process_create_location, delete::process_delete_location,
            resume::process_resume_location, suspend::process_suspend_location,
            update::process_update_location,
        },
        migrate::process_migrate,
        multicastgroup::{
            allowlist::{
                publisher::{
                    add::process_add_multicastgroup_pub_allowlist,
                    remove::process_remove_multicast_pub_allowlist,
                },
                subscriber::{
                    add::process_add_multicastgroup_sub_allowlist,
                    remove::process_remove_multicast_sub_allowlist,
                },
            },
            create::process_create_multicastgroup,
            delete::process_delete_multicastgroup,
            reactivate::process_reactivate_multicastgroup,
            subscribe::process_update_multicastgroup_roles,
            subscribe_feed::process_subscribe_feed,
            suspend::process_suspend_multicastgroup,
            unsubscribe_feed::process_unsubscribe_feed,
            update::process_update_multicastgroup,
        },
        permission::{
            create::process_create_permission, delete::process_delete_permission,
            resume::process_resume_permission, suspend::process_suspend_permission,
            update::process_update_permission,
        },
        resource::{
            allocate::process_allocate_resource,
            closeaccount::process_closeaccount_resource_extension, create::process_create_resource,
            deallocate::process_deallocate_resource,
        },
        tenant::{
            add_administrator::process_add_administrator_tenant, create::process_create_tenant,
            delete::process_delete_tenant,
            remove_administrator::process_remove_administrator_tenant,
            update::process_update_tenant, update_payment_status::process_update_payment_status,
        },
        topology::{
            assign_node_segments::process_assign_topology_node_segments,
            clear::process_topology_clear, create::process_topology_create,
            delete::process_topology_delete,
        },
        user::{
            check_access_pass::process_check_access_pass_user, create::process_create_ibrl_user,
            create_subscribe::process_create_subscribe_user, delete::process_delete_user,
            requestban::process_request_ban_user, set_bgp_status::process_set_bgp_status_user,
            update::process_update_user,
        },
    },
    state::accesspass::AccessPassKind,
};

use solana_program::{
    account_info::AccountInfo, entrypoint::ProgramResult, msg, program_error::ProgramError,
    pubkey::Pubkey,
};

// Program entrypoint: `solana_program::entrypoint!` minus its default global allocator, which is
// fixed at 32 KiB and ignores the transaction's heap-frame request. `crate::heap` installs the
// program's own.
#[cfg(not(feature = "no-entrypoint"))]
mod program_entrypoint {
    /// # Safety
    ///
    /// Called only by the runtime, with `input` pointing at the serialized instruction.
    #[no_mangle]
    pub unsafe extern "C" fn entrypoint(input: *mut u8) -> u64 {
        let (program_id, accounts, instruction_data) =
            unsafe { solana_program::entrypoint::deserialize(input) };
        match super::process_instruction(program_id, &accounts, instruction_data) {
            Ok(()) => solana_program::entrypoint::SUCCESS,
            Err(error) => error.into(),
        }
    }

    solana_program::custom_panic_default!();
}

// Function to route instructions to the correct handler
pub fn process_instruction(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    data: &[u8],
) -> ProgramResult {
    let instruction = DoubleZeroInstruction::unpack(data)?;

    msg!("Instruction: {:?}", instruction);

    match instruction {
        DoubleZeroInstruction::Migrate(value) => process_migrate(program_id, accounts, &value)?,
        DoubleZeroInstruction::InitGlobalState() => initialize_global_state(program_id, accounts)?,
        DoubleZeroInstruction::SetAirdrop(value) => {
            process_set_airdrop(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::SetAuthority(value) => {
            process_set_authority(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::SetGlobalConfig(value) => {
            process_set_globalconfig(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::CreateLocation(value) => {
            process_create_location(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::CreateExchange(value) => {
            process_create_exchange(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::CreateDevice(value) => {
            process_create_device(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::UpdateDevice(value) => {
            process_update_device(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::CreateLink(value) => {
            process_create_link(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::CreateIbrlUser(value) => {
            process_create_ibrl_user(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::ActivateLink()
        | DoubleZeroInstruction::ActivateDevice()
        | DoubleZeroInstruction::ActivateMulticastGroup()
        | DoubleZeroInstruction::ActivateDeviceInterface()
        | DoubleZeroInstruction::RejectLink()
        | DoubleZeroInstruction::RejectDevice()
        | DoubleZeroInstruction::RejectMulticastGroup()
        | DoubleZeroInstruction::RejectDeviceInterface()
        | DoubleZeroInstruction::CloseAccountLink()
        | DoubleZeroInstruction::CloseAccountDevice()
        | DoubleZeroInstruction::DeactivateMulticastGroup()
        | DoubleZeroInstruction::RemoveDeviceInterface()
        | DoubleZeroInstruction::UnlinkDeviceInterface() => {
            return Err(DoubleZeroError::Deprecated.into());
        }
        DoubleZeroInstruction::ActivateUser()
        | DoubleZeroInstruction::RejectUser()
        | DoubleZeroInstruction::CloseAccountUser()
        | DoubleZeroInstruction::BanUser() => {
            return Err(DoubleZeroError::Deprecated.into());
        }
        DoubleZeroInstruction::DeleteUser(value) => {
            process_delete_user(program_id, accounts, &value, None)?
        }
        DoubleZeroInstruction::DeletePrepaidUser(value) => {
            process_delete_user(program_id, accounts, &value, Some(AccessPassKind::Prepaid))?
        }
        DoubleZeroInstruction::DeleteSolanaValidatorUser(value) => process_delete_user(
            program_id,
            accounts,
            &value,
            Some(AccessPassKind::SolanaValidator),
        )?,
        DoubleZeroInstruction::DeleteSolanaRPCUser(value) => process_delete_user(
            program_id,
            accounts,
            &value,
            Some(AccessPassKind::SolanaRPC),
        )?,
        DoubleZeroInstruction::DeleteOthersUser(value) => {
            process_delete_user(program_id, accounts, &value, Some(AccessPassKind::Others))?
        }
        DoubleZeroInstruction::DeleteEdgeSeatUser(value) => {
            process_delete_user(program_id, accounts, &value, Some(AccessPassKind::EdgeSeat))?
        }
        DoubleZeroInstruction::DeleteDevice(value) => {
            process_delete_device(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::DeleteLink(value) => {
            process_delete_link(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::DeleteExchange(value) => {
            process_delete_exchange(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::DeleteLocation(value) => {
            process_delete_location(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::UpdateLocation(value) => {
            process_update_location(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::UpdateExchange(value) => {
            process_update_exchange(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::UpdateLink(value) => {
            process_update_link(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::UpdateUser(value) => {
            process_update_user(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::SuspendLocation(value) => {
            process_suspend_location(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::SuspendExchange(value) => {
            process_suspend_exchange(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::SuspendDevice() => return Err(DoubleZeroError::Deprecated.into()),
        DoubleZeroInstruction::SuspendLink() => return Err(DoubleZeroError::Deprecated.into()),
        DoubleZeroInstruction::SuspendUser() => {
            return Err(DoubleZeroError::Deprecated.into());
        }
        DoubleZeroInstruction::ResumeLocation(value) => {
            process_resume_location(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::ResumeExchange(value) => {
            process_resume_exchange(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::ResumeDevice() => return Err(DoubleZeroError::Deprecated.into()),
        DoubleZeroInstruction::ResumeLink() => return Err(DoubleZeroError::Deprecated.into()),
        DoubleZeroInstruction::ResumeUser() => {
            return Err(DoubleZeroError::Deprecated.into());
        }
        DoubleZeroInstruction::AddFoundationAllowlist(value) => {
            process_add_foundation_allowlist_globalconfig(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::RemoveFoundationAllowlist(value) => {
            process_remove_foundation_allowlist_globalconfig(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::AddDeviceAllowlist() => {
            return Err(DoubleZeroError::Deprecated.into());
        }
        DoubleZeroInstruction::RemoveDeviceAllowlist() => {
            return Err(DoubleZeroError::Deprecated.into());
        }
        DoubleZeroInstruction::AddUserAllowlist() => {
            return Err(DoubleZeroError::Deprecated.into());
        }
        DoubleZeroInstruction::RemoveUserAllowlist() => {
            return Err(DoubleZeroError::Deprecated.into());
        }
        DoubleZeroInstruction::RequestBanUser(value) => {
            process_request_ban_user(program_id, accounts, &value)?
        }

        DoubleZeroInstruction::CreateMulticastGroup(value) => {
            process_create_multicastgroup(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::DeleteMulticastGroup(value) => {
            process_delete_multicastgroup(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::SuspendMulticastGroup(value) => {
            process_suspend_multicastgroup(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::ReactivateMulticastGroup(value) => {
            process_reactivate_multicastgroup(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::UpdateMulticastGroup(value) => {
            process_update_multicastgroup(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::AddMulticastGroupPubAllowlist(value) => {
            process_add_multicastgroup_pub_allowlist(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::RemoveMulticastGroupPubAllowlist(value) => {
            process_remove_multicast_pub_allowlist(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::AddMulticastGroupSubAllowlist(value) => {
            process_add_multicastgroup_sub_allowlist(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::RemoveMulticastGroupSubAllowlist(value) => {
            process_remove_multicast_sub_allowlist(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::UpdateMulticastGroupRoles(value) => {
            process_update_multicastgroup_roles(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::CreateSubscribeUser(value) => {
            process_create_subscribe_user(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::CreateContributor(value) => {
            process_create_contributor(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::UpdateContributor(value) => {
            process_update_contributor(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::SuspendContributor(value) => {
            process_suspend_contributor(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::ResumeContributor(value) => {
            process_resume_contributor(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::DeleteContributor(value) => {
            process_delete_contributor(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::SetDeviceExchange(value) => {
            process_setdevice_exchange(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::AcceptLink(value) => {
            process_accept_link(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::SetAccessPass(value) => {
            process_set_access_pass(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::CloseAccessPass(value) => {
            process_close_access_pass(program_id, accounts, &value, None)?
        }
        DoubleZeroInstruction::ClosePrepaidAccessPass(value) => {
            process_close_access_pass(program_id, accounts, &value, Some(AccessPassKind::Prepaid))?
        }
        DoubleZeroInstruction::CloseSolanaValidatorAccessPass(value) => process_close_access_pass(
            program_id,
            accounts,
            &value,
            Some(AccessPassKind::SolanaValidator),
        )?,
        DoubleZeroInstruction::CloseSolanaRPCAccessPass(value) => process_close_access_pass(
            program_id,
            accounts,
            &value,
            Some(AccessPassKind::SolanaRPC),
        )?,
        DoubleZeroInstruction::CloseOthersAccessPass(value) => {
            process_close_access_pass(program_id, accounts, &value, Some(AccessPassKind::Others))?
        }
        DoubleZeroInstruction::CloseEdgeSeatAccessPass(value) => {
            process_close_access_pass(program_id, accounts, &value, Some(AccessPassKind::EdgeSeat))?
        }
        DoubleZeroInstruction::CheckStatusAccessPass(value) => {
            process_check_status_access_pass(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::CheckUserAccessPass(value) => {
            process_check_access_pass_user(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::CreateDeviceInterface(value) => {
            process_create_device_interface(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::DeleteDeviceInterface(value) => {
            process_delete_device_interface(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::UpdateDeviceInterface(value) => {
            process_update_device_interface(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::SetMinVersion(value) => {
            process_set_version(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::AllocateResource(value) => {
            process_allocate_resource(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::CreateResource(value) => {
            process_create_resource(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::DeallocateResource(value) => {
            process_deallocate_resource(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::CloseResource(value) => {
            process_closeaccount_resource_extension(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::SetDeviceHealth(value) => {
            process_set_health_device(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::SetLinkHealth(value) => {
            process_set_health_link(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::AddQaAllowlist(value) => {
            process_add_qa_allowlist_globalconfig(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::RemoveQaAllowlist(value) => {
            process_remove_qa_allowlist_globalconfig(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::CreateTenant(value) => {
            process_create_tenant(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::UpdateTenant(value) => {
            process_update_tenant(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::DeleteTenant(value) => {
            process_delete_tenant(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::TenantAddAdministrator(value) => {
            process_add_administrator_tenant(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::TenantRemoveAdministrator(value) => {
            process_remove_administrator_tenant(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::UpdatePaymentStatus(value) => {
            process_update_payment_status(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::SetFeatureFlags(value) => {
            process_set_feature_flags(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::Deprecated95()
        | DoubleZeroInstruction::Deprecated96()
        | DoubleZeroInstruction::Deprecated102()
        | DoubleZeroInstruction::Deprecated103() => {
            return Err(ProgramError::InvalidInstructionData);
        }
        DoubleZeroInstruction::CreatePermission(value) => {
            process_create_permission(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::UpdatePermission(value) => {
            process_update_permission(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::SuspendPermission(value) => {
            process_suspend_permission(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::ResumePermission(value) => {
            process_resume_permission(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::DeletePermission(value) => {
            process_delete_permission(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::CreateIndex(value) => {
            process_create_index(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::DeleteIndex(value) => {
            process_delete_index(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::SetUserBGPStatus(value) => {
            process_set_bgp_status_user(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::CreateTopology(value) => {
            process_topology_create(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::DeleteTopology(value) => {
            process_topology_delete(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::ClearTopology(value) => {
            process_topology_clear(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::AssignTopologyNodeSegments(value) => {
            process_assign_topology_node_segments(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::Deprecated111() => (),
        DoubleZeroInstruction::CreateFeed(value) => {
            process_create_feed(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::WriteBondMirror(value) => {
            process_write_bond_mirror(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::HaltFeed(value) => process_halt_feed(program_id, accounts, &value)?,
        DoubleZeroInstruction::RetireFeed(value) => {
            process_retire_feed(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::FinalizeFeedRetirement(value) => {
            process_finalize_feed_retirement(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::ResumeFeed(value) => {
            process_resume_feed(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::ActivateFeed(value) => {
            process_activate_feed(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::UpdateFeed(value) => {
            process_update_feed(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::DeleteFeed(value) => {
            process_delete_feed(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::SetAccessPassFeeds(value) => {
            process_set_access_pass_feeds(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::SetAccessPassFlags(value) => {
            process_set_access_pass_flags(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::SetAccessPassCounts(value) => {
            process_set_access_pass_counts(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::AddAccessPassFeed(value) => {
            process_add_access_pass_feed(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::RemoveAccessPassFeed(value) => {
            process_remove_access_pass_feed(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::SetAccessPassFeedCaps(value) => {
            process_set_access_pass_feed_caps(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::SubscribeFeed(value) => {
            process_subscribe_feed(program_id, accounts, &value)?
        }
        DoubleZeroInstruction::UnsubscribeFeed(value) => {
            process_unsubscribe_feed(program_id, accounts, &value)?
        }
    };
    Ok(())
}
