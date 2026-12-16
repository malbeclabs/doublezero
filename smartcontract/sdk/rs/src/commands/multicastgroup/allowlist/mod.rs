pub mod publisher;
pub mod subscriber;

use std::net::Ipv4Addr;

use doublezero_serviceability::{pda::get_accesspass_pda, state::accountdata::AccountData};
use eyre::WrapErr;
use solana_sdk::pubkey::Pubkey;

use crate::DoubleZeroClient;

/// Resolves which AccessPass PDA to use for allowlist operations.
///
/// Prefers the dynamic PDA (`0.0.0.0`, `user_payer`): a pass stored at the `UNSPECIFIED` PDA is
/// valid for any client IP by construction (see the lookup that the onchain user create
/// processors share in `create_core.rs`), so it takes precedence over an exact-IP pass
/// independent of `allow_multiple_ip`. Falls back to the static PDA (`client_ip`, `user_payer`)
/// when no dynamic pass exists — either to use an existing exact-IP pass or as the creation
/// target when neither pass exists.
///
/// This mirrors `ResolveAccessPassCommand::execute` so allowlist ops and reads resolve the same pass.
pub(crate) fn resolve_accesspass_pda(
    client: &dyn DoubleZeroClient,
    client_ip: &Ipv4Addr,
    user_payer: &Pubkey,
) -> Pubkey {
    let program_id = client.get_program_id();

    let (dynamic_pda, _) = get_accesspass_pda(&program_id, &Ipv4Addr::UNSPECIFIED, user_payer);
    if let Ok(AccountData::AccessPass(_)) = client.get(dynamic_pda) {
        return dynamic_pda;
    }

    let (static_pda, _) = get_accesspass_pda(&program_id, client_ip, user_payer);
    static_pda
}

/// Resolves which AccessPass PDA a publisher removal acts on.
///
/// The program accepts either pass when a publisher joins a group. So the removal must act on a
/// pass that lists the group. The command reads the dynamic pass and the static pass, and keeps
/// each pass that lists the group. Then the command does one of these:
/// - When no pass lists the group, the command refuses. The program does not check the list, so
///   the removal would change nothing.
/// - When the caller names `access_pass`, the command uses it only if that pass lists the group.
/// - When one pass lists the group and the caller names no pass, the command uses that pass.
/// - When both passes list the group and the caller names no pass, the command refuses.
pub(crate) fn resolve_publisher_removal_pda(
    client: &dyn DoubleZeroClient,
    mgroup_pubkey: &Pubkey,
    client_ip: &Ipv4Addr,
    user_payer: &Pubkey,
    access_pass: Option<Pubkey>,
) -> eyre::Result<Pubkey> {
    let program_id = client.get_program_id();
    let mut candidates = [Ipv4Addr::UNSPECIFIED, *client_ip]
        .iter()
        .map(|address| get_accesspass_pda(&program_id, address, user_payer).0)
        .collect::<Vec<_>>();
    candidates.dedup();

    // `get_multiple_accounts` returns `None` for a missing account and an error for a failed read.
    // So the command stops on a failed read, and it never skips a pass that lists the group.
    let accounts = client.get_multiple_accounts(candidates.clone())?;
    let mut passes_with_group = Vec::new();
    for (pda, account) in candidates.into_iter().zip(accounts) {
        let Some(account) = account.filter(|account| account.owner == program_id) else {
            continue;
        };
        if let AccountData::AccessPass(pass) = AccountData::try_from(&account.data[..])
            .wrap_err_with(|| format!("decoding the AccessPass at {pda}"))?
        {
            if pass.mgroup_pub_allowlist.contains(mgroup_pubkey) {
                passes_with_group.push(pda);
            }
        }
    }

    match (passes_with_group.as_slice(), access_pass) {
        ([], _) => eyre::bail!(
            "no access pass of {user_payer} at {client_ip} lists multicast group {mgroup_pubkey}"
        ),
        (_, Some(requested_access_pass)) if passes_with_group.contains(&requested_access_pass) => {
            Ok(requested_access_pass)
        }
        (_, Some(requested_access_pass)) => eyre::bail!(
            "access pass {requested_access_pass} is not one of {user_payer}'s passes \
             that list multicast group {mgroup_pubkey}"
        ),
        ([pass], None) => Ok(*pass),
        ([first, second], None) => eyre::bail!(
            "access passes {first} and {second} both list multicast group {mgroup_pubkey}, \
             so name one in access_pass"
        ),
        _ => unreachable!("a payer has at most two passes for a client address"),
    }
}

#[cfg(test)]
mod tests {
    use doublezero_serviceability::{
        pda::get_accesspass_pda,
        state::{
            accesspass::{AccessPass, AccessPassStatus, AccessPassType},
            accountdata::AccountData,
            accounttype::AccountType,
        },
    };
    use mockall::predicate;
    use solana_sdk::{account::Account, pubkey::Pubkey};
    use std::net::Ipv4Addr;

    use crate::{tests::utils::create_test_client, DoubleZeroClient};

    use super::{resolve_accesspass_pda, resolve_publisher_removal_pda};

    fn make_accesspass(
        client_ip: Ipv4Addr,
        user_payer: Pubkey,
        bump_seed: u8,
        flags: u8,
    ) -> AccessPass {
        AccessPass {
            account_type: AccountType::AccessPass,
            owner: Pubkey::new_unique(),
            bump_seed,
            accesspass_type: AccessPassType::Prepaid,
            client_ip,
            user_payer,
            last_access_epoch: u64::MAX,
            connection_count: 0,
            status: AccessPassStatus::Requested,
            mgroup_pub_allowlist: vec![],
            mgroup_sub_allowlist: vec![],
            flags,
            tenant_allowlist: vec![],
            unicast_user_count: 0,
            max_unicast_users: 1,
            public_multicast_user_count: 0,
            max_public_multicast_users: 1,
        }
    }

    fn pass_listing(
        client_ip: Ipv4Addr,
        user_payer: Pubkey,
        bump_seed: u8,
        mgroup: Option<Pubkey>,
    ) -> AccessPass {
        let mut pass = make_accesspass(client_ip, user_payer, bump_seed, 0);
        pass.mgroup_pub_allowlist = mgroup.into_iter().collect();
        pass
    }

    #[test]
    fn test_resolve_accesspass_pda_prefers_dynamic() {
        let mut client = create_test_client();
        let program_id = client.get_program_id();
        let client_ip: Ipv4Addr = [192, 168, 1, 1].into();
        let user_payer = Pubkey::new_unique();
        let (dynamic_pda, bump) =
            get_accesspass_pda(&program_id, &Ipv4Addr::UNSPECIFIED, &user_payer);

        // flags=0 (no allow_multiple_ip): a pass at the UNSPECIFIED PDA still takes precedence,
        // and the exact-IP PDA is never queried.
        let ap = make_accesspass(Ipv4Addr::UNSPECIFIED, user_payer, bump, 0);
        client
            .expect_get()
            .with(predicate::eq(dynamic_pda))
            .times(1)
            .returning(move |_| Ok(AccountData::AccessPass(ap.clone())));

        let result = resolve_accesspass_pda(&client, &client_ip, &user_payer);
        assert_eq!(result, dynamic_pda);
    }

    #[test]
    fn test_resolve_accesspass_pda_falls_back_to_static_when_dynamic_absent() {
        let mut client = create_test_client();
        let program_id = client.get_program_id();
        let client_ip: Ipv4Addr = [192, 168, 1, 1].into();
        let user_payer = Pubkey::new_unique();
        let (static_pda, bump) = get_accesspass_pda(&program_id, &client_ip, &user_payer);
        let (dynamic_pda, _) = get_accesspass_pda(&program_id, &Ipv4Addr::UNSPECIFIED, &user_payer);

        let ap = make_accesspass(client_ip, user_payer, bump, 0);
        client
            .expect_get()
            .with(predicate::eq(dynamic_pda))
            .returning(|_| Err(eyre::eyre!("not found")));
        client
            .expect_get()
            .with(predicate::eq(static_pda))
            .returning(move |_| Ok(AccountData::AccessPass(ap.clone())));

        let result = resolve_accesspass_pda(&client, &client_ip, &user_payer);
        assert_eq!(result, static_pda);
    }

    #[test]
    fn test_resolve_accesspass_pda_returns_static_when_neither_found() {
        let mut client = create_test_client();
        let program_id = client.get_program_id();
        let client_ip: Ipv4Addr = [192, 168, 1, 1].into();
        let user_payer = Pubkey::new_unique();
        let (static_pda, _) = get_accesspass_pda(&program_id, &client_ip, &user_payer);

        client
            .expect_get()
            .returning(|_| Err(eyre::eyre!("not found")));

        let result = resolve_accesspass_pda(&client, &client_ip, &user_payer);
        assert_eq!(result, static_pda);
    }

    fn pass_account(program_id: Pubkey, pass: &AccessPass) -> Account {
        Account {
            lamports: 1,
            data: borsh::to_vec(pass).unwrap(),
            owner: program_id,
            executable: false,
            rent_epoch: 0,
        }
    }

    struct RemovalPasses {
        client: crate::MockDoubleZeroClient,
        client_ip: Ipv4Addr,
        user_payer: Pubkey,
        mgroup: Pubkey,
        dynamic_pda: Pubkey,
        static_pda: Pubkey,
    }

    // The payer has a dynamic pass and a static pass. Each flag tells if that pass lists the group.
    fn removal_passes(dynamic_lists: bool, static_lists: bool) -> RemovalPasses {
        let mut client = create_test_client();
        let program_id = client.get_program_id();
        let client_ip: Ipv4Addr = [192, 168, 1, 1].into();
        let user_payer = Pubkey::new_unique();
        let mgroup = Pubkey::new_unique();
        let (dynamic_pda, dynamic_bump) =
            get_accesspass_pda(&program_id, &Ipv4Addr::UNSPECIFIED, &user_payer);
        let (static_pda, static_bump) = get_accesspass_pda(&program_id, &client_ip, &user_payer);
        let dynamic = pass_account(
            program_id,
            &pass_listing(
                Ipv4Addr::UNSPECIFIED,
                user_payer,
                dynamic_bump,
                dynamic_lists.then_some(mgroup),
            ),
        );
        let exact = pass_account(
            program_id,
            &pass_listing(
                client_ip,
                user_payer,
                static_bump,
                static_lists.then_some(mgroup),
            ),
        );
        client
            .expect_get_multiple_accounts()
            .with(predicate::eq(vec![dynamic_pda, static_pda]))
            .returning(move |_| Ok(vec![Some(dynamic.clone()), Some(exact.clone())]));
        RemovalPasses {
            client,
            client_ip,
            user_payer,
            mgroup,
            dynamic_pda,
            static_pda,
        }
    }

    fn resolve(passes: &RemovalPasses, access_pass: Option<Pubkey>) -> eyre::Result<Pubkey> {
        resolve_publisher_removal_pda(
            &passes.client,
            &passes.mgroup,
            &passes.client_ip,
            &passes.user_payer,
            access_pass,
        )
    }

    #[test]
    fn test_resolve_publisher_removal_pda_picks_the_pass_that_lists_the_group() {
        // Only the exact-IP pass lists the group, so the dynamic pass must not win.
        let passes = removal_passes(false, true);
        assert_eq!(resolve(&passes, None).unwrap(), passes.static_pda);
        assert_eq!(
            resolve(&passes, Some(passes.static_pda)).unwrap(),
            passes.static_pda
        );
    }

    #[test]
    fn test_resolve_publisher_removal_pda_needs_a_choice_when_both_passes_list_the_group() {
        let passes = removal_passes(true, true);
        assert_eq!(
            resolve(&passes, None).unwrap_err().to_string(),
            format!(
                "access passes {} and {} both list multicast group {}, so name one in access_pass",
                passes.dynamic_pda, passes.static_pda, passes.mgroup
            )
        );
        assert_eq!(
            resolve(&passes, Some(passes.static_pda)).unwrap(),
            passes.static_pda
        );
    }

    #[test]
    fn test_resolve_publisher_removal_pda_refuses_a_named_pass_that_does_not_list_the_group() {
        let passes = removal_passes(false, true);
        let stranger = Pubkey::new_unique();
        for requested_access_pass in [passes.dynamic_pda, stranger] {
            assert_eq!(
                resolve(&passes, Some(requested_access_pass))
                    .unwrap_err()
                    .to_string(),
                format!(
                    "access pass {requested_access_pass} is not one of {}'s passes that list \
                     multicast group {}",
                    passes.user_payer, passes.mgroup
                )
            );
        }
    }

    #[test]
    fn test_resolve_publisher_removal_pda_refuses_when_neither_pass_lists_the_group() {
        let passes = removal_passes(false, false);
        assert_eq!(
            resolve(&passes, None).unwrap_err().to_string(),
            format!(
                "no access pass of {} at {} lists multicast group {}",
                passes.user_payer, passes.client_ip, passes.mgroup
            )
        );
    }

    #[test]
    fn test_resolve_publisher_removal_pda_propagates_a_failed_read() {
        let mut client = create_test_client();
        client
            .expect_get_multiple_accounts()
            .returning(|_| Err(eyre::eyre!("error sending request for url (http://ledger)")));

        let error = resolve_publisher_removal_pda(
            &client,
            &Pubkey::new_unique(),
            &[192, 168, 1, 1].into(),
            &Pubkey::new_unique(),
            None,
        )
        .unwrap_err();
        assert_eq!(
            error.to_string(),
            "error sending request for url (http://ledger)"
        );
    }
}
