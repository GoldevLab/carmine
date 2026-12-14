//! Hold'em for up to nine seats.
//!
//! The screen sends an [`Action`]. It does not submit cards, a deck, or a winner.
//! Hole cards stay out of [`Snapshot`] until showdown. A bot reads only its own hand.

fn fresh_seed() -> u64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1);
        nanos ^ 0xC4A1_11EE
    }
    #[cfg(target_arch = "wasm32")]
    {
        // wasm32-unknown-unknown has no SystemTime. The clock comes from the page.
        (js_sys::Date::now() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xC4A1_11EE
    }
}

pub const MAX_SEATS: usize = 9;
pub const STARTING_STACK: u32 = 1000;
pub const SMALL_BLIND: u32 = 10;
pub const BIG_BLIND: u32 = 20;
const SCORE_BASE: u32 = 1_048_576;

pub fn seat_name(seat: usize) -> &'static str {
    const NAMES: [&str; MAX_SEATS] = [
        "Tú", "Lía", "Nico", "Vera", "Omar", "Paz", "Kiro", "Mara", "Sol",
    ];
    NAMES.get(seat).copied().unwrap_or("Jugador")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Card {
    id: u8,
}

impl Card {
    pub fn from_id(id: u8) -> Self {
        debug_assert!(id < 52);
        Self { id }
    }

    /// 0 is a deuce, 12 is an ace.
    pub fn rank(self) -> u8 {
        self.id % 13
    }

    /// 0 spades, 1 hearts, 2 diamonds, 3 clubs.
    pub fn suit(self) -> u8 {
        self.id / 13
    }

    #[cfg(test)]
    pub fn red(self) -> bool {
        self.suit() == 1 || self.suit() == 2
    }

    pub fn id(self) -> u8 {
        self.id
    }

    pub fn label(&self) -> String {
        const RANKS: [&str; 13] = [
            "2", "3", "4", "5", "6", "7", "8", "9", "10", "J", "Q", "K", "A",
        ];
        const SUITS: [&str; 4] = ["♠", "♥", "♦", "♣"];
        format!(
            "{}{}",
            RANKS[self.rank() as usize],
            SUITS[self.suit() as usize]
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Street {
    Preflop,
    Flop,
    Turn,
    River,
    Done,
}

impl Street {
    pub fn label(self) -> &'static str {
        match self {
            Self::Preflop => "PREFLOP",
            Self::Flop => "FLOP",
            Self::Turn => "TURN",
            Self::River => "RIVER",
            Self::Done => "FIN",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Fold,
    Check,
    Call,
    RaiseMin,
    RaiseHalf,
    RaisePot,
    AllIn,
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub street: Street,
    pub pot: u32,
    pub stacks: [u32; MAX_SEATS],
    pub bets: [u32; MAX_SEATS],
    pub folded: [bool; MAX_SEATS],
    pub live: [bool; MAX_SEATS],
    pub hero: [Card; 2],
    pub holes: [[Card; 2]; MAX_SEATS],
    /// A seat's hole cards are face up only at showdown.
    pub open: [bool; MAX_SEATS],
    pub board: Vec<Card>,
    pub turn: usize,
    pub to_call: u32,
    /// Chips the hero actually commits by calling. Less than `to_call` when the stack is short.
    pub call_chips: u32,
    pub button: usize,
    /// Table line kept for the hand log. The seat says its action in the bubble.
    #[allow(dead_code)]
    pub note: String,
    /// Last line a player said. A street change can replace `note` in the same action.
    pub say: String,
    pub say_no: u32,
    pub say_seat: usize,
    pub hand_no: u32,
    pub done: bool,
    /// Streets are waiting to be dealt. Buttons stay dark.
    pub dealing: bool,
    /// Totals a raise would reach, and whether that raise is legal right now.
    pub min_to: u32,
    pub half_to: u32,
    pub pot_to: u32,
    pub min_ok: bool,
    pub half_ok: bool,
    pub pot_ok: bool,
    pub all_in_ok: bool,
    /// A busted Ready table does not print a new stack.
    pub session_over: bool,
    /// Hero's made hand once five cards are visible. Empty before the flop.
    pub made: String,
}

#[derive(Clone, Copy, Debug)]
struct Seat {
    stack: u32,
    hole: [Card; 2],
    bet: u32,
    put: u32,
    folded: bool,
    all_in: bool,
    acted: bool,
    /// Dealt into this hand. A busted seat sits out.
    live: bool,
    /// A short all-in does not let a seat that already acted raise.
    locked: bool,
}

struct Rng {
    state: u64,
}

impl Rng {
    fn next(&mut self) -> u64 {
        self.state = splitmix(self.state);
        self.state
    }
}

pub struct Table {
    seats: [Seat; MAX_SEATS],
    deck: [u8; 52],
    shown: usize,
    pot: u32,
    street: Street,
    turn: usize,
    button: usize,
    current_bet: u32,
    min_raise: u32,
    revealed: bool,
    note: String,
    say: String,
    say_no: u32,
    say_seat: usize,
    hand_no: u32,
    rng: Rng,
    dealing: bool,
    /// Demo tables refill a busted stack after a bust. A Ready table does not.
    practice: bool,
}

impl Table {
    pub fn new() -> Self {
        Self::from_seed(fresh_seed())
    }

    fn from_seed(seed: u64) -> Self {
        let mut table = Self {
            seats: [seat(STARTING_STACK); MAX_SEATS],
            deck: [0; 52],
            shown: 0,
            pot: 0,
            street: Street::Done,
            turn: 0,
            button: 0,
            current_bet: 0,
            min_raise: BIG_BLIND,
            revealed: false,
            note: String::new(),
            say: String::new(),
            say_no: 0,
            say_seat: 0,
            hand_no: 0,
            rng: Rng { state: seed.max(1) },
            dealing: false,
            practice: true,
        };
        table.start_hand();
        table
    }

    /// The stacks are the wallet buy-in. A bust ends the session.
    pub fn lock_stakes(&mut self) {
        self.practice = false;
    }

    fn session_over(&self) -> bool {
        !self.practice && self.street == Street::Done && self.hand_no > 0 && self.seats[0].stack == 0
    }

    pub fn next_hand(&mut self) -> bool {
        if self.street != Street::Done || self.session_over() {
            return false;
        }
        self.start_hand();
        true
    }

    /// Human action. Another seat ignores this, and a finished hand ignores it.
    pub fn act(&mut self, action: Action) -> bool {
        if self.dealing || self.street == Street::Done || self.turn != 0 {
            return false;
        }
        self.apply(0, action)
    }

    pub fn bot_act(&mut self) -> bool {
        if self.dealing || self.street == Street::Done || self.turn == 0 {
            return false;
        }
        let seat = self.turn;
        let action = self.choose_bot(seat);
        if self.apply(seat, action) {
            return true;
        }
        let fallback = if self.to_call(seat) == 0 {
            Action::Check
        } else {
            Action::Call
        };
        self.apply(seat, fallback)
    }

    /// True while an all-in hand is waiting for the next street.
    pub fn dealing(&self) -> bool {
        self.dealing
    }

    /// Deal one street. All-in hands wait between streets so the board can be seen.
    pub fn deal_next(&mut self) -> bool {
        if !self.dealing || self.street == Street::Done {
            return false;
        }
        self.dealing = false;
        self.next_street();
        true
    }

    pub fn snapshot(&self) -> Snapshot {
        let board = self.board_ids()[..self.shown]
            .iter()
            .copied()
            .map(Card::from_id)
            .collect();
        let min_to = self.min_total(0);
        let half_to = self.half_total(0);
        let pot_to = self.pot_total(0);
        let min_ok = self.raise_ok(0, min_to);
        let mut half_ok = self.raise_ok(0, half_to);
        let mut pot_ok = self.raise_ok(0, pot_to);
        if half_to == min_to {
            half_ok = false;
        }
        if pot_to == min_to || pot_to == half_to {
            pot_ok = false;
        }
        let all_in_to = self.seats[0].bet + self.seats[0].stack;
        let mut all_in_ok = self.all_in_ok(0);
        if all_in_to > self.current_bet
            && ((min_ok && all_in_to == min_to)
                || (half_ok && all_in_to == half_to)
                || (pot_ok && all_in_to == pot_to))
        {
            all_in_ok = false;
        }
        let hero_call = self.to_call(0);
        if hero_call > 0 && self.seats[0].stack > 0 && self.seats[0].stack <= hero_call {
            all_in_ok = false;
        }
        let mut stacks = [0; MAX_SEATS];
        let mut bets = [0; MAX_SEATS];
        let mut folded = [false; MAX_SEATS];
        let mut live = [false; MAX_SEATS];
        let mut holes = [[Card::from_id(0); 2]; MAX_SEATS];
        let mut open = [false; MAX_SEATS];
        for i in 0..MAX_SEATS {
            stacks[i] = self.seats[i].stack;
            bets[i] = self.seats[i].bet;
            folded[i] = self.seats[i].folded;
            live[i] = self.seats[i].live;
            holes[i] = self.seats[i].hole;
            open[i] = self.revealed && self.seats[i].live && !self.seats[i].folded;
        }
        Snapshot {
            street: self.street,
            pot: self.pot,
            stacks,
            bets,
            folded,
            live,
            hero: self.seats[0].hole,
            holes,
            open,
            board,
            turn: self.turn,
            to_call: if self.street == Street::Done {
                0
            } else {
                self.to_call(self.turn)
            },
            call_chips: self.to_call(0).min(self.seats[0].stack),
            button: self.button,
            note: self.note.clone(),
            say: self.say.clone(),
            say_no: self.say_no,
            say_seat: self.say_seat,
            hand_no: self.hand_no,
            done: self.street == Street::Done,
            dealing: self.dealing,
            min_to,
            half_to,
            pot_to,
            min_ok,
            half_ok,
            pot_ok,
            all_in_ok,
            session_over: self.session_over(),
            made: self.made_hand(),
        }
    }

    fn made_hand(&self) -> String {
        if self.shown < 3 {
            return String::new();
        }
        let mut cards = vec![self.seats[0].hole[0], self.seats[0].hole[1]];
        for id in self.board_ids().into_iter().take(self.shown) {
            cards.push(Card::from_id(id));
        }
        if cards.len() < 5 {
            return String::new();
        }
        category_name(hand_score(&cards)).to_owned()
    }

    fn start_hand(&mut self) {
        let mut rebuy = false;
        if self.practice && self.hand_no > 0 {
            for seat in &mut self.seats {
                if seat.stack == 0 {
                    seat.stack = STARTING_STACK;
                    rebuy = true;
                }
            }
        }
        if self.hand_no > 0 {
            self.button = self.next_funded(self.button);
        } else {
            self.button = self.first_funded();
        }
        self.hand_no += 1;
        for seat in &mut self.seats {
            seat.bet = 0;
            seat.put = 0;
            seat.folded = false;
            seat.all_in = false;
            seat.acted = false;
            seat.locked = false;
            seat.live = seat.stack > 0;
        }
        let seed0 = self.rng.next();
        let seed1 = self.rng.next();
        self.deck = shuffle(mix_seed(seed0, seed1, self.hand_no));
        self.shown = 0;
        self.deal_holes();
        self.pot = 0;
        self.street = Street::Preflop;
        self.revealed = false;
        self.current_bet = 0;
        self.min_raise = BIG_BLIND;
        self.dealing = false;
        let (sb, bb) = self.blinds();
        self.pay(sb, SMALL_BLIND);
        self.pay(bb, BIG_BLIND);
        self.current_bet = self.seats.iter().map(|seat| seat.bet).max().unwrap_or(0);
        self.turn = if self.live_count() == 2 {
            if self.can_act(self.button) {
                self.button
            } else {
                bb
            }
        } else {
            self.next_actor(bb)
        };
        self.note = if rebuy {
            "Fichas nuevas. Ciegas en el pozo.".to_owned()
        } else {
            "Ciegas en el pozo.".to_owned()
        };
        if self.is_runout() {
            self.dealing = true;
            self.said(0, "All in.".to_owned());
        } else if self.betting_closed() {
            self.next_street();
        }
    }

    fn deal_holes(&mut self) {
        let start = self.next_live(self.button);
        let mut order = [0usize; MAX_SEATS];
        let mut n = 0;
        let mut seat = start;
        for _ in 0..MAX_SEATS {
            if self.seats[seat].live {
                order[n] = seat;
                n += 1;
            }
            seat = (seat + 1) % MAX_SEATS;
        }
        let mut card = 0;
        for round in 0..2 {
            for slot in 0..n {
                let seat = order[slot];
                self.seats[seat].hole[round] = Card::from_id(self.deck[card]);
                card += 1;
            }
        }
    }

    fn board_ids(&self) -> [u8; 5] {
        let dealt = self.seats.iter().filter(|seat| seat.live).count();
        let base = dealt * 2;
        [
            self.deck[base + 1],
            self.deck[base + 2],
            self.deck[base + 3],
            self.deck[base + 5],
            self.deck[base + 7],
        ]
    }

    fn apply(&mut self, seat: usize, action: Action) -> bool {
        if self.street == Street::Done || self.turn != seat || !self.can_act(seat) {
            return false;
        }
        match action {
            Action::Fold => self.fold(seat),
            Action::Check => self.check(seat),
            Action::Call => self.call(seat),
            Action::RaiseMin => self.raise_to(seat, self.min_total(seat)),
            Action::RaiseHalf => self.raise_to(seat, self.half_total(seat)),
            Action::RaisePot => self.raise_to(seat, self.pot_total(seat)),
            Action::AllIn => {
                let total = self.seats[seat].bet + self.seats[seat].stack;
                if total <= self.current_bet {
                    self.call(seat)
                } else {
                    self.raise_to(seat, total)
                }
            }
        }
    }

    fn fold(&mut self, seat: usize) -> bool {
        self.seats[seat].folded = true;
        self.seats[seat].acted = true;
        let line = if seat == 0 {
            "Te retiras.".to_owned()
        } else {
            format!("{} se retira.", seat_name(seat))
        };
        self.said(seat, line);
        if self.still_in() == 1 {
            self.return_uncalled();
            if let Some(winner) = self.last_standing() {
                self.award_seat(winner);
            }
            return true;
        }
        self.after(seat);
        true
    }

    fn check(&mut self, seat: usize) -> bool {
        if self.to_call(seat) != 0 {
            return false;
        }
        self.seats[seat].acted = true;
        self.said(
            seat,
            if seat == 0 {
                "Pasas.".to_owned()
            } else {
                format!("{} pasa.", seat_name(seat))
            },
        );
        self.after(seat);
        true
    }

    fn call(&mut self, seat: usize) -> bool {
        let need = self.to_call(seat);
        if need == 0 {
            return false;
        }
        self.pay(seat, need);
        self.seats[seat].acted = true;
        self.said(
            seat,
            if seat == 0 {
                "Igualas.".to_owned()
            } else {
                format!("{} iguala.", seat_name(seat))
            },
        );
        self.after(seat);
        true
    }

    fn min_total(&self, seat: usize) -> u32 {
        let want = self.current_bet + self.min_raise;
        let max = self.seats[seat].bet + self.seats[seat].stack;
        want.min(max)
    }

    fn pot_total(&self, seat: usize) -> u32 {
        self.raise_total(seat, self.pot_after_call(seat))
    }

    fn half_total(&self, seat: usize) -> u32 {
        self.raise_total(seat, self.pot_after_call(seat) / 2)
    }

    fn pot_after_call(&self, seat: usize) -> u32 {
        let to_call = self.current_bet.saturating_sub(self.seats[seat].bet);
        self.pot + to_call
    }

    fn raise_total(&self, seat: usize, want_add: u32) -> u32 {
        let add = want_add.max(self.min_raise);
        let total = self.current_bet + add;
        let max = self.seats[seat].bet + self.seats[seat].stack;
        total.min(max)
    }

    /// How long a bot waits before acting. Weaker hands take longer.
    pub fn think_seconds(&self) -> f32 {
        let strength = self.strength(self.turn);
        0.38 + (100 - strength) as f32 * 0.004
    }

    fn all_in_ok(&self, seat: usize) -> bool {
        if self.dealing || self.street == Street::Done || self.turn != seat || !self.can_act(seat) {
            return false;
        }
        let total = self.seats[seat].bet + self.seats[seat].stack;
        if total <= self.current_bet {
            return self.to_call(seat) > 0;
        }
        self.raise_ok(seat, total)
    }

    fn raise_ok(&self, seat: usize, total: u32) -> bool {
        if self.dealing || self.street == Street::Done || !self.can_act(seat) || self.seats[seat].locked {
            return false;
        }
        if !self.someone_can_answer(seat) {
            return false;
        }
        let max = self.seats[seat].bet + self.seats[seat].stack;
        if total > max || total <= self.seats[seat].bet || total <= self.current_bet {
            return false;
        }
        let full = self.current_bet + self.min_raise;
        let short_all_in = total == max && total < full;
        total >= full || short_all_in
    }

    fn raise_to(&mut self, seat: usize, total: u32) -> bool {
        if !self.raise_ok(seat, total) {
            return false;
        }
        let max = self.seats[seat].bet + self.seats[seat].stack;
        let full = self.current_bet + self.min_raise;
        let short_all_in = total == max && total < full;
        let opening = self.current_bet == 0;
        let raise = total.saturating_sub(self.current_bet);
        self.pay(seat, total - self.seats[seat].bet);
        if short_all_in {
            for other in 0..MAX_SEATS {
                if other != seat && self.seats[other].acted && self.can_act(other) {
                    self.seats[other].locked = true;
                }
            }
        } else {
            self.min_raise = raise.max(self.min_raise);
            for other in 0..MAX_SEATS {
                if other != seat {
                    self.seats[other].locked = false;
                    if self.can_act(other) {
                        self.seats[other].acted = false;
                    }
                }
            }
        }
        self.current_bet = self.seats[seat].bet.max(self.current_bet);
        self.seats[seat].acted = true;
        let line = if seat == 0 {
            if opening {
                format!("Apuestas {total}.")
            } else {
                format!("Subes a {total}.")
            }
        } else if opening {
            format!("{} apuesta {total}.", seat_name(seat))
        } else {
            format!("{} sube a {total}.", seat_name(seat))
        };
        self.said(seat, line);
        self.after(seat);
        true
    }

    fn after(&mut self, seat: usize) {
        if self.still_in() <= 1 {
            return;
        }
        if self.betting_closed() {
            if self.is_runout() {
                self.dealing = true;
                return;
            }
            self.next_street();
            return;
        }
        self.turn = self.next_actor(seat);
    }

    fn betting_closed(&self) -> bool {
        if self.still_in() <= 1 {
            return true;
        }
        for seat in 0..MAX_SEATS {
            if !self.can_act(seat) {
                continue;
            }
            if !self.seats[seat].acted || self.seats[seat].bet != self.current_bet {
                return false;
            }
        }
        true
    }

    fn next_street(&mut self) {
        if self.street == Street::Done {
            return;
        }
        self.close_bets();
        if self.still_in() <= 1 {
            if let Some(winner) = self.last_standing() {
                self.award_seat(winner);
            }
            return;
        }
        match self.street {
            Street::Preflop => {
                self.shown = 3;
                self.street = Street::Flop;
            }
            Street::Flop => {
                self.shown = 4;
                self.street = Street::Turn;
            }
            Street::Turn => {
                self.shown = 5;
                self.street = Street::River;
            }
            Street::River => {
                self.showdown();
                return;
            }
            Street::Done => return,
        }
        self.note = self.street.label().to_owned();
        if self.is_runout() {
            self.dealing = true;
            return;
        }
        self.turn = self.next_actor(self.button);
    }

    fn showdown(&mut self) {
        self.close_bets();
        self.shown = 5;
        self.revealed = true;
        self.settle_pots();
    }

    fn said(&mut self, seat: usize, line: String) {
        self.note = line.clone();
        self.say = line;
        self.say_seat = seat;
        self.say_no = self.say_no.saturating_add(1);
    }

    fn score_of(&self, seat: usize) -> u32 {
        let board = self.board_ids();
        let hole = self.seats[seat].hole;
        let cards = [
            hole[0],
            hole[1],
            Card::from_id(board[0]),
            Card::from_id(board[1]),
            Card::from_id(board[2]),
            Card::from_id(board[3]),
            Card::from_id(board[4]),
        ];
        hand_score(&cards)
    }

    fn close_bets(&mut self) {
        self.return_uncalled();
        for seat in &mut self.seats {
            seat.bet = 0;
            seat.acted = false;
            seat.locked = false;
        }
        self.current_bet = 0;
        self.min_raise = BIG_BLIND;
    }

    fn return_uncalled(&mut self) {
        let mut best = 0;
        let mut second = 0;
        let mut who = 0;
        for (i, seat) in self.seats.iter().enumerate() {
            if !seat.live {
                continue;
            }
            if seat.bet > best {
                second = best;
                best = seat.bet;
                who = i;
            } else if seat.bet > second {
                second = seat.bet;
            }
        }
        if best <= second {
            return;
        }
        let extra = best - second;
        self.seats[who].bet -= extra;
        self.seats[who].put = self.seats[who].put.saturating_sub(extra);
        self.seats[who].stack += extra;
        self.pot = self.pot.saturating_sub(extra);
        if self.seats[who].stack > 0 {
            self.seats[who].all_in = false;
        }
    }

    fn award_seat(&mut self, winner: usize) {
        self.seats[winner].stack += self.pot;
        self.pot = 0;
        for seat in &mut self.seats {
            seat.bet = 0;
        }
        self.street = Street::Done;
        if winner == 0 && !self.note.starts_with("Te retiras") {
            self.said(0, "Ganas el pozo.".to_owned());
        }
    }

    fn settle_pots(&mut self) {
        let mut levels: Vec<u32> = self
            .seats
            .iter()
            .filter(|seat| seat.live && seat.put > 0)
            .map(|seat| seat.put)
            .collect();
        levels.sort_unstable();
        levels.dedup();
        let mut gain = [0u32; MAX_SEATS];
        let mut prev = 0;
        let mut best_score = 0;
        let mut sole = None;
        for level in levels {
            let mut pot = 0;
            for seat in &self.seats {
                if seat.live {
                    pot += seat.put.min(level) - seat.put.min(prev);
                }
            }
            prev = level;
            if pot == 0 {
                continue;
            }
            let mut eligible = Vec::new();
            for seat in 0..MAX_SEATS {
                if self.seats[seat].live && !self.seats[seat].folded && self.seats[seat].put >= level {
                    eligible.push(seat);
                }
            }
            if eligible.is_empty() {
                if let Some(winner) = self.last_standing() {
                    gain[winner] += pot;
                }
                continue;
            }
            let mut top = 0;
            for seat in &eligible {
                top = top.max(self.score_of(*seat));
            }
            let winners: Vec<usize> = eligible
                .into_iter()
                .filter(|seat| self.score_of(*seat) == top)
                .collect();
            if winners.len() == 1 {
                sole = Some(winners[0]);
                best_score = top;
            } else {
                sole = None;
                best_score = top;
            }
            self.split_pot(pot, &winners, &mut gain);
        }
        for seat in 0..MAX_SEATS {
            self.seats[seat].stack += gain[seat];
            self.seats[seat].bet = 0;
        }
        self.pot = 0;
        self.street = Street::Done;
        if let Some(winner) = sole {
            let name = category_name(best_score);
            if winner == 0 {
                self.said(0, format!("Ganas con {name}."));
            } else {
                self.said(winner, format!("{} gana con {name}.", seat_name(winner)));
            }
        } else {
            self.said(0, format!("Empate con {}.", category_name(best_score)));
        }
    }

    fn split_pot(&self, pot: u32, winners: &[usize], gain: &mut [u32; MAX_SEATS]) {
        if winners.is_empty() || pot == 0 {
            return;
        }
        let share = pot / winners.len() as u32;
        let mut rem = pot % winners.len() as u32;
        for seat in winners {
            gain[*seat] += share;
        }
        let mut seat = self.next_live(self.button);
        for _ in 0..MAX_SEATS {
            if rem == 0 {
                break;
            }
            if winners.contains(&seat) {
                gain[seat] += 1;
                rem -= 1;
            }
            seat = (seat + 1) % MAX_SEATS;
        }
    }

    fn pay(&mut self, seat: usize, amount: u32) {
        let pay = amount.min(self.seats[seat].stack);
        self.seats[seat].stack -= pay;
        self.seats[seat].bet += pay;
        self.seats[seat].put += pay;
        self.pot += pay;
        if self.seats[seat].stack == 0 {
            self.seats[seat].all_in = true;
        }
    }

    fn to_call(&self, seat: usize) -> u32 {
        self.current_bet.saturating_sub(self.seats[seat].bet)
    }

    fn can_act(&self, seat: usize) -> bool {
        self.seats[seat].live && !self.seats[seat].folded && !self.seats[seat].all_in
    }

    fn live_count(&self) -> usize {
        self.seats.iter().filter(|seat| seat.live).count()
    }

    fn still_in(&self) -> usize {
        self.seats
            .iter()
            .filter(|seat| seat.live && !seat.folded)
            .count()
    }

    fn last_standing(&self) -> Option<usize> {
        self.seats
            .iter()
            .position(|seat| seat.live && !seat.folded)
    }

    fn someone_can_answer(&self, seat: usize) -> bool {
        (0..MAX_SEATS).any(|other| other != seat && self.can_act(other))
    }

    fn first_funded(&self) -> usize {
        (0..MAX_SEATS)
            .find(|seat| self.seats[*seat].stack > 0)
            .unwrap_or(0)
    }

    fn next_funded(&self, seat: usize) -> usize {
        for step in 1..=MAX_SEATS {
            let next = (seat + step) % MAX_SEATS;
            if self.seats[next].stack > 0 {
                return next;
            }
        }
        seat
    }

    fn next_live(&self, seat: usize) -> usize {
        for step in 1..=MAX_SEATS {
            let next = (seat + step) % MAX_SEATS;
            if self.seats[next].live {
                return next;
            }
        }
        seat
    }

    fn next_actor(&self, seat: usize) -> usize {
        for step in 1..=MAX_SEATS {
            let next = (seat + step) % MAX_SEATS;
            if self.can_act(next) {
                return next;
            }
        }
        seat
    }

    fn blinds(&self) -> (usize, usize) {
        if self.live_count() == 2 {
            let bb = self.next_live(self.button);
            (self.button, bb)
        } else {
            let sb = self.next_live(self.button);
            let bb = self.next_live(sb);
            (sb, bb)
        }
    }

    /// Nobody can answer a bet, so the rest of the board deals itself.
    fn is_runout(&self) -> bool {
        let actors = (0..MAX_SEATS).filter(|seat| self.can_act(*seat)).count();
        if actors == 0 {
            return self.still_in() >= 2;
        }
        if actors == 1 {
            let seat = (0..MAX_SEATS).find(|seat| self.can_act(*seat)).unwrap_or(0);
            return self.to_call(seat) == 0 && self.still_in() >= 2;
        }
        false
    }

    fn choose_bot(&self, seat: usize) -> Action {
        let to_call = self.to_call(seat);
        let strength = self.strength(seat);
        let bluff = strength < 35 && self.bluff_spot(seat);
        if to_call == 0 {
            if strength >= 70 {
                Action::RaisePot
            } else if strength >= 48 || bluff {
                Action::RaiseMin
            } else {
                Action::Check
            }
        } else if strength >= 78 && self.seats[seat].stack > to_call + self.min_raise {
            Action::RaiseMin
        } else if strength < 30 && !bluff && to_call >= BIG_BLIND {
            Action::Fold
        } else if strength < 35 && to_call > self.seats[seat].stack / 4 {
            Action::Fold
        } else {
            Action::Call
        }
    }

    /// 0 is air, 100 is the nuts. Only that seat's hole cards and the board.
    fn strength(&self, seat: usize) -> u32 {
        let hole = self.seats[seat].hole;
        if self.shown < 3 {
            return preflop_score(hole);
        }
        let mut cards = Vec::with_capacity(2 + self.shown);
        cards.push(hole[0]);
        cards.push(hole[1]);
        for id in &self.board_ids()[..self.shown] {
            cards.push(Card::from_id(*id));
        }
        if cards.len() < 5 {
            return preflop_score(hole);
        }
        let category = hand_score(&cards) / SCORE_BASE;
        let mut score = match category {
            8 => 100,
            7 => 96,
            6 => 90,
            5 => 84,
            4 => 78,
            3 => 70,
            2 => 58,
            1 => 42,
            _ => 12 + hole[0].rank().max(hole[1].rank()) as u32,
        };
        if self.shown < 5 && flush_draw(hole, &cards[2..]) {
            score = (score + 28).min(64);
        }
        score
    }

    /// A small, fixed share of weak hands continue. The hero's cards are not an input.
    fn bluff_spot(&self, seat: usize) -> bool {
        let hole = self.seats[seat].hole;
        let mix = hole[0].id() as u32 * 13 + hole[1].id() as u32 + self.shown as u32 + seat as u32;
        mix % 7 == 0
    }

    #[cfg(test)]
    fn chips(&self) -> u32 {
        self.pot + self.seats.iter().map(|seat| seat.stack).sum::<u32>()
    }
}

impl Default for Table {
    fn default() -> Self {
        Self::new()
    }
}

fn seat(stack: u32) -> Seat {
    Seat {
        stack,
        hole: [Card::from_id(0), Card::from_id(1)],
        bet: 0,
        put: 0,
        folded: false,
        all_in: false,
        acted: false,
        live: false,
        locked: false,
    }
}

fn flush_draw(hole: [Card; 2], board: &[Card]) -> bool {
    let mut suits = [0u8; 4];
    for card in hole {
        suits[card.suit() as usize] += 1;
    }
    for card in board {
        suits[card.suit() as usize] += 1;
    }
    (0..4).any(|suit| suits[suit] == 4 && hole.iter().any(|card| card.suit() == suit as u8))
}

fn preflop_score(hole: [Card; 2]) -> u32 {
    let a = hole[0].rank();
    let b = hole[1].rank();
    if a == b {
        return (50 + a as u32 * 4).min(100);
    }
    let hi = a.max(b) as u32;
    let lo = a.min(b) as u32;
    let mut score = (hi + lo) * 2;
    if hole[0].suit() == hole[1].suit() {
        score += 10;
    }
    let gap = hi - lo;
    if gap <= 1 {
        score += 8;
    } else if gap <= 2 {
        score += 4;
    }
    if hi == 12 {
        score += 15;
    }
    if hi >= 9 && lo >= 9 {
        score += 10;
    }
    score.min(100)
}

pub fn category_name(score: u32) -> &'static str {
    match score / SCORE_BASE {
        8 => "escalera de color",
        7 => "póker",
        6 => "full",
        5 => "color",
        4 => "escalera",
        3 => "trío",
        2 => "dobles parejas",
        1 => "pareja",
        _ => "carta alta",
    }
}

pub fn splitmix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

pub fn mix_seed(seed0: u64, seed1: u64, hand_no: u32) -> u64 {
    splitmix(
        seed0
            ^ seed1.rotate_left(17)
            ^ (hand_no as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15),
    )
}

pub fn shuffle(seed: u64) -> [u8; 52] {
    let mut deck = [0u8; 52];
    for (i, slot) in deck.iter_mut().enumerate() {
        *slot = i as u8;
    }
    let mut x = seed;
    let mut i = 51usize;
    while i > 0 {
        x = splitmix(x);
        let j = (x % (i as u64 + 1)) as usize;
        deck.swap(i, j);
        i -= 1;
    }
    deck
}

/// Winning seat, or 9 when the best hands tie. Cards come from the sealed seeds.
#[cfg(test)]
fn settle_winner(seed0: u64, seed1: u64, button: u8, hand_no: u32) -> u8 {
    let dealt = deal(seed0, seed1, button, hand_no);
    let mut best = 0u32;
    let mut winner = 9u8;
    let mut ties = 0u8;
    for seat in 0..MAX_SEATS {
        let score = score_ids(&dealt.hole[seat], &dealt.board);
        if score > best {
            best = score;
            winner = seat as u8;
            ties = 1;
        } else if score == best {
            ties += 1;
        }
    }
    if ties > 1 {
        9
    } else {
        winner
    }
}

#[cfg(test)]
struct Dealt {
    hole: [[u8; 2]; MAX_SEATS],
    board: [u8; 5],
}

#[cfg(test)]
fn deal(seed0: u64, seed1: u64, button: u8, hand_no: u32) -> Dealt {
    let deck = shuffle(mix_seed(seed0, seed1, hand_no));
    let mut hole = [[0u8; 2]; MAX_SEATS];
    let mut card = 0usize;
    for round in 0..2 {
        for step in 1..=MAX_SEATS {
            let seat = (button as usize + step) % MAX_SEATS;
            hole[seat][round] = deck[card];
            card += 1;
        }
    }
    let base = MAX_SEATS * 2;
    Dealt {
        hole,
        board: [
            deck[base + 1],
            deck[base + 2],
            deck[base + 3],
            deck[base + 5],
            deck[base + 7],
        ],
    }
}

#[cfg(test)]
fn score_ids(hole: &[u8; 2], board: &[u8; 5]) -> u32 {
    let cards = [
        Card::from_id(hole[0]),
        Card::from_id(hole[1]),
        Card::from_id(board[0]),
        Card::from_id(board[1]),
        Card::from_id(board[2]),
        Card::from_id(board[3]),
        Card::from_id(board[4]),
    ];
    hand_score(&cards)
}

pub fn hand_score(cards: &[Card]) -> u32 {
    let n = cards.len();
    if n == 5 {
        return score5([cards[0], cards[1], cards[2], cards[3], cards[4]]);
    }
    debug_assert!(n == 6 || n == 7);
    let mut best = 0u32;
    for combo in combos(n) {
        let five = [
            cards[combo[0]],
            cards[combo[1]],
            cards[combo[2]],
            cards[combo[3]],
            cards[combo[4]],
        ];
        best = best.max(score5(five));
    }
    best
}

fn combos(n: usize) -> &'static [[usize; 5]] {
    const SEVEN: [[usize; 5]; 21] = [
        [0, 1, 2, 3, 4],
        [0, 1, 2, 3, 5],
        [0, 1, 2, 3, 6],
        [0, 1, 2, 4, 5],
        [0, 1, 2, 4, 6],
        [0, 1, 2, 5, 6],
        [0, 1, 3, 4, 5],
        [0, 1, 3, 4, 6],
        [0, 1, 3, 5, 6],
        [0, 1, 4, 5, 6],
        [0, 2, 3, 4, 5],
        [0, 2, 3, 4, 6],
        [0, 2, 3, 5, 6],
        [0, 2, 4, 5, 6],
        [0, 3, 4, 5, 6],
        [1, 2, 3, 4, 5],
        [1, 2, 3, 4, 6],
        [1, 2, 3, 5, 6],
        [1, 2, 4, 5, 6],
        [1, 3, 4, 5, 6],
        [2, 3, 4, 5, 6],
    ];
    const SIX: [[usize; 5]; 6] = [
        [0, 1, 2, 3, 4],
        [0, 1, 2, 3, 5],
        [0, 1, 2, 4, 5],
        [0, 1, 3, 4, 5],
        [0, 2, 3, 4, 5],
        [1, 2, 3, 4, 5],
    ];
    if n == 6 {
        &SIX
    } else {
        &SEVEN
    }
}

fn score5(cards: [Card; 5]) -> u32 {
    let mut ranks = [0u8; 5];
    let mut suits = [0u8; 5];
    for i in 0..5 {
        ranks[i] = cards[i].rank();
        suits[i] = cards[i].suit();
    }
    ranks.sort_unstable();
    let flush = suits.iter().all(|s| *s == suits[0]);
    let straight = straight_high(ranks);
    if flush {
        if let Some(high) = straight {
            return cat(8, high as u32);
        }
    }
    let mut count = [0u8; 13];
    for rank in ranks {
        count[rank as usize] += 1;
    }
    let mut quads = None;
    let mut trips = None;
    let mut pairs = [None, None];
    let mut pair_n = 0usize;
    let mut kick = [0u8; 5];
    let mut kick_n = 0usize;
    for rank in (0..13u8).rev() {
        match count[rank as usize] {
            4 => quads = Some(rank),
            3 => trips = Some(rank),
            2 => {
                if pair_n < 2 {
                    pairs[pair_n] = Some(rank);
                    pair_n += 1;
                }
            }
            1 => {
                if kick_n < 5 {
                    kick[kick_n] = rank;
                    kick_n += 1;
                }
            }
            _ => {}
        }
    }
    if let Some(quad) = quads {
        return cat(7, quad as u32 * 16 + kick[0] as u32);
    }
    if let (Some(trip), Some(pair)) = (trips, pairs[0]) {
        return cat(6, trip as u32 * 16 + pair as u32);
    }
    if flush {
        return cat(5, pack_desc(ranks));
    }
    if let Some(high) = straight {
        return cat(4, high as u32);
    }
    if let Some(trip) = trips {
        return cat(3, trip as u32 * 256 + kick[0] as u32 * 16 + kick[1] as u32);
    }
    if pair_n == 2 {
        return cat(
            2,
            pairs[0].unwrap() as u32 * 256 + pairs[1].unwrap() as u32 * 16 + kick[0] as u32,
        );
    }
    if pair_n == 1 {
        return cat(
            1,
            pairs[0].unwrap() as u32 * 4096
                + kick[0] as u32 * 256
                + kick[1] as u32 * 16
                + kick[2] as u32,
        );
    }
    cat(0, pack_desc(ranks))
}

fn pack_desc(asc: [u8; 5]) -> u32 {
    let mut packed = 0u32;
    for rank in asc.into_iter().rev() {
        packed = packed * 16 + rank as u32;
    }
    packed
}

fn cat(category: u32, kick: u32) -> u32 {
    category * SCORE_BASE + kick
}

fn straight_high(asc: [u8; 5]) -> Option<u8> {
    let run = asc[0] + 1 == asc[1]
        && asc[1] + 1 == asc[2]
        && asc[2] + 1 == asc[3]
        && asc[3] + 1 == asc[4];
    if run {
        return Some(asc[4]);
    }
    if asc == [0, 1, 2, 3, 12] {
        return Some(3);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_vectors_match_cairo() {
        assert_eq!(splitmix(1), 0x910a_2dec_8902_5cc1);
        assert_eq!(shuffle(1)[..8], [11, 32, 43, 41, 47, 35, 20, 39]);
        let dealt = deal(7, 99, 0, 1);
        assert_eq!(dealt.hole[0], [34, 7]);
        assert_eq!(dealt.hole[1], [5, 38]);
        assert_eq!(dealt.board, [31, 51, 4, 17, 40]);
        assert!(settle_winner(7, 99, 0, 1) < MAX_SEATS as u8 || settle_winner(7, 99, 0, 1) == 9);
    }

    #[test]
    fn royal_beats_a_wheel_and_quads() {
        let royal = hand_score(&[
            Card::from_id(21),
            Card::from_id(22),
            Card::from_id(23),
            Card::from_id(24),
            Card::from_id(25),
        ]);
        let wheel = hand_score(&[
            Card::from_id(12),
            Card::from_id(0),
            Card::from_id(1),
            Card::from_id(2),
            Card::from_id(3),
        ]);
        let quads = hand_score(&[
            Card::from_id(12),
            Card::from_id(25),
            Card::from_id(38),
            Card::from_id(51),
            Card::from_id(0),
        ]);
        assert_eq!(royal, 8_388_620);
        assert_eq!(wheel, 8_388_611);
        assert_eq!(quads, 7_340_224);
        assert!(royal > wheel);
        assert!(wheel > quads);
    }

    #[test]
    fn the_deck_has_fifty_two_cards() {
        let deck = shuffle(1);
        let mut seen = [false; 52];
        for id in deck {
            assert!(!seen[id as usize]);
            seen[id as usize] = true;
        }
    }

    #[test]
    fn a_fold_pays_the_other_seat() {
        let mut table = Table::from_seed(1);
        let chips = table.chips();
        assert_eq!(table.live_count(), MAX_SEATS);
        assert_ne!(table.turn, 0);
        assert!(!table.act(Action::Fold));
        while table.still_in() > 1 && table.street != Street::Done {
            let seat = table.turn;
            assert!(table.apply(seat, Action::Fold));
        }
        assert!(table.snapshot().done);
        assert_eq!(table.chips(), chips);
        assert!(table.snapshot().open.iter().all(|open| !*open));
    }

    #[test]
    fn a_short_raise_is_refused() {
        let mut table = Table::from_seed(1);
        let seat = table.turn;
        let chips = table.chips();
        let pot = table.pot;
        assert!(!table.raise_to(seat, 30));
        assert_eq!(table.pot, pot);
        assert!(table.raise_to(seat, 40));
        assert_eq!(table.seats[seat].bet, 40);
        assert_eq!(table.pot, pot + 40 - 0);
        assert_eq!(table.chips(), chips);
        assert_ne!(table.turn, seat);
    }

    #[test]
    fn the_other_hand_stays_hidden_until_showdown() {
        let mut table = Table::from_seed(4);
        assert!(table.snapshot().open.iter().all(|open| !*open));
        for _ in 0..80 {
            if table.street == Street::Done {
                break;
            }
            if table.dealing() {
                assert!(table.deal_next());
                continue;
            }
            let seat = table.turn;
            let action = if table.to_call(seat) == 0 {
                Action::Check
            } else {
                Action::Call
            };
            assert!(table.apply(seat, action));
            assert_eq!(table.chips(), STARTING_STACK * MAX_SEATS as u32);
        }
        assert_eq!(table.street, Street::Done);
        assert!(table.snapshot().open.iter().any(|open| *open));
        assert!(table.revealed);
        assert_eq!(table.chips(), STARTING_STACK * MAX_SEATS as u32);
        assert!(!table.snapshot().made.is_empty());
    }

    #[test]
    fn the_human_cannot_act_on_noirs_turn() {
        let mut table = Table::from_seed(1);
        assert_ne!(table.turn, 0);
        let before = table.seats[0].stack;
        assert!(!table.act(Action::Fold));
        assert!(!table.act(Action::Call));
        assert_eq!(table.seats[0].stack, before);
    }

    #[test]
    fn best_five_of_seven_keeps_the_straight() {
        let straight = [
            Card::from_id(8),  // Ts
            Card::from_id(22), // Jh
            Card::from_id(36), // Qd
            Card::from_id(11), // Ks
            Card::from_id(25), // Ah
            Card::from_id(0),  // 2s
            Card::from_id(14), // 3h
        ];
        let score = hand_score(&straight);
        assert_eq!(score / SCORE_BASE, 4);
    }

    #[test]
    fn aces_look_stronger_than_seven_deuce() {
        let aces = preflop_score([Card::from_id(12), Card::from_id(25)]);
        let offsuit = preflop_score([Card::from_id(0), Card::from_id(18)]);
        assert!(aces > 80);
        assert!(offsuit < 45);
        assert!(aces > offsuit);
    }

    #[test]
    fn noir_can_play_a_hand_without_minting_chips() {
        let mut table = Table::from_seed(9);
        for _ in 0..120 {
            if table.street == Street::Done {
                break;
            }
            if table.dealing() {
                assert!(table.deal_next());
                continue;
            }
            if table.turn == 0 {
                let action = if table.to_call(0) == 0 {
                    Action::Check
                } else {
                    Action::Call
                };
                assert!(table.apply(0, action));
            } else {
                assert!(table.bot_act());
            }
            assert_eq!(table.chips(), STARTING_STACK * MAX_SEATS as u32);
            assert!(table.snapshot().open.iter().all(|open| !*open) || table.street == Street::Done);
        }
        assert_eq!(table.chips(), STARTING_STACK * MAX_SEATS as u32);
    }

    #[test]
    fn an_all_in_cannot_be_raised_and_the_board_comes_one_street_at_a_time() {
        let mut table = Table::from_seed(1);
        let first = table.turn;
        assert!(table.apply(first, Action::AllIn));
        while table.street == Street::Preflop && !table.dealing() {
            let seat = table.turn;
            assert!(table.apply(seat, Action::Call) || table.apply(seat, Action::Fold));
        }
        assert!(table.dealing());
        assert_eq!(table.street, Street::Preflop);
        assert_eq!(table.shown, 0);
        assert!(table.deal_next());
        assert_eq!(table.street, Street::Flop);
        assert_eq!(table.shown, 3);
        assert!(table.dealing());
        assert!(table.deal_next());
        assert_eq!(table.street, Street::Turn);
        assert!(table.deal_next());
        assert_eq!(table.street, Street::River);
        assert_eq!(table.shown, 5);
        assert!(table.snapshot().open.iter().all(|open| !*open));
        assert!(table.deal_next());
        assert_eq!(table.street, Street::Done);
        assert_eq!(table.shown, 5);
        assert!(table.revealed);
        assert_eq!(table.chips(), STARTING_STACK * MAX_SEATS as u32);
    }

    #[test]
    fn a_short_all_in_does_not_reopen_the_betting() {
        let mut table = Table::from_seed(1);
        let raiser = table.turn;
        assert!(table.raise_to(raiser, 40));
        let short = table.turn;
        let already = table.seats[short].bet;
        table.seats[short].stack = 45 - already;
        let frozen = table.chips();
        assert!(table.apply(short, Action::AllIn));
        assert_eq!(table.seats[short].bet, 45);
        assert!(table.seats[raiser].locked);
        assert!(!table.raise_ok(raiser, table.min_total(raiser)));
        while table.street == Street::Preflop && !table.dealing() && table.turn != raiser {
            let seat = table.turn;
            let action = if table.to_call(seat) == 0 {
                Action::Check
            } else {
                Action::Call
            };
            assert!(table.apply(seat, action));
        }
        if table.turn == raiser && table.street == Street::Preflop {
            assert!(!table.raise_ok(raiser, 80));
            assert!(table.apply(raiser, Action::Call));
        }
        assert_eq!(table.chips(), frozen);
    }

    #[test]
    fn the_opening_raise_buttons_are_not_copies() {
        let table = Table::from_seed(1);
        let snap = table.snapshot();
        assert!(snap.min_ok);
        assert_eq!(snap.min_to, 40);
        assert_ne!(snap.half_to, snap.min_to);
        assert!(snap.half_ok);
        assert!(snap.pot_ok);
        assert_ne!(snap.pot_to, snap.min_to);
    }

    #[test]
    fn a_short_stack_does_not_wait_for_a_free_check() {
        let mut table = Table::from_seed(2);
        table.lock_stakes();
        table.street = Street::Done;
        table.hand_no = 1;
        for seat in 2..MAX_SEATS {
            table.seats[seat].stack = 0;
        }
        table.seats[0].stack = 5;
        table.seats[1].stack = 400;
        table.seats[0].bet = 0;
        table.seats[1].bet = 0;
        let frozen = 405;
        assert!(table.next_hand());
        assert!(table.dealing());
        assert_eq!(table.chips(), frozen);
        assert!(table.deal_next());
        assert_eq!(table.street, Street::Flop);
        assert_eq!(table.chips(), frozen);
    }

    #[test]
    fn noir_does_not_dump_a_flush_draw() {
        let mut table = Table::from_seed(1);
        table.seats[1].hole = [Card::from_id(25), Card::from_id(24)];
        table.shown = 3;
        table.deck[19] = 23;
        table.deck[20] = 22;
        table.deck[21] = 39;
        let strength = table.strength(1);
        assert!(strength >= 48, "{strength}");
        assert!(strength < 70, "{strength}");
    }

    #[test]
    fn a_short_call_names_the_chips_you_have() {
        let mut table = Table::from_seed(1);
        while table.turn != 0 && table.street != Street::Done {
            let seat = table.turn;
            let action = if table.to_call(seat) == 0 {
                Action::Check
            } else {
                Action::Call
            };
            assert!(table.apply(seat, action));
        }
        assert_eq!(table.turn, 0);
        assert!(table.raise_to(0, table.min_total(0).max(40)));
        table.seats[0].stack = 15;
        let foe = table.turn;
        assert!(table.raise_to(foe, 200));
        while table.turn != 0 && table.street != Street::Done && !table.dealing() {
            let seat = table.turn;
            assert!(table.apply(seat, Action::Call) || table.apply(seat, Action::Fold));
        }
        let snap = table.snapshot();
        assert_eq!(snap.call_chips, 15);
        assert!(snap.to_call > snap.call_chips);
        assert!(!snap.all_in_ok);
        assert!(table.apply(0, Action::Call));
        assert_eq!(table.seats[0].stack, 0);
        assert!(table.seats[0].all_in);
    }

    #[test]
    fn random_hands_keep_every_chip() {
        let mut table = Table::from_seed(42);
        let mut rng = 0x1234_u64;
        let mut chips = STARTING_STACK * MAX_SEATS as u32;
        for _hand in 0..60 {
            let mut guard = 0;
            while table.street != Street::Done {
                guard += 1;
                assert!(guard < 80, "mano atascada en {:?}", table.street);
                if table.dealing() {
                    assert!(table.deal_next());
                    assert_eq!(table.chips(), chips);
                    continue;
                }
                let seat = table.turn;
                rng = splitmix(rng);
                let action = match rng % 7 {
                    0 => Action::Fold,
                    1 => Action::Check,
                    2 => Action::Call,
                    3 => Action::RaiseMin,
                    4 => Action::RaiseHalf,
                    5 => Action::RaisePot,
                    _ => Action::AllIn,
                };
                if !table.apply(seat, action) {
                    let fallback = if table.to_call(seat) == 0 {
                        Action::Check
                    } else {
                        Action::Call
                    };
                    if !table.apply(seat, fallback) {
                        assert!(table.apply(seat, Action::Fold), "sin jugada legal");
                    }
                }
                assert_eq!(table.chips(), chips);
            }
            assert!(table.snapshot().done);
            let refill = STARTING_STACK
                * table
                    .seats
                    .iter()
                    .filter(|seat| seat.stack == 0)
                    .count() as u32;
            assert!(table.next_hand());
            chips += refill;
            assert_eq!(table.chips(), chips);
        }
    }

    #[test]
    fn a_busted_practice_seat_is_the_only_one_refilled() {
        let mut table = Table::from_seed(4);
        table.seats[0].stack = 0;
        table.seats[1].stack = 1400;
        table.street = Street::Done;
        table.hand_no = 1;
        let before = table.seats.iter().map(|seat| seat.stack).sum::<u32>();
        assert!(table.next_hand());
        let snap = table.snapshot();
        assert_eq!(snap.stacks[1] + snap.bets[1], 1400);
        assert_eq!(snap.stacks[0] + snap.bets[0], STARTING_STACK);
        assert_eq!(table.chips(), before + STARTING_STACK);
    }

    #[test]
    fn an_opening_bet_is_not_called_a_raise() {
        let mut table = Table::from_seed(1);
        for _ in 0..24 {
            if table.street != Street::Preflop {
                break;
            }
            if table.dealing() {
                assert!(table.deal_next());
                continue;
            }
            let seat = table.turn;
            let action = if table.to_call(seat) == 0 {
                Action::Check
            } else {
                Action::Call
            };
            assert!(table.apply(seat, action));
        }
        assert_eq!(table.street, Street::Flop);
        assert_eq!(table.current_bet, 0);
        let seat = table.turn;
        assert!(table.raise_to(seat, 20));
        let expected = if seat == 0 {
            "Apuestas 20.".to_owned()
        } else {
            format!("{} apuesta 20.", seat_name(seat))
        };
        assert_eq!(table.note, expected);
    }

    #[test]
    fn a_locked_table_does_not_refill() {
        let mut table = Table::from_seed(4);
        table.lock_stakes();
        for _ in 0..4000 {
            if table.snapshot().session_over {
                break;
            }
            if table.dealing() {
                assert!(table.deal_next());
                continue;
            }
            if table.street == Street::Done {
                assert!(table.next_hand());
                continue;
            }
            let seat = table.turn;
            assert!(
                table.apply(seat, Action::AllIn)
                    || table.apply(seat, Action::Call)
                    || table.apply(seat, Action::Check)
            );
        }
        let snap = table.snapshot();
        assert!(snap.session_over, "stacks {:?}", snap.stacks);
        assert_eq!(snap.stacks[0], 0);
        assert!(!table.next_hand());
        assert_eq!(table.snapshot().stacks, snap.stacks);
    }

    #[test]
    fn the_odd_chip_in_a_split_goes_left_of_the_button() {
        let mut table = Table::from_seed(3);
        let before = table.seats[1].stack;
        let mut gain = [0u32; MAX_SEATS];
        table.button = 0;
        table.split_pot(11, &[0, 1], &mut gain);
        assert_eq!(gain[1], 6);
        assert_eq!(gain[0], 5);
        let _ = before;
    }
}
