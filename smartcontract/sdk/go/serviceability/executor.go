package serviceability

import (
	"context"
	"encoding/binary"
	"encoding/json"
	"errors"
	"fmt"
	"log/slog"
	"time"

	"github.com/gagliardetto/solana-go"
	computebudget "github.com/gagliardetto/solana-go/programs/compute-budget"
	solanarpc "github.com/gagliardetto/solana-go/rpc"
	"github.com/gagliardetto/solana-go/rpc/jsonrpc"
)

const (
	instructionCreateIbrlUser            = 36
	instructionSetDeviceHealth           = 83
	instructionSetLinkHealth             = 84
	instructionSetUserBGPStatus          = 106
	instructionDeletePrepaidUser         = 130
	instructionDeleteSolanaValidatorUser = 131
	instructionDeleteSolanaRPCUser       = 132
	instructionDeleteOthersUser          = 133
	instructionDeleteEdgeSeatUser        = 134
)

// AccessPassKind is the AccessPassType variant without its payload. DeleteUser is split one
// instruction per kind, and the program refuses a call aimed at a pass of another kind, so the
// caller states the kind it means to delete — its own intent, not a value read back from the
// pass the program is about to check. See malbeclabs/infra#2470.
type AccessPassKind uint8

const (
	AccessPassKindUnspecified AccessPassKind = iota
	AccessPassKindPrepaid
	AccessPassKindSolanaValidator
	AccessPassKindSolanaRPC
	AccessPassKindOthers
	AccessPassKindEdgeSeat
)

func deleteUserInstructionFor(kind AccessPassKind) (byte, error) {
	switch kind {
	case AccessPassKindPrepaid:
		return instructionDeletePrepaidUser, nil
	case AccessPassKindSolanaValidator:
		return instructionDeleteSolanaValidatorUser, nil
	case AccessPassKindSolanaRPC:
		return instructionDeleteSolanaRPCUser, nil
	case AccessPassKindOthers:
		return instructionDeleteOthersUser, nil
	case AccessPassKindEdgeSeat:
		return instructionDeleteEdgeSeatUser, nil
	default:
		return 0, fmt.Errorf("unknown access pass kind %d", kind)
	}
}

// The compute-budget prelude the executor puts in front of every serviceability transaction,
// mirroring compute_budget_prelude in crates/doublezero-serviceability-instruction: the
// protocol-max compute-unit limit and heap frame. The program allocates from the heap frame the
// transaction requests, so without it an instruction that loads a large account (a device with
// many interfaces) runs out of the default 32 KiB.
const (
	MaxComputeUnitLimit uint32 = 1_400_000
	MaxHeapFrameBytes   uint32 = 256 * 1024
)

func computeBudgetPrelude() []solana.Instruction {
	return []solana.Instruction{
		computebudget.NewSetComputeUnitLimitInstruction(MaxComputeUnitLimit).Build(),
		computebudget.NewRequestHeapFrameInstruction(MaxHeapFrameBytes).Build(),
	}
}

var (
	ErrNoPrivateKey      = errors.New("no private key configured")
	ErrNoProgramID       = errors.New("no program ID configured")
	ErrAllUpdatesFailed  = errors.New("all updates in batch failed")
	ErrInstructionFailed = errors.New("instruction failed")
)

type Executor struct {
	log                   *slog.Logger
	rpc                   ExecutorRPCClient
	signer                *solana.PrivateKey
	programID             solana.PublicKey
	waitForVisibleTimeout time.Duration
}

type ExecutorRPCClient interface {
	GetLatestBlockhash(ctx context.Context, commitment solanarpc.CommitmentType) (*solanarpc.GetLatestBlockhashResult, error)
	SendTransactionWithOpts(ctx context.Context, transaction *solana.Transaction, opts solanarpc.TransactionOpts) (solana.Signature, error)
	GetSignatureStatuses(ctx context.Context, searchTransactionHistory bool, transactionSignatures ...solana.Signature) (*solanarpc.GetSignatureStatusesResult, error)
	GetTransaction(ctx context.Context, txSig solana.Signature, opts *solanarpc.GetTransactionOpts) (*solanarpc.GetTransactionResult, error)
	GetAccountInfo(ctx context.Context, account solana.PublicKey) (*solanarpc.GetAccountInfoResult, error)
}

type ExecutorOption func(*Executor)

func WithWaitForVisibleTimeout(timeout time.Duration) ExecutorOption {
	return func(e *Executor) {
		e.waitForVisibleTimeout = timeout
	}
}

func NewExecutor(log *slog.Logger, rpc ExecutorRPCClient, signer *solana.PrivateKey, programID solana.PublicKey, opts ...ExecutorOption) *Executor {
	e := &Executor{
		log:                   log,
		rpc:                   rpc,
		signer:                signer,
		programID:             programID,
		waitForVisibleTimeout: 3 * time.Second,
	}
	for _, opt := range opts {
		opt(e)
	}
	return e
}

type DeviceHealthUpdate struct {
	DevicePubkey solana.PublicKey
	Health       DeviceHealth
}

type LinkHealthUpdate struct {
	LinkPubkey solana.PublicKey
	Health     LinkHealth
}

func (e *Executor) SetDeviceHealthBatch(ctx context.Context, updates []DeviceHealthUpdate, globalStatePubkey solana.PublicKey) (solana.Signature, error) {
	if len(updates) == 0 {
		return solana.Signature{}, nil
	}

	remaining := updates
	var lastSig solana.Signature

	for len(remaining) > 0 {
		instructions := make([]solana.Instruction, len(remaining))
		for i, update := range remaining {
			instr, err := e.buildSetDeviceHealthInstruction(update.DevicePubkey, globalStatePubkey, update.Health)
			if err != nil {
				return lastSig, fmt.Errorf("build SetDeviceHealth instruction: %w", err)
			}
			instructions[i] = instr
		}

		sig, _, err := e.executeTransaction(ctx, instructions)
		if err == nil {
			return sig, nil
		}
		lastSig = sig

		failingIdx, parseErr := parseFailingUpdateIndex(err)
		if parseErr != nil {
			return sig, err
		}

		if failingIdx < 0 || failingIdx >= len(remaining) {
			return sig, fmt.Errorf("invalid failing instruction index %d for batch size %d: %w", failingIdx, len(remaining), err)
		}

		failedUpdate := remaining[failingIdx]
		e.log.Warn("Device health update failed, removing from batch and retrying",
			"failingIndex", failingIdx,
			"devicePubkey", failedUpdate.DevicePubkey.String(),
			"remainingBefore", len(remaining),
			"error", formatRPCError(err),
		)

		remaining = append(remaining[:failingIdx], remaining[failingIdx+1:]...)
	}

	return lastSig, ErrAllUpdatesFailed
}

func (e *Executor) SetLinkHealthBatch(ctx context.Context, updates []LinkHealthUpdate, globalStatePubkey solana.PublicKey) (solana.Signature, error) {
	if len(updates) == 0 {
		return solana.Signature{}, nil
	}

	remaining := updates
	var lastSig solana.Signature

	for len(remaining) > 0 {
		instructions := make([]solana.Instruction, len(remaining))
		for i, update := range remaining {
			instr, err := e.buildSetLinkHealthInstruction(update.LinkPubkey, globalStatePubkey, update.Health)
			if err != nil {
				return lastSig, fmt.Errorf("build SetLinkHealth instruction: %w", err)
			}
			instructions[i] = instr
		}

		sig, _, err := e.executeTransaction(ctx, instructions)
		if err == nil {
			return sig, nil
		}
		lastSig = sig

		failingIdx, parseErr := parseFailingUpdateIndex(err)
		if parseErr != nil {
			return sig, err
		}

		if failingIdx < 0 || failingIdx >= len(remaining) {
			return sig, fmt.Errorf("invalid failing instruction index %d for batch size %d: %w", failingIdx, len(remaining), err)
		}

		failedUpdate := remaining[failingIdx]
		e.log.Warn("Link health update failed, removing from batch and retrying",
			"failingIndex", failingIdx,
			"linkPubkey", failedUpdate.LinkPubkey.String(),
			"remainingBefore", len(remaining),
			"error", formatRPCError(err),
		)

		remaining = append(remaining[:failingIdx], remaining[failingIdx+1:]...)
	}

	return lastSig, ErrAllUpdatesFailed
}

// UserCreateIbrlArgs bundles every input the Go executor needs to submit a CreateIbrlUser
// instruction (variant 36). The first five fields are borsh-encoded into the
// instruction payload exactly matching Rust's `UserCreateIbrlArgs`; the trailing
// DevicePubkey/TenantPubkey are only used to derive AccountMeta entries.
type UserCreateIbrlArgs struct {
	UserType       UserUserType
	CyoaType       CyoaType
	ClientIP       [4]byte
	TunnelEndpoint [4]byte
	DzPrefixCount  uint8

	// DevicePubkey identifies the device the user attaches to; required.
	DevicePubkey solana.PublicKey
	// TenantPubkey is the optional tenant association; pass the zero pubkey to omit.
	TenantPubkey solana.PublicKey
}

// CreateIbrlUser submits a CreateIbrlUser instruction (variant 36) and waits for the user
// PDA to become visible on-chain. Returns the signature and derived user PDA so the
// caller can correlate (e.g., record t_activate against this user).
func (e *Executor) CreateIbrlUser(ctx context.Context, args UserCreateIbrlArgs) (solana.Signature, solana.PublicKey, error) {
	if e.signer == nil {
		return solana.Signature{}, solana.PublicKey{}, ErrNoPrivateKey
	}
	if e.programID.IsZero() {
		return solana.Signature{}, solana.PublicKey{}, ErrNoProgramID
	}
	if args.DzPrefixCount == 0 {
		return solana.Signature{}, solana.PublicKey{}, errors.New("UserCreateIbrlArgs.DzPrefixCount must be > 0")
	}
	if args.DevicePubkey.IsZero() {
		return solana.Signature{}, solana.PublicKey{}, errors.New("UserCreateIbrlArgs.DevicePubkey is required")
	}

	instr, userPDA, err := e.buildCreateIbrlUserInstruction(args)
	if err != nil {
		return solana.Signature{}, solana.PublicKey{}, fmt.Errorf("build CreateIbrlUser instruction: %w", err)
	}
	holdsPermission, err := e.signerHoldsPermission(ctx)
	if err != nil {
		return solana.Signature{}, userPDA, err
	}
	if holdsPermission {
		if instr.accounts, err = e.appendPermission(instr.accounts); err != nil {
			return solana.Signature{}, userPDA, err
		}
	}

	sig, _, err := e.executeTransaction(ctx, []solana.Instruction{instr})
	if err != nil {
		return sig, userPDA, err
	}

	if err := e.waitForAccountVisible(ctx, userPDA, e.waitForVisibleTimeout); err != nil {
		return sig, userPDA, fmt.Errorf("post-confirm visibility timeout for user PDA: %w", err)
	}
	return sig, userPDA, nil
}

// DeleteUser submits the DeleteUser instruction for kind (variants 130 to 134) and
// waits for the user PDA to disappear from chain. The function reads the user
// account first so it can derive the device-dependent PDAs and the
// multicast-publisher flag, but kind is not read from that account: the program
// refuses a call whose instruction does not match the pass it loads, so kind must
// carry the caller's own intent rather than a value derived from the pass under
// check.
// NOTE: this function does not unsubscribe multicast groups first. That should be
// handled externally./
func (e *Executor) DeleteUser(ctx context.Context, userPubkey solana.PublicKey, kind AccessPassKind) (solana.Signature, error) {
	if e.signer == nil {
		return solana.Signature{}, ErrNoPrivateKey
	}
	if e.programID.IsZero() {
		return solana.Signature{}, ErrNoProgramID
	}
	// Checked here rather than where the instruction is built, so a caller that forgot the
	// kind hears about it before the round trip. Go cannot make a parameter required, so the
	// zero value has to fail rather than quietly mean Prepaid.
	if _, err := deleteUserInstructionFor(kind); err != nil {
		return solana.Signature{}, err
	}

	info, err := e.rpc.GetAccountInfo(ctx, userPubkey)
	if err != nil {
		return solana.Signature{}, fmt.Errorf("fetch user account %s: %w", userPubkey, err)
	}
	if info == nil || info.Value == nil {
		return solana.Signature{}, fmt.Errorf("user account %s not found", userPubkey)
	}
	rawData := info.Value.Data.GetBinary()
	if len(rawData) == 0 {
		return solana.Signature{}, fmt.Errorf("user account %s has empty data", userPubkey)
	}
	var user User
	DeserializeUser(NewByteReader(rawData), &user)
	if user.AccountType != UserType {
		return solana.Signature{}, fmt.Errorf("account %s is not a User (type=%d)", userPubkey, user.AccountType)
	}
	user.PubKey = userPubkey

	// The Rust SDK currently passes dz_prefix_count=1 / multicast_publisher_count=1
	// because all users are created with exactly one DzPrefixBlock. Stress-orchestrator
	// users likewise use DzPrefixCount=1, so 1 is the correct value here. Diverging
	// requires fetching the Device record — out of scope for the SDK primitive.
	const dzPrefixCount uint8 = 1
	const multicastPublisherCount uint8 = 1

	instr, err := e.buildDeleteUserInstruction(userPubkey, user, dzPrefixCount, multicastPublisherCount, kind)
	if err != nil {
		return solana.Signature{}, fmt.Errorf("build DeleteUser instruction: %w", err)
	}

	sig, _, err := e.executeTransaction(ctx, []solana.Instruction{instr})
	if err != nil {
		return sig, err
	}

	if err := e.waitForAccountGone(ctx, userPubkey, e.waitForVisibleTimeout); err != nil {
		return sig, fmt.Errorf("post-confirm visibility timeout waiting for user PDA closure: %w", err)
	}
	return sig, nil
}

// buildCreateIbrlUserInstruction packs the variant-36 payload and assembles the account
// list in the order the on-chain processor expects:
//
//	[user_pda, device, accesspass, globalstate,
//	 user_tunnel_block, multicast_publisher_block, device_tunnel_ids,
//	 dz_prefix_block[0..N], optional_tenant, payer, system]
func (e *Executor) buildCreateIbrlUserInstruction(args UserCreateIbrlArgs) (*genericInstruction, solana.PublicKey, error) {
	data := make([]byte, 12)
	data[0] = instructionCreateIbrlUser
	data[1] = byte(args.UserType)
	data[2] = byte(args.CyoaType)
	copy(data[3:7], args.ClientIP[:])
	copy(data[7:11], args.TunnelEndpoint[:])
	data[11] = args.DzPrefixCount

	userPDA, _, err := GetUserPDA(e.programID, args.ClientIP, args.UserType)
	if err != nil {
		return nil, solana.PublicKey{}, fmt.Errorf("derive user PDA: %w", err)
	}
	accessPassPDA, _, err := GetAccessPassPDA(e.programID, args.ClientIP, e.signer.PublicKey())
	if err != nil {
		return nil, userPDA, fmt.Errorf("derive accesspass PDA: %w", err)
	}
	globalStatePDA, _, err := GetGlobalStatePDA(e.programID)
	if err != nil {
		return nil, userPDA, fmt.Errorf("derive globalstate PDA: %w", err)
	}
	userTunnelBlockPDA, _, err := GetUserTunnelBlockPDA(e.programID)
	if err != nil {
		return nil, userPDA, fmt.Errorf("derive user tunnel block PDA: %w", err)
	}
	mcPublisherBlockPDA, _, err := GetMulticastPublisherBlockPDA(e.programID)
	if err != nil {
		return nil, userPDA, fmt.Errorf("derive multicast publisher block PDA: %w", err)
	}
	tunnelIdsPDA, _, err := GetTunnelIdsPDA(e.programID, args.DevicePubkey, 0)
	if err != nil {
		return nil, userPDA, fmt.Errorf("derive device tunnel ids PDA: %w", err)
	}

	accounts := solana.AccountMetaSlice{
		solana.Meta(userPDA).WRITE(),
		solana.Meta(args.DevicePubkey).WRITE(),
		solana.Meta(accessPassPDA).WRITE(),
		solana.Meta(globalStatePDA).WRITE(),
		solana.Meta(userTunnelBlockPDA).WRITE(),
		solana.Meta(mcPublisherBlockPDA).WRITE(),
		solana.Meta(tunnelIdsPDA).WRITE(),
	}
	for i := uint64(0); i < uint64(args.DzPrefixCount); i++ {
		dzPrefixPDA, _, err := GetDzPrefixBlockPDA(e.programID, args.DevicePubkey, i)
		if err != nil {
			return nil, userPDA, fmt.Errorf("derive dz_prefix_block[%d] PDA: %w", i, err)
		}
		accounts = append(accounts, solana.Meta(dzPrefixPDA).WRITE())
	}
	if !args.TenantPubkey.IsZero() {
		accounts = append(accounts, solana.Meta(args.TenantPubkey).WRITE())
	}
	accounts = append(accounts,
		solana.Meta(e.signer.PublicKey()).SIGNER().WRITE(),
		solana.Meta(solana.SystemProgramID),
	)

	// CreateIbrlUser detects the optional tenant from accounts.len(). The program
	// peels a trailing Permission PDA by address before it counts, but a program
	// that predates that reads it as the tenant, so CreateIbrlUser adds it only for a
	// signer that holds a Permission account (see signerHoldsPermission).
	return &genericInstruction{
		programID: e.programID,
		accounts:  accounts,
		data:      data,
	}, userPDA, nil
}

// buildDeleteUserInstruction packs the payload for the DeleteUser variant that
// matches kind (130 to 134) and assembles the account list in the order the
// onchain processor expects:
//
//	[user, accesspass, globalstate, device,
//	 user_tunnel_block, multicast_publisher_block, device_tunnel_ids,
//	 dz_prefix_block[0..N], optional_tenant, owner, payer, system, permission]
//
// kind is the caller's stated intent, never a value read from the pass: the
// processor loads the pass itself and refuses the call if it is a different
// kind, so deriving kind from that same pass would make the refusal a no-op.
//
// `multicastPublisherCount` mirrors the Rust SDK's behavior: the onchain processor
// consumes the MulticastPublisherBlock slot unconditionally for this instruction
// family, so DeleteUser's caller passes 1 even when the user was not created as a
// publisher. Exposed as a parameter so the byte-encoding can be tested independently.
func (e *Executor) buildDeleteUserInstruction(userPubkey solana.PublicKey, user User, dzPrefixCount, multicastPublisherCount uint8, kind AccessPassKind) (solana.Instruction, error) {
	instruction, err := deleteUserInstructionFor(kind)
	if err != nil {
		return nil, err
	}
	data := []byte{instruction, dzPrefixCount, multicastPublisherCount}

	accessPassPDA, _, err := GetAccessPassPDA(e.programID, user.ClientIp, user.Owner)
	if err != nil {
		return nil, fmt.Errorf("derive accesspass PDA: %w", err)
	}
	globalStatePDA, _, err := GetGlobalStatePDA(e.programID)
	if err != nil {
		return nil, fmt.Errorf("derive globalstate PDA: %w", err)
	}
	devicePubkey := solana.PublicKeyFromBytes(user.DevicePubKey[:])
	userTunnelBlockPDA, _, err := GetUserTunnelBlockPDA(e.programID)
	if err != nil {
		return nil, fmt.Errorf("derive user tunnel block PDA: %w", err)
	}
	mcPublisherBlockPDA, _, err := GetMulticastPublisherBlockPDA(e.programID)
	if err != nil {
		return nil, fmt.Errorf("derive multicast publisher block PDA: %w", err)
	}
	tunnelIdsPDA, _, err := GetTunnelIdsPDA(e.programID, devicePubkey, 0)
	if err != nil {
		return nil, fmt.Errorf("derive device tunnel ids PDA: %w", err)
	}

	accounts := solana.AccountMetaSlice{
		solana.Meta(userPubkey).WRITE(),
		solana.Meta(accessPassPDA).WRITE(),
		solana.Meta(globalStatePDA).WRITE(),
		solana.Meta(devicePubkey).WRITE(),
		solana.Meta(userTunnelBlockPDA).WRITE(),
		solana.Meta(mcPublisherBlockPDA).WRITE(),
		solana.Meta(tunnelIdsPDA).WRITE(),
	}
	for i := uint64(0); i < uint64(dzPrefixCount); i++ {
		dzPrefixPDA, _, err := GetDzPrefixBlockPDA(e.programID, devicePubkey, i)
		if err != nil {
			return nil, fmt.Errorf("derive dz_prefix_block[%d] PDA: %w", i, err)
		}
		accounts = append(accounts, solana.Meta(dzPrefixPDA).WRITE())
	}
	var zeroPK [32]uint8
	if user.TenantPubKey != zeroPK {
		accounts = append(accounts, solana.Meta(solana.PublicKeyFromBytes(user.TenantPubKey[:])).WRITE())
	}
	accounts = append(accounts,
		solana.Meta(solana.PublicKeyFromBytes(user.Owner[:])).WRITE(),
		solana.Meta(e.signer.PublicKey()).SIGNER().WRITE(),
		solana.Meta(solana.SystemProgramID),
	)
	// The processor detects the optional tenant from the User account, not from
	// accounts.len(), and calls authorize() unless the payer owns the user.
	accounts, err = e.appendPermission(accounts)
	if err != nil {
		return nil, err
	}

	return &genericInstruction{
		programID: e.programID,
		accounts:  accounts,
		data:      data,
	}, nil
}

// UserBGPStatusUpdate holds the parameters for a single SetUserBGPStatus submission.
type UserBGPStatusUpdate struct {
	UserPubkey   solana.PublicKey
	DevicePubkey solana.PublicKey
	Status       BGPStatus
	// BgpRttNs is the smoothed BGP TCP RTT in nanoseconds, sourced from the
	// kernel via INET_DIAG on the device. 0 means no sample. Old programs that
	// predate this field ignore the trailing bytes via BorshDeserializeIncremental.
	BgpRttNs uint64
}

// SetUserBGPStatus submits a SetUserBGPStatus instruction for a single user.
// The executor's signer must be the device's metrics_publisher_pk.
func (e *Executor) SetUserBGPStatus(ctx context.Context, u UserBGPStatusUpdate) (solana.Signature, error) {
	instr := e.buildSetUserBGPStatusInstruction(u.UserPubkey, u.DevicePubkey, u.Status, u.BgpRttNs)
	sig, _, err := e.executeTransaction(ctx, []solana.Instruction{instr})
	return sig, err
}

// buildSetUserBGPStatusInstruction does not append the Permission PDA: the processor
// authorizes the payer against the device's metrics_publisher_pk, not via authorize().
func (e *Executor) buildSetUserBGPStatusInstruction(userPubkey, devicePubkey solana.PublicKey, status BGPStatus, bgpRttNs uint64) solana.Instruction {
	data := make([]byte, 10)
	data[0] = instructionSetUserBGPStatus
	data[1] = byte(status)
	binary.LittleEndian.PutUint64(data[2:], bgpRttNs)
	return &genericInstruction{
		programID: e.programID,
		accounts: solana.AccountMetaSlice{
			solana.Meta(userPubkey).WRITE(),
			solana.Meta(devicePubkey),
			solana.Meta(e.signer.PublicKey()).SIGNER().WRITE(),
			solana.Meta(solana.SystemProgramID),
		},
		data: data,
	}
}

func (e *Executor) buildSetDeviceHealthInstruction(devicePubkey, globalStatePubkey solana.PublicKey, health DeviceHealth) (solana.Instruction, error) {
	accounts, err := e.appendPermission(solana.AccountMetaSlice{
		solana.Meta(devicePubkey).WRITE(),
		solana.Meta(globalStatePubkey),
		solana.Meta(e.signer.PublicKey()).SIGNER().WRITE(),
		solana.Meta(solana.SystemProgramID),
	})
	if err != nil {
		return nil, err
	}
	return &genericInstruction{
		programID: e.programID,
		accounts:  accounts,
		data:      []byte{instructionSetDeviceHealth, byte(health)},
	}, nil
}

func (e *Executor) buildSetLinkHealthInstruction(linkPubkey, globalStatePubkey solana.PublicKey, health LinkHealth) (solana.Instruction, error) {
	accounts, err := e.appendPermission(solana.AccountMetaSlice{
		solana.Meta(linkPubkey).WRITE(),
		solana.Meta(globalStatePubkey),
		solana.Meta(e.signer.PublicKey()).SIGNER().WRITE(),
		solana.Meta(solana.SystemProgramID),
	})
	if err != nil {
		return nil, err
	}
	return &genericInstruction{
		programID: e.programID,
		accounts:  accounts,
		data:      []byte{instructionSetLinkHealth, byte(health)},
	}, nil
}

type genericInstruction struct {
	programID solana.PublicKey
	accounts  solana.AccountMetaSlice
	data      []byte
}

func (i *genericInstruction) ProgramID() solana.PublicKey {
	return i.programID
}

func (i *genericInstruction) Accounts() []*solana.AccountMeta {
	return i.accounts
}

func (i *genericInstruction) Data() ([]byte, error) {
	return i.data, nil
}

// appendPermission appends the signer's Permission PDA, read-only, as the last account of
// an instruction whose processor routes through authorize(). The PDA is derived offline
// and appended whether or not the account exists onchain: authorize() treats the payer's
// PDA while it is uninitialized (system-owned, no data, any lamports) exactly like no
// Permission account, so a signer without one is still authorized by the GlobalState
// allowlists while RequirePermissionAccounts is off.
//
// Older serviceability programs reject an uninitialized trailing PDA with
// InvalidAccountData, so the program that tolerates it must be deployed first.
// signerHoldsPermission reports whether the signer's Permission account exists
// and the program owns it. CreateIbrlUser sends the Permission PDA only in that case:
// the program reads the signer's FOUNDATION, QA and SENTINEL grants from it, and a
// signer without one, which is every ordinary user, keeps the account list that
// every program version accepts.
func (e *Executor) signerHoldsPermission(ctx context.Context) (bool, error) {
	pda, _, err := GetPermissionPDA(e.programID, e.signer.PublicKey())
	if err != nil {
		return false, fmt.Errorf("derive permission PDA: %w", err)
	}
	info, err := e.rpc.GetAccountInfo(ctx, pda)
	if errors.Is(err, solanarpc.ErrNotFound) {
		return false, nil
	}
	if err != nil {
		return false, fmt.Errorf("fetch permission account %s: %w", pda, err)
	}
	return info != nil && info.Value != nil && info.Value.Owner.Equals(e.programID), nil
}

func (e *Executor) appendPermission(accounts solana.AccountMetaSlice) (solana.AccountMetaSlice, error) {
	pda, _, err := GetPermissionPDA(e.programID, e.signer.PublicKey())
	if err != nil {
		return nil, fmt.Errorf("derive permission PDA: %w", err)
	}
	return append(accounts, solana.Meta(pda)), nil
}

func (e *Executor) executeTransaction(ctx context.Context, instructions []solana.Instruction) (solana.Signature, *solanarpc.GetTransactionResult, error) {
	if e.signer == nil {
		return solana.Signature{}, nil, ErrNoPrivateKey
	}
	if e.programID.IsZero() {
		return solana.Signature{}, nil, ErrNoProgramID
	}

	blockhashResult, err := e.rpc.GetLatestBlockhash(ctx, solanarpc.CommitmentFinalized)
	if err != nil {
		return solana.Signature{}, nil, fmt.Errorf("failed to get latest blockhash: %w", err)
	}

	tx, err := solana.NewTransaction(
		append(computeBudgetPrelude(), instructions...),
		blockhashResult.Value.Blockhash,
		solana.TransactionPayer(e.signer.PublicKey()),
	)
	if err != nil {
		return solana.Signature{}, nil, fmt.Errorf("failed to build transaction: %w", err)
	}
	if tx == nil {
		return solana.Signature{}, nil, errors.New("transaction build failed: nil result")
	}

	_, err = tx.Sign(func(key solana.PublicKey) *solana.PrivateKey {
		if key.Equals(e.signer.PublicKey()) {
			return e.signer
		}
		return nil
	})
	if err != nil {
		return solana.Signature{}, nil, fmt.Errorf("failed to sign transaction (likely missing signer): %w", err)
	}
	if len(tx.Signatures) == 0 {
		return solana.Signature{}, nil, errors.New("signed transaction appears malformed")
	}

	sig, err := e.rpc.SendTransactionWithOpts(ctx, tx, solanarpc.TransactionOpts{})
	if err != nil {
		return solana.Signature{}, nil, fmt.Errorf("failed to send transaction: %w", err)
	}

	err = e.waitForSignatureVisible(ctx, sig, e.waitForVisibleTimeout)
	if err != nil {
		return solana.Signature{}, nil, fmt.Errorf("transaction dropped or rejected before cluster saw it: %w", err)
	}

	res, err := e.waitForTransactionFinalized(ctx, sig)
	if err != nil {
		return solana.Signature{}, nil, fmt.Errorf("failed to get transaction: %w", err)
	}

	return sig, res, nil
}

// waitForAccountVisible polls GetAccountInfo until the given account is observable
// on-chain, or the deadline expires. Used post-CreateIbrlUser to give the caller a
// timestamp anchored to when the user PDA actually appears.
func (e *Executor) waitForAccountVisible(ctx context.Context, pubkey solana.PublicKey, timeout time.Duration) error {
	deadline := time.Now().Add(timeout)
	for {
		info, err := e.rpc.GetAccountInfo(ctx, pubkey)
		if err == nil && info != nil && info.Value != nil {
			return nil
		}
		if time.Now().After(deadline) {
			if err != nil {
				return fmt.Errorf("account %s not visible: %w", pubkey, err)
			}
			return fmt.Errorf("account %s not visible before deadline", pubkey)
		}
		select {
		case <-ctx.Done():
			return ctx.Err()
		case <-time.After(250 * time.Millisecond):
		}
	}
}

// waitForAccountGone polls GetAccountInfo until the given account no longer exists,
// or the deadline expires. Used post-DeleteUser to detect closure.
//
// The gagliardetto RPC client surfaces a missing account as (nil, ErrNotFound)
// rather than (&Result{Value: nil}, nil). Both shapes mean the same thing —
// closure succeeded — so both are treated as the success signal. Any other
// error is transient: retry until the deadline.
func (e *Executor) waitForAccountGone(ctx context.Context, pubkey solana.PublicKey, timeout time.Duration) error {
	deadline := time.Now().Add(timeout)
	for {
		info, err := e.rpc.GetAccountInfo(ctx, pubkey)
		if errors.Is(err, solanarpc.ErrNotFound) {
			return nil
		}
		if err == nil && (info == nil || info.Value == nil) {
			return nil
		}
		if time.Now().After(deadline) {
			if err != nil {
				return fmt.Errorf("account %s still present: %w", pubkey, err)
			}
			return fmt.Errorf("account %s still present before deadline", pubkey)
		}
		select {
		case <-ctx.Done():
			return ctx.Err()
		case <-time.After(250 * time.Millisecond):
		}
	}
}

func (e *Executor) waitForSignatureVisible(ctx context.Context, sig solana.Signature, timeout time.Duration) error {
	deadline := time.Now().Add(timeout)

	for time.Now().Before(deadline) {
		resp, err := e.rpc.GetSignatureStatuses(ctx, true, sig)
		if err != nil {
			return err
		}
		if len(resp.Value) > 0 && resp.Value[0] != nil {
			return nil
		}
		time.Sleep(250 * time.Millisecond)
	}
	return errors.New("signature not found after wait")
}

func (e *Executor) waitForTransactionFinalized(ctx context.Context, sig solana.Signature) (*solanarpc.GetTransactionResult, error) {
	e.log.Debug("--> Waiting for transaction to be finalized", "sig", sig)
	start := time.Now()
	var finalStatus *solanarpc.SignatureStatusesResult
	for {
		statusResp, err := e.rpc.GetSignatureStatuses(ctx, true, sig)
		if err != nil {
			return nil, err
		}
		if len(statusResp.Value) == 0 {
			return nil, errors.New("transaction not found")
		}
		status := statusResp.Value[0]
		if status != nil && status.ConfirmationStatus == solanarpc.ConfirmationStatusFinalized {
			e.log.Debug("--> Transaction finalized", "sig", sig, "duration", time.Since(start))
			finalStatus = status
			break
		}
		select {
		case <-ctx.Done():
			return nil, ctx.Err()
		case <-time.After(1 * time.Second):
			if time.Since(start)/time.Second%5 == 0 {
				e.log.Debug("--> Still waiting for transaction to be finalized", "sig", sig, "elapsed", time.Since(start))
			}
		}
	}

	// A finalized status carries a non-nil Err when the transaction executed
	// but the program returned an error (e.g. a doublezero-serviceability
	// validation rejection). Without this check the caller assumes success,
	// the post-confirm visibility poll hits a missing account, and the error
	// surfaces as a misleading "account not visible" timeout instead of the
	// actual program error.
	if finalStatus.Err != nil {
		return nil, fmt.Errorf("transaction finalized with error: %v", finalStatus.Err)
	}

	tx, err := e.rpc.GetTransaction(ctx, sig, &solanarpc.GetTransactionOpts{
		Encoding:   solana.EncodingBase64,
		Commitment: solanarpc.CommitmentFinalized,
	})
	if err != nil {
		return nil, err
	}
	if tx == nil || tx.Meta == nil {
		return nil, errors.New("transaction not found or missing metadata after finalization")
	}
	return tx, nil
}

// parseFailingUpdateIndex returns the position, within the instructions passed to
// executeTransaction, of the instruction that failed. The transaction reports the index among all
// its instructions, which counts the compute-budget prelude in front; a failure inside the prelude
// comes out negative.
func parseFailingUpdateIndex(err error) (int, error) {
	idx, parseErr := parseFailingInstructionIndex(err)
	if parseErr != nil {
		return idx, parseErr
	}
	return idx - len(computeBudgetPrelude()), nil
}

// parseFailingInstructionIndex extracts the failing instruction index from a Solana RPC error.
// Solana returns errors in the format: {"err": {"InstructionError": [index, errorDetails]}}
func parseFailingInstructionIndex(err error) (int, error) {
	var rpcErr *jsonrpc.RPCError
	if !errors.As(err, &rpcErr) {
		return -1, fmt.Errorf("not an RPC error: %w", ErrInstructionFailed)
	}

	data, ok := rpcErr.Data.(map[string]any)
	if !ok {
		return -1, fmt.Errorf("unexpected RPC error data type: %w", ErrInstructionFailed)
	}

	errField, ok := data["err"]
	if !ok {
		return -1, fmt.Errorf("no err field in RPC error: %w", ErrInstructionFailed)
	}

	errMap, ok := errField.(map[string]any)
	if !ok {
		return -1, fmt.Errorf("err field is not a map: %w", ErrInstructionFailed)
	}

	instructionError, ok := errMap["InstructionError"].([]any)
	if !ok || len(instructionError) < 2 {
		return -1, fmt.Errorf("no InstructionError in err: %w", ErrInstructionFailed)
	}

	// The first element is the instruction index
	switch idx := instructionError[0].(type) {
	case json.Number:
		i, err := idx.Int64()
		if err != nil {
			return -1, fmt.Errorf("failed to parse instruction index: %w", ErrInstructionFailed)
		}
		return int(i), nil
	case float64:
		return int(idx), nil
	default:
		return -1, fmt.Errorf("unexpected instruction index type %T: %w", idx, ErrInstructionFailed)
	}
}
