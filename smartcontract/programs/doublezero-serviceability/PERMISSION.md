# Permission System

The Permission system grants named capabilities to specific pubkeys via onchain `Permission`
accounts. It replaces the legacy `GlobalState` allowlist/authority model with a fine-grained,
auditable permission layer. Both models coexist during the transition period; the legacy model is
disabled by setting the `RequirePermissionAccounts` feature flag.

---

## Account Layout

`Permission` is a PDA owned by the serviceability program.

| Field          | Type               | Description                                               |
|----------------|--------------------|-----------------------------------------------------------|
| `account_type` | `u8`               | Discriminator — always `15` (`AccountType::Permission`)   |
| `owner`        | `Pubkey`           | The key that created this account (foundation member)     |
| `bump_seed`    | `u8`               | PDA bump                                                  |
| `status`       | `PermissionStatus` | `Activated` or `Suspended`                                |
| `user_payer`   | `Pubkey`           | The key being granted permissions                         |
| `permissions`  | `u128`             | Bitmask of `permission_flags::*`                          |

**PDA seeds:** `["doublezero", "permission", user_payer_bytes]`

---

## Permission Flags

Flags are a `u128` bitmask. Authorization uses **OR semantics**: a single matching bit is
sufficient.

### Tier 1 — System governance

| Constant             | Bit     | Description                                                         |
|----------------------|---------|---------------------------------------------------------------------|
| `FOUNDATION`         | `1<<0`  | Catch-all legacy flag (maps to `foundation_allowlist`)              |
| `PERMISSION_ADMIN`   | `1<<1`  | Manage Permission accounts (create/update/suspend/resume/delete)    |
| `GLOBALSTATE_ADMIN`  | `1<<13` | Manage GlobalState: feature flags, allowlists, authority keys       |
| `CONTRIBUTOR_ADMIN`  | `1<<14` | Manage Contributors: create, update, delete                         |
| `INDEX_ADMIN`        | `1<<17` | Manage internal Index accounts: create, delete                      |

### Tier 2 — Infrastructure management

| Constant          | Bit     | Description                                                |
|-------------------|---------|------------------------------------------------------------|
| `INFRA_ADMIN`     | `1<<2`  | Manage locations and exchanges                             |
| `NETWORK_ADMIN`   | `1<<3`  | Manage devices and links                                   |
| `TENANT_ADMIN`    | `1<<4`  | Manage tenants                                             |
| `MULTICAST_ADMIN` | `1<<5`  | Manage multicast groups and their allowlists               |
| `FEED_AUTHORITY`  | `1<<6`  | Manage access for feeds                                    |
| `TOPOLOGY_ADMIN`  | `1<<15` | Manage segment-routing topologies: create, delete, clear, assign node segments |
| `RESOURCE_ADMIN`  | `1<<16` | Manage ResourceExtension accounts: create, allocate, deallocate, close |

### Tier 3 — Operational roles

| Constant            | Bit     | Description                                          |
|---------------------|---------|------------------------------------------------------|
| `ACTIVATOR`         | `1<<7`  | Activate/reject network entities                     |
| `SENTINEL`          | `1<<8`  | Create users with a custom owner; waive the RFC-27 IP ownership proof |
| `USER_ADMIN`        | `1<<9`  | Administer users (ban, delete, close account); create users with a custom owner; strip a user's multicast roles as delete/ban cleanup |
| `ACCESS_PASS_ADMIN` | `1<<10` | Create and modify access passes; manage their multicast subscriber allowlists; grant multicast roles |

### Tier 4 — Technical/automated roles

| Constant        | Bit     | Description                    |
|-----------------|---------|--------------------------------|
| `HEALTH_ORACLE` | `1<<11` | Report device/link health      |
| `QA`            | `1<<12` | Create users past the device and seat caps, and on a device that is not activated |
| `BOND_ORACLE`  | `1<<18` | Write `BondMirror` accounts   |

---

## Authorization Model

Authorization is resolved in `src/authorize.rs` via `authorize()`. Each instruction calls
`authorize()` after consuming its expected accounts. An optional trailing account — the caller's
`Permission` PDA — selects the path. A trailing PDA that is still uninitialized (system-owned with
no data, whatever its lamports) counts as no Permission account, so clients can append it without
checking that it exists.

### New path (Permission account provided)

1. Validate the PDA matches `get_permission_pda(program_id, payer)`.
2. Verify the account is owned by the program and non-empty (an uninitialized PDA takes the no-account path instead).
3. Check `permission.status == Activated`.
4. Check `permission.permissions & any_of_flags \!= 0`.

### Legacy path (no or uninitialized Permission account, `RequirePermissionAccounts` not set)

Falls back to `GlobalState` fields:

| Flag                | Legacy check                                                                       |
|---------------------|------------------------------------------------------------------------------------|
| `FOUNDATION`        | `foundation_allowlist.contains(payer)`                                             |
| `QA`                | `qa_allowlist.contains(payer)`                                                     |
| `ACTIVATOR`         | `activator_authority_pk == payer`                                                  |
| `SENTINEL`          | `sentinel_authority_pk == payer`                                                   |
| `HEALTH_ORACLE`     | `health_oracle_pk == payer`                                                        |
| `BOND_ORACLE`      | none; a Permission account is the only way to hold it                              |
| `FEED_AUTHORITY`    | `feed_authority_pk == payer`                                                       |
| `USER_ADMIN`        | `foundation_allowlist`                                                             |
| `ACCESS_PASS_ADMIN` | `foundation_allowlist` OR `sentinel_authority_pk` OR `feed_authority_pk`           |
| `NETWORK_ADMIN`     | `foundation_allowlist`                                                             |
| `TENANT_ADMIN`      | `foundation_allowlist` OR `sentinel_authority_pk`                                  |
| `MULTICAST_ADMIN`   | `foundation_allowlist` OR `sentinel_authority_pk`                                  |
| `PERMISSION_ADMIN`  | `foundation_allowlist`                                                             |
| `INFRA_ADMIN`       | `foundation_allowlist`                                                             |
| `GLOBALSTATE_ADMIN` | `foundation_allowlist`                                                             |
| `CONTRIBUTOR_ADMIN` | `foundation_allowlist`                                                             |
| `TOPOLOGY_ADMIN`    | `foundation_allowlist`                                                             |
| `RESOURCE_ADMIN`    | `foundation_allowlist`                                                             |
| `INDEX_ADMIN`       | `foundation_allowlist`                                                             |

### Foundation bypass for `PERMISSION_ADMIN`

Even when `RequirePermissionAccounts` is set (legacy mode disabled), `foundation_allowlist` members
can still call Permission instructions without a Permission account. This prevents the foundation
from being locked out of the permission system when migrating to strict mode.

### Foundation bypass for disabling strict mode

`foundation_allowlist` members can also always call `SetFeatureFlags` to clear
`RequirePermissionAccounts`, whatever the state of their own Permission account (missing,
uninitialized, suspended, or without `GLOBALSTATE_ADMIN`). The bypass applies only when the flag is
currently set and the new flags are exactly the current flags with that bit cleared. Enabling strict
mode, or changing any other flag, still requires `GLOBALSTATE_ADMIN` through `authorize()`. This
guarantees strict mode can be rolled back without first repairing a Permission account.

### Domain instruction enforcement (access pass / multicast / user)

These instructions call `authorize()` and therefore honor a Permission account bearing the listed
flag, in addition to their legacy authorities (and, where noted, an OR'd resource-owner branch).
The Permission path has **no owns-it restriction**, so a flag holder may act across owners — this
is what lets the feed oracle operate on validator-owned passes and users while holding only
`ACCESS_PASS_ADMIN | USER_ADMIN`, rather than sitting in `foundation_allowlist`.

| Instruction                        | Flag                | Also authorized by (besides the flag's legacy authorities) |
|------------------------------------|---------------------|-------------------------------------------------------------|
| `SetAccessPass`                    | `ACCESS_PASS_ADMIN` | a `tenant_add` administrator (feed authority owns-it gated) |
| `CloseAccessPass`                  | `ACCESS_PASS_ADMIN` | (feed authority owns-it gated)                              |
| `AddMulticastGroupSubAllowlist`    | `ACCESS_PASS_ADMIN` | the multicast group owner (feed authority owns-it gated)    |
| `RemoveMulticastGroupSubAllowlist` | `ACCESS_PASS_ADMIN` | the multicast group owner                                   |
| `UpdateMulticastGroupRoles` (grant roles)   | `ACCESS_PASS_ADMIN` or `FOUNDATION` | the access pass `user_payer` |
| `UpdateMulticastGroupRoles` (remove roles)  | `USER_ADMIN` or `FOUNDATION` | the access pass `user_payer` (removal-only cleanup) |
| `SubscribeFeed`                    | `ACCESS_PASS_ADMIN` or `FOUNDATION` | the access pass `user_payer`                 |
| `UnsubscribeFeed`                  | `USER_ADMIN` or `FOUNDATION` | the access pass `user_payer`                        |
| `DeleteUser`                       | `USER_ADMIN`        | the user's `owner`                                          |
| `CreateSubscribeUser` (custom owner) | `USER_ADMIN` or `SENTINEL` | —                                                     |
| `CreateIbrlUser`, `CreateSubscribeUser` (RFC-27 proof waiver) | `SENTINEL` | an IP-bound access pass                     |
| `CreateIbrlUser`, `CreateSubscribeUser` (device not activated) | `FOUNDATION` or `QA` | —                                |
| `CreateIbrlUser`, `CreateSubscribeUser` (device and seat caps) | `QA` | —                                                |

`CreateIbrlUser` takes the payer's Permission PDA as an optional account after `system_program`. The
program recognizes it by address, so a client that sends no Permission account keeps its layout.

This table covers the access-pass, multicast, and user surface. Other domains (topology, resource,
index, permission) also enforce their own flags — see the individual processors.

---

## Instructions

All Permission instructions require `PERMISSION_ADMIN` authorization.

### CreatePermission

Creates a Permission PDA granting `permissions` to `user_payer`.

**Args:** `PermissionCreateArgs { user_payer: Pubkey, permissions: u128 }`

**Accounts:**
```
[0] permission_pda   (writable) — PDA for user_payer
[1] globalstate      (readonly)
[2] payer            (signer)
[3] system_program
[4] payer_permission (optional) — payer's own Permission PDA for new-path authorization
```

**Guards:**
- `permissions \!= 0`
- Account must not already be initialized

### UpdatePermission

Replaces the `permissions` bitmask on an existing Permission account.

**Args:** `PermissionUpdateArgs { permissions: u128 }`

**Accounts:** same layout as Create (without system_program allocation)

**Guards:** `permissions \!= 0`

### SuspendPermission

Sets `status = Suspended`. While suspended, the holder cannot authorize any instruction.

**Args:** `PermissionSuspendArgs {}`

**Guards:** status must currently be `Activated`

### ResumePermission

Sets `status = Activated`.

**Args:** `PermissionResumeArgs {}`

**Guards:** status must currently be `Suspended`

### DeletePermission

Closes the account and refunds rent to the payer.

**Args:** `PermissionDeleteArgs {}`

---

## Adding a New Permission Flag

1. **Define the flag** in `src/state/permission.rs` inside `pub mod permission_flags`:

   ```rust
   /// Can manage Foo accounts: create, update, delete.
   pub const FOO_ADMIN: u128 = 1 << 18;  // next available bit
   ```

   Place it in the appropriate tier with a doc comment describing what it gates.

2. **Add the legacy mapping** in `src/authorize.rs` inside `check_legacy_any()`:

   ```rust
   // FOO_ADMIN in legacy = foundation (adjust to whichever legacy key applies).
   if any_of & permission_flags::FOO_ADMIN \!= 0
       && globalstate.foundation_allowlist.contains(payer)
   {
       return true;
   }
   ```

   Also update the doc comment on `authorize()` to list the new mapping.

3. **Guard the new instructions** by calling `authorize()` with the flag:

   ```rust
   authorize(
       program_id,
       accounts_iter,
       payer_account.key,
       &globalstate,
       permission_flags::FOO_ADMIN,
   )?;
   ```

4. **Update the SDKs:**

   - **Go** (`smartcontract/sdk/go/serviceability/state.go`):
     ```go
     PermissionFlagFooAdmin uint64 = 1 << 18
     ```

   - **TypeScript** (`sdk/serviceability/typescript/serviceability/state.ts`):
     ```ts
     export const PERMISSION_FLAG_FOO_ADMIN = 1n << 18n;
     ```

   - **Python** (`sdk/serviceability/python/serviceability/state.py`):
     ```python
     PERMISSION_FLAG_FOO_ADMIN = 1 << 18
     ```

5. **Add tests:**
   - A legacy-path unit test in `src/authorize.rs` (both allowed and denied cases).
   - An integration test in `tests/` verifying the instruction rejects unauthorized callers.

---

## Migration from Legacy to Strict Mode

1. Create `Permission` accounts for all operators currently using `GlobalState` keys.
2. Verify each operator can authorize instructions via their Permission account (use the new path
   by passing the Permission PDA as the trailing account on each transaction).
3. Set `FeatureFlag::RequirePermissionAccounts` via `SetFeatureFlags`.

Once the flag is set, all instructions require a Permission account. There are two exceptions,
both for `foundation_allowlist` members, to recover from misconfiguration: they can always manage
Permission accounts (`PERMISSION_ADMIN`), and they can always turn `RequirePermissionAccounts` back
off through `SetFeatureFlags`.
