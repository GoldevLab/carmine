#[starknet::interface]
pub trait IActions<T> {
    fn create_table(ref self: T, buy_in: u256) -> u32;
    fn join_table(ref self: T, id: u32);
    fn start_table(ref self: T, id: u32);
    fn commit(ref self: T, id: u32, hash: felt252);
    fn fold(ref self: T, id: u32);
    fn check_call(ref self: T, id: u32);
    fn raise_to(ref self: T, id: u32, total: u32);
    fn reveal(ref self: T, id: u32, seed: u64, salt: u64);
    fn cash_out(ref self: T, id: u32);
    fn set_fees(ref self: T, open_fee: u256, rake_bps: u16, host_share_bps: u16);
}

#[dojo::contract]
pub mod actions {
    use carmine::helpers::cards::{commit_hash, mix_seeds, seat_score, shuffle};
    use carmine::helpers::fees::{
        HOST_SHARE_BPS, RAKE_BPS, chips_to_strk, min_buy_in, open_fee, rake_chips, split_rake,
    };
    use carmine::models::{Config, Counter, Seat, Table};
    use dojo::event::EventStorage;
    use dojo::model::ModelStorage;
    use dojo::world::IWorldDispatcherTrait;
    use starknet::{ContractAddress, get_caller_address, get_contract_address};
    use super::IActions;

    const MAX_SEATS: u8 = 9;

    #[starknet::interface]
    trait IErc20<T> {
        fn transfer(ref self: T, recipient: ContractAddress, amount: u256) -> bool;
        fn transfer_from(
            ref self: T, sender: ContractAddress, recipient: ContractAddress, amount: u256,
        ) -> bool;
    }

    #[derive(Copy, Drop, Serde)]
    #[dojo::event]
    pub struct Settled {
        #[key]
        pub table_id: u32,
        pub winner: u8,
        pub pot: u32,
        pub rake: u32,
    }

    #[derive(Copy, Drop, Serde)]
    #[dojo::event]
    pub struct Opened {
        #[key]
        pub table_id: u32,
        pub host: ContractAddress,
        pub buy_in: u256,
        pub open_fee: u256,
    }

    #[generate_trait]
    impl InternalImpl of InternalTrait {
        fn world_default(self: @ContractState) -> dojo::world::WorldStorage {
            self.world(@"carmine")
        }
    }

    fn dojo_init(ref self: ContractState) {
        let mut world = self.world_default();
        let existing: Config = world.read_model(0_u8);
        assert(!existing.spawned, 'init');
        world
            .write_model(
                @Config {
                    id: 0,
                    spawned: true,
                    dev: dev_wallet(),
                    token: strk_token(),
                    open_fee: open_fee(),
                    rake_bps: RAKE_BPS,
                    host_share_bps: HOST_SHARE_BPS,
                },
            );
    }

    #[abi(embed_v0)]
    impl ActionsImpl of IActions<ContractState> {
        fn create_table(ref self: ContractState, buy_in: u256) -> u32 {
            let mut world = self.world_default();
            let config = ready_config(@world);
            let caller = get_caller_address();
            assert(buy_in >= min_buy_in(), 'buy in');
            pull(config.token, caller, config.open_fee + buy_in);
            push(config.token, config.dev, config.open_fee);

            let mut counter: Counter = world.read_model(0_u8);
            if counter.next_id == 0 {
                counter.next_id = 1;
            }
            let id = counter.next_id;
            counter.next_id += 1;
            world.write_model(@counter);

            let table = Table {
                id,
                host: caller,
                spawned: true,
                phase: 0,
                button: 0,
                turn: 0,
                street: 0,
                pot: 0,
                current_bet: 0,
                min_raise: 20,
                seats: 1,
                hand_no: 0,
                winner: 255,
                settled: false,
                buy_in,
                volume: 0,
                host_earned: 0,
                dev_earned: 0,
            };
            world.write_model(@table);
            let mut idx: u8 = 0;
            while idx < MAX_SEATS {
                world.write_model(@empty_seat(id, idx, if idx == 0 { caller } else { zero_addr() }, idx == 0));
                idx += 1;
            }
            world.emit_event(@Opened { table_id: id, host: caller, buy_in, open_fee: config.open_fee });
            id
        }

        fn join_table(ref self: ContractState, id: u32) {
            let mut world = self.world_default();
            let config = ready_config(@world);
            let caller = get_caller_address();
            let mut t: Table = world.read_model(id);
            assert(t.spawned, 'missing');
            assert(t.phase == 0, 'hand open');
            assert(t.seats < MAX_SEATS, 'table full');
            assert(seat_of(world, id, caller).is_none(), 'seated');
            pull(config.token, caller, t.buy_in);
            let idx = free_seat(world, id);
            let mut seat = read_seat(world, id, idx);
            seat.player = caller;
            seat.seated = true;
            seat.stack = 1000;
            world.write_model(@seat);
            t.seats += 1;
            world.write_model(@t);
        }

        fn start_table(ref self: ContractState, id: u32) {
            let mut world = self.world_default();
            let caller = get_caller_address();
            let mut t: Table = world.read_model(id);
            assert(t.spawned, 'missing');
            assert(caller == t.host, 'not host');
            assert(t.phase == 0, 'hand open');
            assert(t.seats >= 2, 'need two');
            t.phase = 1;
            world.write_model(@t);
        }

        fn commit(ref self: ContractState, id: u32, hash: felt252) {
            let mut world = self.world_default();
            let caller = get_caller_address();
            let mut t: Table = world.read_model(id);
            assert(t.spawned, 'missing');
            assert(t.phase == 1, 'not commit');
            assert(hash != 0, 'bad commit');
            let idx = require_seat(world, id, caller);
            let mut seat = read_seat(world, id, idx);
            assert(seat.commit == 0, 'committed');
            seat.commit = hash;
            world.write_model(@seat);
            if all_committed(world, id, t.seats) {
                seal(world, ref t);
            }
            world.write_model(@t);
        }

        fn fold(ref self: ContractState, id: u32) {
            let mut world = self.world_default();
            let config = ready_config(@world);
            let caller = get_caller_address();
            let mut t: Table = world.read_model(id);
            let seat = require_turn(world, ref t, caller);
            let mut chair = read_seat(world, id, seat);
            chair.folded = true;
            chair.acted = true;
            world.write_model(@chair);
            let mut paid = 0_u32;
            let mut rake = 0_u32;
            if still_in(world, id, t.seats) == 1 {
                return_uncalled(world, ref t);
                let winner = last_standing(world, id, t.seats);
                let done = award_one(world, ref t, winner, config.rake_bps, config.host_share_bps);
                paid = done.paid;
                rake = done.rake;
            } else {
                after(world, ref t, seat);
            }
            world.write_model(@t);
            if t.settled {
                pay_rake(config, ref t, rake);
                world.write_model(@t);
                world.emit_event(@Settled { table_id: id, winner: t.winner, pot: paid, rake });
            }
        }

        fn check_call(ref self: ContractState, id: u32) {
            let mut world = self.world_default();
            let caller = get_caller_address();
            let mut t: Table = world.read_model(id);
            let seat = require_turn(world, ref t, caller);
            let need = to_call(world, ref t, seat);
            if need != 0 {
                pay(world, ref t, seat, need);
            }
            let mut chair = read_seat(world, id, seat);
            chair.acted = true;
            world.write_model(@chair);
            after(world, ref t, seat);
            world.write_model(@t);
        }

        fn raise_to(ref self: ContractState, id: u32, total: u32) {
            let mut world = self.world_default();
            let caller = get_caller_address();
            let mut t: Table = world.read_model(id);
            let seat = require_turn(world, ref t, caller);
            do_raise(world, ref t, seat, total);
            world.write_model(@t);
        }

        fn reveal(ref self: ContractState, id: u32, seed: u64, salt: u64) {
            let mut world = self.world_default();
            let caller = get_caller_address();
            let mut t: Table = world.read_model(id);
            assert(t.spawned, 'missing');
            assert(t.phase == 3, 'not showdown');
            let idx = require_seat(world, id, caller);
            let mut seat = read_seat(world, id, idx);
            assert(!seat.folded, 'folded');
            assert(commit_hash(seed, salt) == seat.commit, 'bad reveal');
            assert(!seat.shown, 'shown');
            seat.seed = seed;
            seat.salt = salt;
            seat.shown = true;
            world.write_model(@seat);
            let mut paid = 0_u32;
            let mut rake = 0_u32;
            if all_shown(world, id, t.seats) {
                let config = ready_config(@world);
                let done = settle_show(world, ref t, config.rake_bps, config.host_share_bps);
                paid = done.paid;
                rake = done.rake;
            }
            let settled = t.settled;
            let winner = t.winner;
            world.write_model(@t);
            if settled {
                let config = ready_config(@world);
                pay_rake(config, ref t, rake);
                world.write_model(@t);
                world.emit_event(@Settled { table_id: id, winner, pot: paid, rake });
            }
        }

        fn cash_out(ref self: ContractState, id: u32) {
            let mut world = self.world_default();
            let config = ready_config(@world);
            let caller = get_caller_address();
            let t: Table = world.read_model(id);
            assert(t.spawned, 'missing');
            assert(t.phase == 4, 'hand open');
            let idx = require_seat(world, id, caller);
            let mut seat = read_seat(world, id, idx);
            assert(!seat.cashed, 'cashed');
            seat.cashed = true;
            let chips = seat.stack;
            seat.stack = 0;
            world.write_model(@seat);
            let amount = chips_to_strk(chips, t.buy_in);
            if amount != 0 {
                push(config.token, caller, amount);
            }
        }

        fn set_fees(ref self: ContractState, open_fee: u256, rake_bps: u16, host_share_bps: u16) {
            let mut world = self.world_default();
            let caller = get_caller_address();
            assert(world.dispatcher.is_owner(world.namespace_hash, caller), 'not owner');
            assert(rake_bps <= 1000, 'rake');
            assert(host_share_bps <= 10000, 'share');
            let mut config = ready_config(@world);
            config.open_fee = open_fee;
            config.rake_bps = rake_bps;
            config.host_share_bps = host_share_bps;
            world.write_model(@config);
        }
    }

    fn zero_addr() -> ContractAddress {
        let a: felt252 = 0;
        a.try_into().unwrap()
    }

    fn empty_seat(table_id: u32, idx: u8, player: ContractAddress, seated: bool) -> Seat {
        Seat {
            table_id,
            idx,
            player,
            seated,
            stack: if seated { 1000 } else { 0 },
            bet: 0,
            put: 0,
            acted: false,
            folded: false,
            all_in: false,
            locked: false,
            commit: 0,
            seed: 0,
            salt: 0,
            shown: false,
            cashed: false,
        }
    }

    fn read_seat(mut world: dojo::world::WorldStorage, id: u32, idx: u8) -> Seat {
        world.read_model((id, idx))
    }

    fn free_seat(mut world: dojo::world::WorldStorage, id: u32) -> u8 {
        let mut idx: u8 = 0;
        while idx < MAX_SEATS {
            let seat = read_seat(world, id, idx);
            if !seat.seated {
                return idx;
            }
            idx += 1;
        }
        idx
    }

    fn seat_of(mut world: dojo::world::WorldStorage, id: u32, caller: ContractAddress) -> Option<u8> {
        let mut idx: u8 = 0;
        while idx < MAX_SEATS {
            let seat = read_seat(world, id, idx);
            if seat.seated && seat.player == caller {
                return Option::Some(idx);
            }
            idx += 1;
        }
        Option::None
    }

    fn require_seat(mut world: dojo::world::WorldStorage, id: u32, caller: ContractAddress) -> u8 {
        match seat_of(world, id, caller) {
            Option::Some(idx) => idx,
            Option::None => {
                assert(false, 'not seated');
                0
            },
        }
    }

    fn require_turn(mut world: dojo::world::WorldStorage, ref t: Table, caller: ContractAddress) -> u8 {
        assert(t.spawned, 'missing');
        assert(t.phase == 2, 'not betting');
        let seat = require_seat(world, t.id, caller);
        assert(seat == t.turn, 'not turn');
        assert(can_act(world, t.id, seat), 'cannot act');
        seat
    }

    fn all_committed(mut world: dojo::world::WorldStorage, id: u32, seats: u8) -> bool {
        let mut idx: u8 = 0;
        while idx < seats {
            let seat = read_seat(world, id, idx);
            if seat.commit == 0 {
                return false;
            }
            idx += 1;
        }
        true
    }

    fn all_shown(mut world: dojo::world::WorldStorage, id: u32, seats: u8) -> bool {
        let mut idx: u8 = 0;
        while idx < seats {
            let seat = read_seat(world, id, idx);
            if !seat.folded && !seat.shown {
                return false;
            }
            idx += 1;
        }
        true
    }

    fn seal(mut world: dojo::world::WorldStorage, ref t: Table) {
        t.hand_no = 1;
        t.phase = 2;
        t.street = 0;
        t.button = 0;
        t.min_raise = 20;
        t.pot = 0;
        let mut idx: u8 = 0;
        while idx < t.seats {
            let mut seat = read_seat(world, t.id, idx);
            seat.bet = 0;
            seat.put = 0;
            seat.acted = false;
            seat.folded = false;
            seat.all_in = false;
            seat.locked = false;
            world.write_model(@seat);
            idx += 1;
        }
        let (sb, bb) = blinds(t.seats, t.button);
        pay(world, ref t, sb, 10);
        pay(world, ref t, bb, 20);
        t.current_bet = max_bet(world, t.id, t.seats);
        t.turn = if t.seats == 2 {
            t.button
        } else {
            next_actor(world, t.id, t.seats, bb)
        };
    }

    fn blinds(seats: u8, button: u8) -> (u8, u8) {
        if seats == 2 {
            (button, (button + 1) % seats)
        } else {
            let sb = (button + 1) % seats;
            (sb, (sb + 1) % seats)
        }
    }

    fn do_raise(mut world: dojo::world::WorldStorage, ref t: Table, seat: u8, total: u32) {
        let chair = read_seat(world, t.id, seat);
        let max = chair.bet + chair.stack;
        assert(total <= max, 'over stack');
        assert(total > chair.bet, 'no raise');
        assert(total > t.current_bet, 'no raise');
        assert(!chair.locked, 'locked');
        assert(someone_can_answer(world, t.id, t.seats, seat), 'cannot raise');
        let full = t.current_bet + t.min_raise;
        let short_all_in = total == max && total < full;
        assert(total >= full || short_all_in, 'short raise');
        let raise = total - t.current_bet;
        pay(world, ref t, seat, total - chair.bet);
        if short_all_in {
            let mut idx: u8 = 0;
            while idx < t.seats {
                if idx != seat {
                    let mut other = read_seat(world, t.id, idx);
                    if other.acted && can_act(world, t.id, idx) {
                        other.locked = true;
                        world.write_model(@other);
                    }
                }
                idx += 1;
            }
        } else {
            t.min_raise = if raise > t.min_raise { raise } else { t.min_raise };
            let mut idx: u8 = 0;
            while idx < t.seats {
                if idx != seat {
                    let mut other = read_seat(world, t.id, idx);
                    other.locked = false;
                    if can_act(world, t.id, idx) {
                        other.acted = false;
                    }
                    world.write_model(@other);
                }
                idx += 1;
            }
        }
        let mut raised = read_seat(world, t.id, seat);
        t.current_bet = if raised.bet > t.current_bet { raised.bet } else { t.current_bet };
        raised.acted = true;
        world.write_model(@raised);
        after(world, ref t, seat);
    }

    fn after(mut world: dojo::world::WorldStorage, ref t: Table, seat: u8) {
        if still_in(world, t.id, t.seats) <= 1 {
            return;
        }
        if betting_closed(world, ref t) {
            next_street(world, ref t);
            return;
        }
        t.turn = next_actor(world, t.id, t.seats, seat);
    }

    fn betting_closed(mut world: dojo::world::WorldStorage, ref t: Table) -> bool {
        if still_in(world, t.id, t.seats) <= 1 {
            return true;
        }
        let mut idx: u8 = 0;
        while idx < t.seats {
            if can_act(world, t.id, idx) {
                let seat = read_seat(world, t.id, idx);
                if !seat.acted || seat.bet != t.current_bet {
                    return false;
                }
            }
            idx += 1;
        }
        true
    }

    fn next_street(mut world: dojo::world::WorldStorage, ref t: Table) {
        close_bets(world, ref t);
        if still_in(world, t.id, t.seats) <= 1 {
            return;
        }
        if t.street == 3 {
            t.phase = 3;
            return;
        }
        t.street += 1;
        t.turn = next_actor(world, t.id, t.seats, t.button);
        if betting_closed(world, ref t) {
            next_street(world, ref t);
        }
    }

    fn close_bets(mut world: dojo::world::WorldStorage, ref t: Table) {
        return_uncalled(world, ref t);
        let mut idx: u8 = 0;
        while idx < t.seats {
            let mut seat = read_seat(world, t.id, idx);
            seat.bet = 0;
            seat.acted = false;
            seat.locked = false;
            world.write_model(@seat);
            idx += 1;
        }
        t.current_bet = 0;
        t.min_raise = 20;
    }

    fn return_uncalled(mut world: dojo::world::WorldStorage, ref t: Table) {
        let mut best = 0_u32;
        let mut second = 0_u32;
        let mut who = 0_u8;
        let mut idx: u8 = 0;
        while idx < t.seats {
            let seat = read_seat(world, t.id, idx);
            if seat.bet > best {
                second = best;
                best = seat.bet;
                who = idx;
            } else if seat.bet > second {
                second = seat.bet;
            }
            idx += 1;
        }
        if best <= second {
            return;
        }
        let extra = best - second;
        let mut seat = read_seat(world, t.id, who);
        seat.bet -= extra;
        seat.put -= extra;
        seat.stack += extra;
        if seat.stack > 0 {
            seat.all_in = false;
        }
        world.write_model(@seat);
        t.pot -= extra;
    }

    #[derive(Copy, Drop)]
    struct Payout {
        paid: u32,
        rake: u32,
    }

    fn award_one(
        mut world: dojo::world::WorldStorage, ref t: Table, winner: u8, rake_bps: u16, host_share_bps: u16,
    ) -> Payout {
        let pot = t.pot;
        let rake = rake_chips(pot, rake_bps);
        assert(rake <= pot, 'rake');
        let paid = pot - rake;
        let mut seat = read_seat(world, t.id, winner);
        seat.stack += paid;
        seat.bet = 0;
        world.write_model(@seat);
        finish(ref t, winner, pot, rake, paid, host_share_bps);
        Payout { paid, rake }
    }

    fn settle_show(
        mut world: dojo::world::WorldStorage, ref t: Table, rake_bps: u16, host_share_bps: u16,
    ) -> Payout {
        assert(!t.settled, 'settled');
        let pot = t.pot;
        let rake = rake_chips(pot, rake_bps);
        assert(rake <= pot, 'rake');
        let paid = pot - rake;
        let mut seeds: Array<u64> = ArrayTrait::new();
        let mut idx: u8 = 0;
        while idx < t.seats {
            let seat = read_seat(world, t.id, idx);
            seeds.append(if seat.shown { seat.seed } else { 0 });
            idx += 1;
        }
        let deck = shuffle(mix_seeds(seeds.span(), t.hand_no));
        let winner = pay_pots(world, ref t, @deck, paid);
        finish(ref t, winner, pot, rake, paid, host_share_bps);
        Payout { paid, rake }
    }

    fn pay_pots(mut world: dojo::world::WorldStorage, ref t: Table, deck: @Array<u8>, paid: u32) -> u8 {
        let raw = t.pot;
        let mut levels: Array<u32> = ArrayTrait::new();
        let mut idx: u8 = 0;
        while idx < t.seats {
            let seat = read_seat(world, t.id, idx);
            if seat.put != 0 && !has_level(@levels, seat.put) {
                levels.append(seat.put);
            }
            idx += 1;
        }
        sort_levels(ref levels);
        let mut prev = 0_u32;
        let mut given = 0_u32;
        let mut best_winner = 9_u8;
        let mut sole = true;
        let mut i: u32 = 0;
        while i < levels.len() {
            let level = *levels.at(i);
            let mut slice = 0_u32;
            let mut s: u8 = 0;
            while s < t.seats {
                let seat = read_seat(world, t.id, s);
                slice += (if seat.put < level { seat.put } else { level }) - (if seat.put < prev { seat.put } else { prev });
                s += 1;
            }
            prev = level;
            let share = if raw == 0 { 0 } else { slice * paid / raw };
            given += share;
            let mut top = 0_u32;
            let mut winners: Array<u8> = ArrayTrait::new();
            s = 0;
            while s < t.seats {
                let seat = read_seat(world, t.id, s);
                if !seat.folded && seat.put >= level {
                    let score = seat_score(deck, t.button, s, t.seats);
                    if score > top {
                        top = score;
                        winners = array![s];
                    } else if score == top && top != 0 {
                        winners.append(s);
                    }
                }
                s += 1;
            }
            if winners.len() == 1 {
                if best_winner == 9 {
                    best_winner = *winners.at(0);
                } else if best_winner != *winners.at(0) {
                    sole = false;
                }
            } else if winners.len() > 1 {
                sole = false;
                best_winner = 9;
            }
            split_to(world, t.id, t.seats, t.button, share, @winners);
            i += 1;
        }
        if given < paid {
            let chair = if best_winner == 9 { 0 } else { best_winner };
            let mut seat = read_seat(world, t.id, chair);
            seat.stack += paid - given;
            world.write_model(@seat);
        }
        if sole && best_winner != 9 {
            best_winner
        } else {
            9
        }
    }

    fn has_level(levels: @Array<u32>, value: u32) -> bool {
        let mut i: u32 = 0;
        while i < levels.len() {
            if *levels.at(i) == value {
                return true;
            }
            i += 1;
        }
        false
    }

    fn sort_levels(ref levels: Array<u32>) {
        let mut ordered: Array<u32> = ArrayTrait::new();
        let mut left = levels.len();
        while left != 0 {
            let mut best = 0_u32;
            let mut started = false;
            let mut k: u32 = 0;
            while k < levels.len() {
                let value = *levels.at(k);
                if count(@ordered, value) < count(@levels, value) && (!started || value < best) {
                    best = value;
                    started = true;
                }
                k += 1;
            }
            ordered.append(best);
            left -= 1;
        }
        levels = ordered;
    }

    fn contains(levels: @Array<u32>, value: u32) -> bool {
        count(levels, value) != 0
    }

    fn count(levels: @Array<u32>, value: u32) -> u32 {
        let mut n = 0_u32;
        let mut i: u32 = 0;
        while i < levels.len() {
            if *levels.at(i) == value {
                n += 1;
            }
            i += 1;
        }
        n
    }

    fn split_to(
        mut world: dojo::world::WorldStorage,
        id: u32,
        seats: u8,
        button: u8,
        pot: u32,
        winners: @Array<u8>,
    ) {
        if winners.len() == 0 || pot == 0 {
            return;
        }
        let n = winners.len();
        let share = pot / n;
        let mut rem = pot % n;
        let mut i: u32 = 0;
        while i < n {
            let idx = *winners.at(i);
            let mut seat = read_seat(world, id, idx);
            seat.stack += share;
            world.write_model(@seat);
            i += 1;
        }
        let mut step: u8 = 1;
        while rem != 0 && step <= seats {
            let idx = (button + step) % seats;
            if winner_has(winners, idx) {
                let mut seat = read_seat(world, id, idx);
                seat.stack += 1;
                world.write_model(@seat);
                rem -= 1;
            }
            step += 1;
        }
    }

    fn winner_has(winners: @Array<u8>, idx: u8) -> bool {
        let mut i: u32 = 0;
        while i < winners.len() {
            if *winners.at(i) == idx {
                return true;
            }
            i += 1;
        }
        false
    }

    fn finish(ref t: Table, winner: u8, pot: u32, rake: u32, paid: u32, host_share_bps: u16) {
        t.pot = 0;
        t.phase = 4;
        t.settled = true;
        t.winner = winner;
        let pot_strk = chips_to_strk(pot, t.buy_in);
        let rake_strk = chips_to_strk(rake, t.buy_in);
        let (host_cut, dev_cut) = split_rake(rake_strk, host_share_bps);
        t.volume += pot_strk;
        t.host_earned += host_cut;
        t.dev_earned += dev_cut;
        let _ = paid;
    }

    fn ready_config(world: @dojo::world::WorldStorage) -> Config {
        let config: Config = world.read_model(0_u8);
        assert(config.spawned, 'no config');
        config
    }

    fn pull(token: ContractAddress, from: ContractAddress, amount: u256) {
        if amount == 0 {
            return;
        }
        let erc = IErc20Dispatcher { contract_address: token };
        let ok = erc.transfer_from(from, get_contract_address(), amount);
        assert(ok, 'pay');
    }

    fn push(token: ContractAddress, to: ContractAddress, amount: u256) {
        if amount == 0 {
            return;
        }
        let erc = IErc20Dispatcher { contract_address: token };
        let ok = erc.transfer(to, amount);
        assert(ok, 'send');
    }

    fn pay_rake(config: Config, ref t: Table, rake: u32) {
        let rake_strk = chips_to_strk(rake, t.buy_in);
        let (host_cut, dev_cut) = split_rake(rake_strk, config.host_share_bps);
        push(config.token, t.host, host_cut);
        push(config.token, config.dev, dev_cut);
    }

    fn dev_wallet() -> ContractAddress {
        let addr: felt252 = 0x01216c638b9fee4a5882ef1ba60d6fc874ecd0e306f5ed550bbdb2f8d1a0e728;
        addr.try_into().unwrap()
    }

    fn strk_token() -> ContractAddress {
        let addr: felt252 = 0x04718f5a0fc34cc1af16a1cdee98ffb20c31f5cd61d6ab07201858f4287c938d;
        addr.try_into().unwrap()
    }

    fn pay(mut world: dojo::world::WorldStorage, ref t: Table, seat: u8, amount: u32) {
        let mut chair = read_seat(world, t.id, seat);
        let paid = if amount > chair.stack { chair.stack } else { amount };
        chair.stack -= paid;
        chair.bet += paid;
        chair.put += paid;
        t.pot += paid;
        if chair.stack == 0 {
            chair.all_in = true;
        }
        world.write_model(@chair);
    }

    fn to_call(mut world: dojo::world::WorldStorage, ref t: Table, seat: u8) -> u32 {
        let chair = read_seat(world, t.id, seat);
        assert(t.current_bet >= chair.bet, 'bet above');
        t.current_bet - chair.bet
    }

    fn can_act(mut world: dojo::world::WorldStorage, id: u32, seat: u8) -> bool {
        let chair = read_seat(world, id, seat);
        chair.seated && !chair.folded && !chair.all_in
    }

    fn still_in(mut world: dojo::world::WorldStorage, id: u32, seats: u8) -> u8 {
        let mut n = 0_u8;
        let mut idx: u8 = 0;
        while idx < seats {
            let chair = read_seat(world, id, idx);
            if chair.seated && !chair.folded {
                n += 1;
            }
            idx += 1;
        }
        n
    }

    fn last_standing(mut world: dojo::world::WorldStorage, id: u32, seats: u8) -> u8 {
        let mut idx: u8 = 0;
        while idx < seats {
            let chair = read_seat(world, id, idx);
            if chair.seated && !chair.folded {
                return idx;
            }
            idx += 1;
        }
        0
    }

    fn someone_can_answer(mut world: dojo::world::WorldStorage, id: u32, seats: u8, seat: u8) -> bool {
        let mut idx: u8 = 0;
        while idx < seats {
            if idx != seat && can_act(world, id, idx) {
                return true;
            }
            idx += 1;
        }
        false
    }

    fn next_actor(mut world: dojo::world::WorldStorage, id: u32, seats: u8, seat: u8) -> u8 {
        let mut step: u8 = 1;
        while step <= seats {
            let next = (seat + step) % seats;
            if can_act(world, id, next) {
                return next;
            }
            step += 1;
        }
        seat
    }

    fn max_bet(mut world: dojo::world::WorldStorage, id: u32, seats: u8) -> u32 {
        let mut best = 0_u32;
        let mut idx: u8 = 0;
        while idx < seats {
            let chair = read_seat(world, id, idx);
            if chair.bet > best {
                best = chair.bet;
            }
            idx += 1;
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use carmine::helpers::cards::commit_hash;
    use carmine::helpers::fees::{chips_to_strk, open_fee};
    use carmine::mock_strk::{IMockStrkDispatcher, IMockStrkDispatcherTrait};
    use carmine::models::{Config, Seat, Table, m_Config, m_Counter, m_Seat, m_Table};
    use carmine::systems::actions::{actions, IActionsDispatcher, IActionsDispatcherTrait};
    use dojo::model::{ModelStorage, ModelStorageTest};
    use dojo::world::WorldStorageTrait;
    use dojo_cairo_test::{
        ContractDefTrait, NamespaceDef, TestResource, WorldStorageTestTrait, spawn_test_world,
    };
    use starknet::ContractAddress;
    use starknet::testing;

    const BUY: u256 = 10_000_000_000_000_000_000;
    const MINT: u256 = 100_000_000_000_000_000_000;

    fn namespace_def() -> NamespaceDef {
        NamespaceDef {
            namespace: "carmine",
            resources: [
                TestResource::Model(m_Table::TEST_CLASS_HASH),
                TestResource::Model(m_Seat::TEST_CLASS_HASH),
                TestResource::Model(m_Counter::TEST_CLASS_HASH),
                TestResource::Model(m_Config::TEST_CLASS_HASH),
                TestResource::Event(actions::e_Settled::TEST_CLASS_HASH),
                TestResource::Event(actions::e_Opened::TEST_CLASS_HASH),
                TestResource::Contract(actions::TEST_CLASS_HASH),
            ]
                .span(),
        }
    }

    fn contract_defs() -> Span<dojo_cairo_test::ContractDef> {
        [
            ContractDefTrait::new(@"carmine", @"actions")
                .with_writer_of([dojo::utils::bytearray_hash(@"carmine")].span()),
        ]
            .span()
    }

    fn world_and_actions() -> (dojo::world::WorldStorage, IActionsDispatcher, ContractAddress) {
        let mut world = spawn_test_world(
            dojo::world::world::TEST_CLASS_HASH, [namespace_def()].span(),
        );
        world.sync_perms_and_inits(contract_defs());
        let (address, _) = world.dns(@"actions").unwrap();
        let actions = IActionsDispatcher { contract_address: address };
        let token = deploy_token();
        world
            .write_model_test(
                @Config {
                    id: 0,
                    spawned: true,
                    dev: dev_player(),
                    token,
                    open_fee: open_fee(),
                    rake_bps: 500,
                    host_share_bps: 6000,
                },
            );
        fund(token, address, player(0x111));
        fund(token, address, player(0x222));
        fund(token, address, player(0x333));
        let mut n: u32 = 0;
        while n < 16 {
            fund(token, address, player((0x400 + n).into()));
            n += 1;
        }
        (world, actions, token)
    }

    fn seat_two() -> (dojo::world::WorldStorage, IActionsDispatcher, u32, ContractAddress) {
        let (world, actions, token) = world_and_actions();
        let host = player(0x111);
        let guest = player(0x222);
        testing::set_contract_address(host);
        let id = actions.create_table(BUY);
        testing::set_contract_address(guest);
        actions.join_table(id);
        testing::set_contract_address(host);
        actions.start_table(id);
        actions.commit(id, commit_hash(7, 11));
        testing::set_contract_address(guest);
        actions.commit(id, commit_hash(99, 22));
        (world, actions, id, token)
    }

    fn stack_of(world: @dojo::world::WorldStorage, id: u32, idx: u8) -> u32 {
        let seat: Seat = world.read_model((id, idx));
        seat.stack
    }

    #[test]
    fn test_fold_pays_the_other_seat() {
        let (world, actions, id, token) = seat_two();
        let host = player(0x111);
        testing::set_contract_address(host);
        actions.fold(id);
        let table: Table = world.read_model(id);
        assert(stack_of(@world, id, 0) == 990, 'stack0');
        assert(stack_of(@world, id, 1) == 1009, 'stack1');
        assert(table.pot == 0, 'pot');
        assert(table.winner == 1, 'winner');
        assert(table.settled, 'settled');
        let guest: Seat = world.read_model((id, 1_u8));
        assert(guest.seed == 0, 'seed hidden');
        assert(table.host_earned + table.dev_earned == chips_to_strk(1, BUY), 'rake strk');
        let erc = IMockStrkDispatcher { contract_address: token };
        assert(erc.balance_of(dev_player()) >= open_fee(), 'open fee');
    }

    #[test]
    fn test_showdown_uses_the_evaluator() {
        let (world, actions, id, _) = seat_two();
        let host = player(0x111);
        let guest = player(0x222);
        testing::set_contract_address(host);
        actions.check_call(id);
        testing::set_contract_address(guest);
        actions.check_call(id);
        let mut street = 0_u8;
        while street < 3 {
            testing::set_contract_address(guest);
            actions.check_call(id);
            testing::set_contract_address(host);
            actions.check_call(id);
            street += 1;
        }
        testing::set_contract_address(host);
        actions.reveal(id, 7, 11);
        let mid: Table = world.read_model(id);
        assert(mid.phase == 3, 'still showing');
        let shown: Seat = world.read_model((id, 0_u8));
        assert(shown.seed == 7, 'seed stored');
        assert(!mid.settled, 'wait guest');
        testing::set_contract_address(guest);
        actions.reveal(id, 99, 22);
        let table: Table = world.read_model(id);
        assert(table.settled, 'settled');
        assert(stack_of(@world, id, 0) + stack_of(@world, id, 1) == 1998, 'chips');
        if table.winner == 0 {
            assert(stack_of(@world, id, 0) == 1018, 'paid host');
        } else if table.winner == 1 {
            assert(stack_of(@world, id, 1) == 1018, 'paid guest');
        } else {
            assert(stack_of(@world, id, 0) == 999, 'split');
        }
    }

    #[test]
    #[should_panic(expected: ('not turn', 'ENTRYPOINT_FAILED'))]
    fn test_guest_cannot_fold_out_of_turn() {
        let (_, actions, id, _) = seat_two();
        let guest = player(0x222);
        testing::set_contract_address(guest);
        actions.fold(id);
    }

    #[test]
    #[should_panic(expected: ('bad commit', 'ENTRYPOINT_FAILED'))]
    fn test_zero_commit_is_refused() {
        let (_, actions, _) = world_and_actions();
        let host = player(0x111);
        let guest = player(0x222);
        testing::set_contract_address(host);
        let id = actions.create_table(BUY);
        testing::set_contract_address(guest);
        actions.join_table(id);
        testing::set_contract_address(host);
        actions.start_table(id);
        actions.commit(id, 0);
    }

    #[test]
    #[should_panic(expected: ('hand open', 'ENTRYPOINT_FAILED'))]
    fn test_a_player_cannot_join_after_the_hand_starts() {
        let (_, actions, id, _) = seat_two();
        let other = player(0x333);
        testing::set_contract_address(other);
        actions.join_table(id);
    }

    #[test]
    fn test_a_table_seats_nine_and_refuses_the_tenth() {
        let (world, actions, _) = world_and_actions();
        let host = player(0x111);
        testing::set_contract_address(host);
        let id = actions.create_table(BUY);
        let mut n: u32 = 0;
        while n < 8 {
            testing::set_contract_address(player((0x400 + n).into()));
            actions.join_table(id);
            n += 1;
        }
        let table: Table = world.read_model(id);
        assert(table.seats == 9, 'nine');
    }

    #[test]
    #[should_panic(expected: ('table full', 'ENTRYPOINT_FAILED'))]
    fn test_the_tenth_seat_is_refused() {
        let (_, actions, _) = world_and_actions();
        let host = player(0x111);
        testing::set_contract_address(host);
        let id = actions.create_table(BUY);
        let mut n: u32 = 0;
        while n < 8 {
            testing::set_contract_address(player((0x400 + n).into()));
            actions.join_table(id);
            n += 1;
        }
        testing::set_contract_address(player(0x408));
        actions.join_table(id);
    }

    #[test]
    #[should_panic(expected: ('short raise', 'ENTRYPOINT_FAILED'))]
    fn test_short_raise_is_refused() {
        let (_, actions, id, _) = seat_two();
        let host = player(0x111);
        testing::set_contract_address(host);
        actions.raise_to(id, 30);
    }

    #[test]
    fn test_host_and_dev_share_the_pot_rake() {
        let (world, actions, id, token) = seat_two();
        let host = player(0x111);
        testing::set_contract_address(host);
        let before = IMockStrkDispatcher { contract_address: token }.balance_of(host);
        actions.fold(id);
        let table: Table = world.read_model(id);
        let erc = IMockStrkDispatcher { contract_address: token };
        assert(erc.balance_of(host) == before + table.host_earned, 'host cut');
        assert(table.host_earned + table.dev_earned == chips_to_strk(1, BUY), 'pot cut');
        assert(table.volume == chips_to_strk(20, BUY), 'volume');
    }

    #[test]
    fn test_cash_out_returns_the_remaining_stack() {
        let (world, actions, id, token) = seat_two();
        let host = player(0x111);
        testing::set_contract_address(host);
        actions.fold(id);
        let before = IMockStrkDispatcher { contract_address: token }.balance_of(host);
        actions.cash_out(id);
        let seat: Seat = world.read_model((id, 0_u8));
        assert(seat.cashed, 'cashed');
        assert(seat.stack == 0, 'stack out');
        let paid = IMockStrkDispatcher { contract_address: token }.balance_of(host) - before;
        assert(paid == chips_to_strk(990, BUY), 'cash');
    }

    #[test]
    #[should_panic(expected: ('cashed', 'ENTRYPOINT_FAILED'))]
    fn test_cash_out_pays_once() {
        let (_, actions, id, _) = seat_two();
        let host = player(0x111);
        testing::set_contract_address(host);
        actions.fold(id);
        actions.cash_out(id);
        actions.cash_out(id);
    }

    #[test]
    #[should_panic(expected: ('not owner', 'ENTRYPOINT_FAILED'))]
    fn test_a_player_cannot_change_the_fees() {
        let (_, actions, _) = world_and_actions();
        testing::set_contract_address(player(0x111));
        actions.set_fees(1, 100, 5000);
    }

    #[test]
    #[should_panic(expected: ('allowance', 'ENTRYPOINT_FAILED', 'ENTRYPOINT_FAILED'))]
    fn test_open_without_strk_is_refused() {
        let (_, actions, _) = world_and_actions();
        testing::set_contract_address(player(0x444));
        actions.create_table(BUY);
    }

    fn deploy_token() -> ContractAddress {
        let (addr, _) = starknet::syscalls::deploy_syscall(
            carmine::mock_strk::mock_strk::TEST_CLASS_HASH, 0, array![].span(), false,
        )
            .unwrap();
        addr
    }

    fn fund(token: ContractAddress, spender: ContractAddress, who: ContractAddress) {
        let erc = IMockStrkDispatcher { contract_address: token };
        erc.mint(who, MINT);
        testing::set_contract_address(who);
        erc.approve(spender, MINT);
    }

    fn dev_player() -> ContractAddress {
        let addr: felt252 = 0x01216c638b9fee4a5882ef1ba60d6fc874ecd0e306f5ed550bbdb2f8d1a0e728;
        addr.try_into().unwrap()
    }

    fn player(felt: felt252) -> starknet::ContractAddress {
        felt.try_into().unwrap()
    }
}
