use starknet::ContractAddress;

/// One heads-up table. Hole cards are not stored. The deck is rebuilt from the
/// two revealed seeds, which must match the commitments made before any bet.
#[derive(Copy, Drop, Serde, Debug)]
#[dojo::model]
pub struct Table {
    #[key]
    pub id: u32,
    pub host: ContractAddress,
    pub guest: ContractAddress,
    pub spawned: bool,
    /// 0 waiting · 1 commit · 2 betting · 3 showdown · 4 over
    pub phase: u8,
    pub button: u8,
    pub turn: u8,
    /// 0 preflop · 1 flop · 2 turn · 3 river
    pub street: u8,
    pub pot: u32,
    pub stack0: u32,
    pub stack1: u32,
    pub bet0: u32,
    pub bet1: u32,
    pub current_bet: u32,
    pub min_raise: u32,
    pub acted0: bool,
    pub acted1: bool,
    pub folded0: bool,
    pub folded1: bool,
    pub all_in0: bool,
    pub all_in1: bool,
    pub commit0: felt252,
    pub commit1: felt252,
    pub seed0: u64,
    pub seed1: u64,
    pub salt0: u64,
    pub salt1: u64,
    pub shown0: bool,
    pub shown1: bool,
    pub hand_no: u32,
    /// 0 host · 1 guest · 2 split · 255 still open
    pub winner: u8,
    pub settled: bool,
    /// STRK locked by each seat. 1000 chips equal this buy-in.
    pub buy_in: u256,
    pub host_in: bool,
    pub guest_in: bool,
    pub cash0: bool,
    pub cash1: bool,
    /// Pot volume already raked, in STRK.
    pub volume: u256,
    pub host_earned: u256,
    pub dev_earned: u256,
}

/// Rules for every table. `dojo_init` writes this once.
#[derive(Copy, Drop, Serde, Debug)]
#[dojo::model]
pub struct Config {
    #[key]
    pub id: u8,
    pub spawned: bool,
    pub dev: ContractAddress,
    pub token: ContractAddress,
    pub open_fee: u256,
    pub rake_bps: u16,
    /// Share of the rake paid to the host. The rest goes to `dev`.
    pub host_share_bps: u16,
}

#[derive(Copy, Drop, Serde, Debug)]
#[dojo::model]
pub struct Counter {
    #[key]
    pub id: u8,
    pub next_id: u32,
}
