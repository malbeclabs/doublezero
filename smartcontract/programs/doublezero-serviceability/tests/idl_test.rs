//! Checks the Shank IDL in `idl/doublezero_serviceability.json` against the program.
//!
//! For each annotated instruction, the test packs a real `DoubleZeroInstruction` value and
//! encodes the same value from the IDL description alone. The bytes must be equal, so a client
//! built from the IDL sends what the program decodes. The account list of each instruction must
//! equal what the `doublezero-serviceability-instruction` builders send, and a transaction built
//! from the IDL alone must succeed against the program. The `AccessPass` account and every enum
//! in the IDL are checked against their Borsh layout, and the error codes are checked in
//! `error.rs`.
//!
//! Regenerate the IDL with `make generate-idl` from `smartcontract/`.

use doublezero_serviceability::{
    instructions::DoubleZeroInstruction,
    pda::{get_accesspass_pda, get_globalstate_pda, get_permission_pda},
    processors::{
        accesspass::{
            check_status::CheckStatusAccessPassArgs, close::CloseAccessPassArgs,
            set::SetAccessPassArgs, set_counts::SetAccessPassCountsArgs,
            set_flags::SetAccessPassFlagsArgs,
        },
        user::check_access_pass::CheckUserAccessPassArgs,
    },
    state::{
        accesspass::{AccessPass, AccessPassKind, AccessPassStatus, AccessPassType, FeedSeat},
        accounttype::AccountType,
    },
};
use doublezero_serviceability_instruction as dzi;
use serde_json::{json, Value};
use solana_program::{
    instruction::{AccountMeta, Instruction},
    pubkey::Pubkey,
};
use solana_program_test::*;
use solana_sdk::signature::Signer;
use std::{
    collections::{BTreeSet, HashMap},
    fmt::Debug,
    net::Ipv4Addr,
    str::FromStr,
};

mod test_helpers;
use test_helpers::*;

const IDL: &str = include_str!("../idl/doublezero_serviceability.json");

fn idl() -> Value {
    serde_json::from_str(IDL).expect("IDL is valid JSON")
}

fn find<'a>(list: &'a Value, name: &str) -> &'a Value {
    list.as_array()
        .unwrap()
        .iter()
        .find(|x| x["name"] == name)
        .unwrap_or_else(|| panic!("{name} is not in the IDL"))
}

/// Encodes `value` as Borsh, from the IDL type `ty` only.
fn encode(idl: &Value, ty: &Value, value: &Value, out: &mut Vec<u8>) {
    if let Some(prim) = ty.as_str() {
        match prim {
            "bool" => out.push(value.as_bool().unwrap() as u8),
            "u8" => out.push(value.as_u64().unwrap() as u8),
            "u16" => out.extend((value.as_u64().unwrap() as u16).to_le_bytes()),
            "u32" => out.extend((value.as_u64().unwrap() as u32).to_le_bytes()),
            "u64" => out.extend(value.as_u64().unwrap().to_le_bytes()),
            "i64" => out.extend(value.as_i64().unwrap().to_le_bytes()),
            "string" => {
                let s = value.as_str().unwrap();
                out.extend((s.len() as u32).to_le_bytes());
                out.extend(s.as_bytes());
            }
            "publicKey" => out.extend(
                Pubkey::from_str(value.as_str().unwrap())
                    .unwrap()
                    .to_bytes(),
            ),
            other => panic!("the test encoder does not know the IDL type {other}"),
        }
        return;
    }
    if let Some(inner) = ty.get("vec") {
        let items = value.as_array().unwrap();
        out.extend((items.len() as u32).to_le_bytes());
        items.iter().for_each(|v| encode(idl, inner, v, out));
    } else if let Some(inner) = ty.get("option") {
        if value.is_null() {
            out.push(0);
        } else {
            out.push(1);
            encode(idl, inner, value, out);
        }
    } else if let Some(array) = ty.get("array") {
        let items = value.as_array().unwrap();
        assert_eq!(items.len() as u64, array[1].as_u64().unwrap());
        items.iter().for_each(|v| encode(idl, &array[0], v, out));
    } else if let Some(name) = ty.get("defined").and_then(Value::as_str) {
        let def = &find(&idl["types"], name)["type"];
        encode_defined(idl, def, value, out);
    } else {
        panic!("the test encoder does not know the IDL type {ty}");
    }
}

/// Encodes a struct (a JSON object keyed by IDL field name) or an enum (`{"Variant": [fields]}`).
fn encode_defined(idl: &Value, def: &Value, value: &Value, out: &mut Vec<u8>) {
    match def["kind"].as_str().unwrap() {
        "struct" => {
            for field in def["fields"].as_array().unwrap() {
                let name = field["name"].as_str().unwrap();
                let v = value
                    .get(name)
                    .unwrap_or_else(|| panic!("the test value has no field {name}"));
                encode(idl, &field["type"], v, out);
            }
        }
        "enum" => {
            let (variant, fields) = match value {
                Value::String(s) => (s.as_str(), &Value::Array(vec![])),
                Value::Object(o) if o.len() == 1 => {
                    let (k, v) = o.iter().next().unwrap();
                    (k.as_str(), v)
                }
                _ => panic!("an enum test value is a name or a one-key object"),
            };
            let variants = def["variants"].as_array().unwrap();
            let index = variants
                .iter()
                .position(|v| v["name"] == variant)
                .unwrap_or_else(|| panic!("the IDL enum has no variant {variant}"));
            out.push(index as u8);
            let empty = vec![];
            let types = variants[index]["fields"].as_array().unwrap_or(&empty);
            let fields = fields.as_array().unwrap();
            assert_eq!(types.len(), fields.len(), "field count of {variant}");
            types
                .iter()
                .zip(fields)
                .for_each(|(t, v)| encode(idl, t, v, out));
        }
        other => panic!("the test encoder does not know the IDL kind {other}"),
    }
}

/// Encodes an instruction from the IDL: the 1-byte discriminant, then the single args struct.
fn encode_instruction(idl: &Value, name: &str, args: Value) -> Vec<u8> {
    let ix = find(&idl["instructions"], name);
    assert_eq!(ix["discriminant"]["type"], "u8");
    let mut out = vec![ix["discriminant"]["value"].as_u64().unwrap() as u8];
    let params = ix["args"].as_array().unwrap();
    assert_eq!(params.len(), 1, "{name} takes one args struct");
    encode(idl, &params[0]["type"], &args, &mut out);
    out
}

fn ip_json(ip: Ipv4Addr) -> Value {
    json!(ip.octets())
}

#[test]
fn test_idl_access_pass_instructions_match_program_encoding() {
    let idl = idl();
    let validator = Pubkey::new_unique();
    let ip = Ipv4Addr::new(100, 0, 0, 7);

    let cases: Vec<(DoubleZeroInstruction, Value)> = vec![
        (
            DoubleZeroInstruction::SetAccessPass(SetAccessPassArgs {
                accesspass_type: AccessPassType::SolanaValidator(validator),
                client_ip: ip,
                last_access_epoch: 42,
                allow_multiple_ip: true,
                max_unicast_users: 3,
                max_public_multicast_users: 2,
                private_group_users: 1,
            }),
            json!({
                "accesspassType": {"SolanaValidator": [validator.to_string()]},
                "clientIp": ip_json(ip),
                "lastAccessEpoch": 42,
                "allowMultipleIp": true,
                "maxUnicastUsers": 3,
                "maxPublicMulticastUsers": 2,
                "privateGroupUsers": 1,
            }),
        ),
        (
            DoubleZeroInstruction::SetAccessPass(SetAccessPassArgs {
                accesspass_type: AccessPassType::Others("bot".into(), "k1".into()),
                client_ip: ip,
                last_access_epoch: u64::MAX,
                allow_multiple_ip: false,
                max_unicast_users: 1,
                max_public_multicast_users: 1,
                private_group_users: 0,
            }),
            json!({
                "accesspassType": {"Others": ["bot", "k1"]},
                "clientIp": ip_json(ip),
                "lastAccessEpoch": u64::MAX,
                "allowMultipleIp": false,
                "maxUnicastUsers": 1,
                "maxPublicMulticastUsers": 1,
                "privateGroupUsers": 0,
            }),
        ),
        (
            DoubleZeroInstruction::CloseAccessPass(CloseAccessPassArgs {}),
            json!({}),
        ),
        (
            DoubleZeroInstruction::CheckStatusAccessPass(CheckStatusAccessPassArgs {}),
            json!({}),
        ),
        (
            DoubleZeroInstruction::CheckUserAccessPass(CheckUserAccessPassArgs {}),
            json!({}),
        ),
        (
            DoubleZeroInstruction::SetAccessPassFlags(SetAccessPassFlagsArgs {
                allow_multiple_ip: Some(false),
                dzf_locked: None,
            }),
            json!({"allowMultipleIp": false, "dzfLocked": null}),
        ),
        (
            DoubleZeroInstruction::ClosePrepaidAccessPass(CloseAccessPassArgs {}),
            json!({}),
        ),
        (
            DoubleZeroInstruction::CloseSolanaValidatorAccessPass(CloseAccessPassArgs {}),
            json!({}),
        ),
        (
            DoubleZeroInstruction::CloseSolanaRPCAccessPass(CloseAccessPassArgs {}),
            json!({}),
        ),
        (
            DoubleZeroInstruction::CloseOthersAccessPass(CloseAccessPassArgs {}),
            json!({}),
        ),
        (
            DoubleZeroInstruction::CloseEdgeSeatAccessPass(CloseAccessPassArgs {}),
            json!({}),
        ),
        (
            DoubleZeroInstruction::SetAccessPassCounts(SetAccessPassCountsArgs {
                expected_connection_count: 5,
                expected_unicast_user_count: 3,
                expected_public_multicast_user_count: 1,
                unicast_user_count: 2,
                public_multicast_user_count: 1,
                private_multicast_user_count: 1,
            }),
            json!({
                "expectedConnectionCount": 5,
                "expectedUnicastUserCount": 3,
                "expectedPublicMulticastUserCount": 1,
                "unicastUserCount": 2,
                "publicMulticastUserCount": 1,
                "privateMulticastUserCount": 1,
            }),
        ),
    ];

    for (instruction, args) in cases {
        let name = instruction.get_name();
        let packed = instruction.pack();
        assert_eq!(
            encode_instruction(&idl, &name, args),
            packed,
            "IDL encoding of {name} differs from the program"
        );
        assert_eq!(
            DoubleZeroInstruction::unpack(&packed).unwrap(),
            instruction,
            "{name} does not round-trip through unpack"
        );
    }
}

#[test]
fn test_idl_access_pass_account_matches_borsh_layout() {
    let idl = idl();
    let owner = Pubkey::new_unique();
    let user_payer = Pubkey::new_unique();
    let feed = Pubkey::new_unique();
    let group = Pubkey::new_unique();
    let tenant = Pubkey::new_unique();
    let ip = Ipv4Addr::new(10, 1, 2, 3);

    let pass = AccessPass {
        account_type: AccountType::AccessPass,
        owner,
        bump_seed: 254,
        accesspass_type: AccessPassType::EdgeSeat(vec![FeedSeat {
            feed_key: feed,
            max_users: 4,
            max_future_users: 2,
            current_users: 1,
            anniversary_day: 15,
            window_end: 1_800_000_000,
            terminates_at: 1_900_000_000,
        }]),
        client_ip: ip,
        user_payer,
        last_access_epoch: 9,
        connection_count: 2,
        status: AccessPassStatus::Connected,
        mgroup_pub_allowlist: vec![group],
        mgroup_sub_allowlist: vec![],
        flags: 3,
        tenant_allowlist: vec![tenant],
        unicast_user_count: 1,
        max_unicast_users: 2,
        public_multicast_user_count: 1,
        max_public_multicast_users: 1,
    };
    let value = json!({
        "accountType": "AccessPass",
        "owner": owner.to_string(),
        "bumpSeed": 254,
        "accesspassType": {"EdgeSeat": [[{
            "feedKey": feed.to_string(),
            "maxUsers": 4,
            "maxFutureUsers": 2,
            "currentUsers": 1,
            "anniversaryDay": 15,
            "windowEnd": 1_800_000_000,
            "terminatesAt": 1_900_000_000,
        }]]},
        "clientIp": ip_json(ip),
        "userPayer": user_payer.to_string(),
        "lastAccessEpoch": 9,
        "connectionCount": 2,
        "status": "Connected",
        "mgroupPubAllowlist": [group.to_string()],
        "mgroupSubAllowlist": [],
        "flags": 3,
        "tenantAllowlist": [tenant.to_string()],
        "unicastUserCount": 1,
        "maxUnicastUsers": 2,
        "publicMulticastUserCount": 1,
        "maxPublicMulticastUsers": 1,
    });

    let mut encoded = vec![];
    encode_defined(
        &idl,
        &find(&idl["accounts"], "AccessPass")["type"],
        &value,
        &mut encoded,
    );
    assert_eq!(encoded, borsh::to_vec(&pass).unwrap());
}

/// Builds the account list of `name` from the IDL alone, with the key of each account taken from
/// `keys` by its IDL name.
fn idl_metas(idl: &Value, name: &str, keys: &HashMap<&str, Pubkey>) -> Vec<AccountMeta> {
    find(&idl["instructions"], name)["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| {
            assert!(
                a.get("isOptional").is_none(),
                "{name} has an optional account"
            );
            let account = a["name"].as_str().unwrap();
            AccountMeta {
                pubkey: *keys
                    .get(account)
                    .unwrap_or_else(|| panic!("the test has no key for {name}.{account}")),
                is_signer: a["isSigner"].as_bool().unwrap(),
                is_writable: a["isMut"].as_bool().unwrap(),
            }
        })
        .collect()
}

/// The builders mark the system program writable for parity with the SDK, and the runtime demotes
/// it to readonly. The IDL marks it readonly, so the comparison reads it as readonly on both sides.
fn demote_system_program(mut metas: Vec<AccountMeta>) -> Vec<AccountMeta> {
    for m in &mut metas {
        if m.pubkey == solana_system_interface::program::ID {
            m.is_writable = false;
        }
    }
    metas
}

#[test]
fn test_idl_accounts_match_instruction_builders() {
    let idl = idl();
    let pid = Pubkey::from_str(idl["metadata"]["address"].as_str().unwrap()).unwrap();
    let payer = Pubkey::new_unique();
    let user_payer = Pubkey::new_unique();
    let user = Pubkey::new_unique();
    let tenant_remove = Pubkey::new_unique();
    let tenant_add = Pubkey::new_unique();
    let ip = Ipv4Addr::new(100, 0, 0, 9);
    let (accesspass, _) = get_accesspass_pda(&pid, &ip, &user_payer);
    let keys: HashMap<&str, Pubkey> = HashMap::from([
        ("accesspass", accesspass),
        ("globalstate", get_globalstate_pda(&pid).0),
        ("userPayer", user_payer),
        ("tenantRemove", tenant_remove),
        ("tenantAdd", tenant_add),
        ("user", user),
        ("payer", payer),
        ("systemProgram", solana_system_interface::program::ID),
        ("permission", get_permission_pda(&pid, &payer).0),
    ]);
    let set_args = SetAccessPassArgs {
        accesspass_type: AccessPassType::Prepaid,
        client_ip: ip,
        last_access_epoch: 0,
        allow_multiple_ip: false,
        max_unicast_users: 1,
        max_public_multicast_users: 1,
        private_group_users: 0,
    };
    let close = |kind| {
        dzi::accesspass::close_access_pass(&pid, &payer, &accesspass, kind, CloseAccessPassArgs {})
    };

    let cases: Vec<(&str, Instruction)> = vec![
        (
            "SetAccessPass",
            dzi::accesspass::set_access_pass(
                &pid,
                &payer,
                &user_payer,
                &tenant_remove,
                &tenant_add,
                set_args,
            ),
        ),
        // CloseAccessPass has no builder. Its processor is the one of the five kind variants.
        ("CloseAccessPass", close(AccessPassKind::Prepaid)),
        (
            "CheckStatusAccessPass",
            dzi::accesspass::check_status_access_pass(
                &pid,
                &payer,
                ip,
                &user_payer,
                CheckStatusAccessPassArgs {},
            ),
        ),
        (
            "CheckUserAccessPass",
            dzi::user::check_user_access_pass(
                &pid,
                &payer,
                &user,
                &accesspass,
                CheckUserAccessPassArgs {},
            ),
        ),
        (
            "SetAccessPassFlags",
            dzi::accesspass::set_access_pass_flags(
                &pid,
                &payer,
                ip,
                &user_payer,
                SetAccessPassFlagsArgs {
                    allow_multiple_ip: Some(true),
                    dzf_locked: None,
                },
            ),
        ),
        ("ClosePrepaidAccessPass", close(AccessPassKind::Prepaid)),
        (
            "CloseSolanaValidatorAccessPass",
            close(AccessPassKind::SolanaValidator),
        ),
        ("CloseSolanaRPCAccessPass", close(AccessPassKind::SolanaRPC)),
        ("CloseOthersAccessPass", close(AccessPassKind::Others)),
        ("CloseEdgeSeatAccessPass", close(AccessPassKind::EdgeSeat)),
        (
            "SetAccessPassCounts",
            dzi::accesspass::set_access_pass_counts(
                &pid,
                &payer,
                &accesspass,
                SetAccessPassCountsArgs {
                    expected_connection_count: 0,
                    expected_unicast_user_count: 0,
                    expected_public_multicast_user_count: 0,
                    unicast_user_count: 0,
                    public_multicast_user_count: 0,
                    private_multicast_user_count: 0,
                },
            ),
        ),
    ];

    // Every instruction in the IDL is compared here, and no other is in the IDL.
    let listed: BTreeSet<&str> = idl["instructions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|ix| ix["name"].as_str().unwrap())
        .collect();
    assert_eq!(listed, cases.iter().map(|(name, _)| *name).collect());

    for (name, ix) in cases {
        assert_eq!(
            idl_metas(&idl, name, &keys),
            demote_system_program(ix.accounts),
            "IDL accounts of {name} differ from the builder"
        );
    }
}

/// Sends SetAccessPass built from the IDL alone, with the default pubkey in both tenant slots and
/// the payer's Permission PDA, which was never created. The program must accept it and create the
/// pass with no tenant.
#[tokio::test]
async fn test_idl_set_access_pass_without_tenant_or_permission_account() {
    let idl = idl();
    let (mut banks_client, payer, program_id, globalstate, _) =
        setup_program_with_globalconfig().await;
    let user_payer = Pubkey::new_unique();
    let ip = Ipv4Addr::new(100, 0, 0, 11);
    let (accesspass, _) = get_accesspass_pda(&program_id, &ip, &user_payer);
    let (permission, _) = get_permission_pda(&program_id, &payer.pubkey());
    assert!(account_is_closed(&mut banks_client, permission).await);
    let keys: HashMap<&str, Pubkey> = HashMap::from([
        ("accesspass", accesspass),
        ("globalstate", globalstate),
        ("userPayer", user_payer),
        ("tenantRemove", Pubkey::default()),
        ("tenantAdd", Pubkey::default()),
        ("payer", payer.pubkey()),
        ("systemProgram", solana_system_interface::program::ID),
        ("permission", permission),
    ]);

    // The first call creates the pass, and the second call updates it.
    for epoch in [0u64, u64::MAX] {
        let data = encode_instruction(
            &idl,
            "SetAccessPass",
            json!({
                "accesspassType": "Prepaid",
                "clientIp": ip_json(ip),
                "lastAccessEpoch": epoch,
                "allowMultipleIp": false,
                "maxUnicastUsers": 1,
                "maxPublicMulticastUsers": 1,
                "privateGroupUsers": 0,
            }),
        );
        let ix =
            Instruction::new_with_bytes(program_id, &data, idl_metas(&idl, "SetAccessPass", &keys));
        process_instructions(&mut banks_client, &[ix], &payer)
            .await
            .unwrap();

        let pass = get_account_data(&mut banks_client, accesspass)
            .await
            .unwrap()
            .get_accesspass()
            .unwrap();
        assert_eq!(pass.last_access_epoch, epoch);
        assert_eq!(pass.tenant_allowlist, Vec::<Pubkey>::new());
        assert_eq!(pass.owner, payer.pubkey());
    }
}

/// Checks every value of a fieldless enum: the IDL variant at a position must decode to the program
/// variant of that value, and a position that no program variant has must be an `Unused` slot.
fn assert_fieldless_enum<T: borsh::BorshDeserialize + Debug>(idl: &Value, name: &str) {
    let variants = find(&idl["types"], name)["type"]["variants"]
        .as_array()
        .unwrap()
        .clone();
    for value in 0..=u8::MAX {
        let idl_name = variants
            .get(value as usize)
            .map(|v| v["name"].as_str().unwrap().to_string());
        match (borsh::from_slice::<T>(&[value]), idl_name) {
            (Ok(v), Some(n)) => assert_eq!(format!("{v:?}"), n, "{name} value {value}"),
            (Ok(v), None) => panic!("the IDL has no {name} variant for {v:?} = {value}"),
            (Err(_), Some(n)) => assert_eq!(n, format!("Unused{value}"), "{name} value {value}"),
            (Err(_), None) => {}
        }
    }
}

#[test]
fn test_idl_enum_values_match_program() {
    let idl = idl();
    assert_fieldless_enum::<AccountType>(&idl, "AccountType");
    assert_fieldless_enum::<AccessPassStatus>(&idl, "AccessPassStatus");

    // AccessPassType carries data, so each variant is encoded from the IDL and compared.
    let key = Pubkey::new_unique();
    let seat = FeedSeat {
        feed_key: key,
        max_users: 2,
        max_future_users: 1,
        current_users: 0,
        anniversary_day: 1,
        window_end: 7,
        terminates_at: -1,
    };
    let cases = [
        (AccessPassType::Prepaid, json!("Prepaid")),
        (
            AccessPassType::SolanaValidator(key),
            json!({"SolanaValidator": [key.to_string()]}),
        ),
        (
            AccessPassType::SolanaRPC(key),
            json!({"SolanaRPC": [key.to_string()]}),
        ),
        (
            AccessPassType::Others("a".into(), "b".into()),
            json!({"Others": ["a", "b"]}),
        ),
        (
            AccessPassType::EdgeSeat(vec![seat]),
            json!({"EdgeSeat": [[{
                "feedKey": key.to_string(),
                "maxUsers": 2,
                "maxFutureUsers": 1,
                "currentUsers": 0,
                "anniversaryDay": 1,
                "windowEnd": 7,
                "terminatesAt": -1,
            }]]}),
        ),
    ];
    let def = &find(&idl["types"], "AccessPassType")["type"];
    assert_eq!(def["variants"].as_array().unwrap().len(), cases.len());
    for (value, json) in cases {
        let mut out = vec![];
        encode_defined(&idl, def, &json, &mut out);
        assert_eq!(out, borsh::to_vec(&value).unwrap(), "{value:?}");
    }

    // A new enum in the IDL needs a check here.
    let enums: BTreeSet<&str> = idl["types"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["type"]["kind"] == "enum")
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        enums,
        BTreeSet::from(["AccessPassStatus", "AccessPassType", "AccountType"])
    );
}

/// Every type that the IDL references is defined in it.
#[test]
fn test_idl_defines_every_referenced_type() {
    fn walk(node: &Value, out: &mut Vec<String>) {
        match node {
            Value::Object(o) => {
                if let Some(Value::String(name)) = o.get("defined") {
                    out.push(name.clone());
                }
                o.values().for_each(|v| walk(v, out));
            }
            Value::Array(a) => a.iter().for_each(|v| walk(v, out)),
            _ => {}
        }
    }
    let idl = idl();
    let mut referenced = vec![];
    walk(&idl, &mut referenced);
    let defined: BTreeSet<&str> = idl["types"]
        .as_array()
        .unwrap()
        .iter()
        .chain(idl["accounts"].as_array().unwrap())
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for name in referenced {
        assert!(defined.contains(name.as_str()), "{name} is not defined");
    }
}
