use starknet::ContractAddress;

/// A table seats at most nine players. Hole cards are not stored. The deck is
/// rebuilt from the revealed seeds, which must match the commitments made
/// before any bet.
#[derive(Copy, Drop, Serde, Debug)]
#[dojo::model]
pub struct Table {
    #[key]
    pub id: u32,
    pub host: ContractAddress,
    pub spawned: bool,
    /// 0 waiting · 1 commit · 2 betting · 3 showdown · 4 over
    pub phase: u8,
    pub button: u8,
    pub turn: u8,
    /// 0 preflop · 1 flop · 2 turn · 3 river
    pub street: u8,
    pub pot: u32,
    pub current_bet: u32,
    pub min_raise: u32,
    pub seats: u8,
    pub hand_no: u32,
    /// 0-8 winning seat · 9 split · 255 still open
    pub winner: u8,
    pub settled: bool,
    /// STRK locked by each seat. 1000 chips equal this buy-in.
    pub buy_in: u256,
    /// Pot volume already raked, in STRK.
    pub volume: u256,
    pub host_earned: u256,
    pub dev_earned: u256,
}

/// One chair. `idx` is 0-8. An empty chair has `seated` false.
#[derive(Copy, Drop, Serde, Debug)]
#[dojo::model]
pub struct Seat {
    #[key]
    pub table_id: u32,
    #[key]
    pub idx: u8,
    pub player: ContractAddress,
    pub seated: bool,
    pub stack: u32,
    pub bet: u32,
    pub put: u32,
    pub acted: bool,
    pub folded: bool,
    pub all_in: bool,
    pub locked: bool,
    pub commit: felt252,
    pub seed: u64,
    pub salt: u64,
    pub shown: bool,
    pub cashed: bool,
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
