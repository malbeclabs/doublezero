//! Checks the Shank IDL in `idl/doublezero_serviceability.json` against the program.
//!
//! For each annotated instruction, the test packs a real `DoubleZeroInstruction` value and
//! encodes the same value from the IDL description alone. The bytes must be equal, so a client
//! built from the IDL sends what the program decodes. The `AccessPass` account is checked the same
//! way against its Borsh layout.
//!
//! Regenerate the IDL with `make generate-idl` from `smartcontract/`.

use doublezero_serviceability::{
    instructions::DoubleZeroInstruction,
    processors::{
        accesspass::{
            check_status::CheckStatusAccessPassArgs,
            close::CloseAccessPassArgs,
            set::SetAccessPassArgs,
            set_counts::SetAccessPassCountsArgs,
            set_feeds::{FeedSeatConfig, SetAccessPassFeedsArgs},
            set_flags::SetAccessPassFlagsArgs,
        },
        user::check_access_pass::CheckUserAccessPassArgs,
    },
    state::{
        accesspass::{AccessPass, AccessPassStatus, AccessPassType, FeedSeat},
        accounttype::AccountType,
    },
};
use serde_json::{json, Value};
use solana_program::pubkey::Pubkey;
use std::{net::Ipv4Addr, str::FromStr};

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
    let user_payer = Pubkey::new_unique();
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
            DoubleZeroInstruction::SetAccessPassFeeds(SetAccessPassFeedsArgs {
                client_ip: ip,
                user_payer,
                feeds: vec![FeedSeatConfig {
                    max_users: 4,
                    max_future_users: 2,
                    anniversary_day: 31,
                    window_end: 1_800_000_000,
                    terminates_at: -1,
                }],
            }),
            json!({
                "clientIp": ip_json(ip),
                "userPayer": user_payer.to_string(),
                "feeds": [{
                    "maxUsers": 4,
                    "maxFutureUsers": 2,
                    "anniversaryDay": 31,
                    "windowEnd": 1_800_000_000,
                    "terminatesAt": -1,
                }],
            }),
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
fn test_idl_access_pass_accounts_end_with_payer_system_permission() {
    let idl = idl();
    for ix in idl["instructions"].as_array().unwrap() {
        let accounts = ix["accounts"].as_array().unwrap();
        if accounts.is_empty() {
            continue; // not annotated yet
        }
        let name = ix["name"].as_str().unwrap();
        let names: Vec<&str> = accounts
            .iter()
            .map(|a| a["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            names[names.len() - 3..],
            ["payer", "systemProgram", "permission"],
            "{name} account tail"
        );
        let payer = &accounts[names.len() - 3];
        assert_eq!(payer["isSigner"], true, "{name} payer signs");
        assert_eq!(payer["isMut"], true, "{name} payer is writable");
        assert_eq!(
            accounts[names.len() - 1]["isOptional"],
            true,
            "{name} permission is optional"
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
