#[starknet::interface]
pub trait IActions<T> {
    fn create_table(ref self: T, buy_in: u256) -> u32;
    fn join_table(ref self: T, id: u32);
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
    use carmine::helpers::cards::{commit_hash, settle_winner};
    use carmine::helpers::fees::{
        HOST_SHARE_BPS, RAKE_BPS, chips_to_strk, min_buy_in, open_fee, rake_chips, split_rake,
    };
    use carmine::models::{Config, Counter, Table};
    use dojo::event::EventStorage;
    use dojo::model::ModelStorage;
    use dojo::world::IWorldDispatcherTrait;
    use starknet::{ContractAddress, get_caller_address, get_contract_address};
    use super::IActions;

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
                guest: zero_addr(),
                spawned: true,
                phase: 0,
                button: 0,
                turn: 0,
                street: 0,
                pot: 0,
                stack0: 1000,
                stack1: 1000,
                bet0: 0,
                bet1: 0,
                current_bet: 0,
                min_raise: 20,
                acted0: false,
                acted1: false,
                folded0: false,
                folded1: false,
                all_in0: false,
                all_in1: false,
                commit0: 0,
                commit1: 0,
                seed0: 0,
                seed1: 0,
                salt0: 0,
                salt1: 0,
                shown0: false,
                shown1: false,
                hand_no: 0,
                winner: 255,
                settled: false,
                buy_in,
                host_in: true,
                guest_in: false,
                cash0: false,
                cash1: false,
                volume: 0,
                host_earned: 0,
                dev_earned: 0,
            };
            world.write_model(@table);
            world.emit_event(@Opened { table_id: id, host: caller, buy_in, open_fee: config.open_fee });
            id
        }

        fn join_table(ref self: ContractState, id: u32) {
            let mut world = self.world_default();
            let config = ready_config(@world);
            let caller = get_caller_address();
            let mut t: Table = world.read_model(id);
            assert(t.spawned, 'missing');
            assert(t.phase == 0, 'table full');
            assert(t.guest == zero_addr(), 'table full');
            assert(caller != t.host, 'own table');
            assert(t.host_in, 'host unpaid');
            pull(config.token, caller, t.buy_in);
            t.guest = caller;
            t.guest_in = true;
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
            let seat = seat_of(ref t, caller);
            if seat == 0 {
                assert(t.commit0 == 0, 'committed');
                t.commit0 = hash;
            } else {
                assert(t.commit1 == 0, 'committed');
                t.commit1 = hash;
            }
            if t.commit0 != 0 && t.commit1 != 0 {
                seal(ref t);
            }
            world.write_model(@t);
        }

        fn fold(ref self: ContractState, id: u32) {
            let mut world = self.world_default();
            let config = ready_config(@world);
            let caller = get_caller_address();
            let mut t: Table = world.read_model(id);
            let seat = require_turn(ref t, caller);
            let (paid, rake) = fold_seat(ref t, seat, config.rake_bps, config.host_share_bps);
            world.write_model(@t);
            pay_rake(config, ref t, rake);
            world.write_model(@t);
            world.emit_event(@Settled { table_id: id, winner: t.winner, pot: paid, rake });
        }

        fn check_call(ref self: ContractState, id: u32) {
            let mut world = self.world_default();
            let caller = get_caller_address();
            let mut t: Table = world.read_model(id);
            let seat = require_turn(ref t, caller);
            let need = to_call(ref t, seat);
            if need == 0 {
                set_acted(ref t, seat, true);
            } else {
                pay(ref t, seat, need);
                set_acted(ref t, seat, true);
            }
            after(ref t, seat);
            world.write_model(@t);
        }

        fn raise_to(ref self: ContractState, id: u32, total: u32) {
            let mut world = self.world_default();
            let caller = get_caller_address();
            let mut t: Table = world.read_model(id);
            let seat = require_turn(ref t, caller);
            do_raise(ref t, seat, total);
            world.write_model(@t);
        }

        fn reveal(ref self: ContractState, id: u32, seed: u64, salt: u64) {
            let mut world = self.world_default();
            let caller = get_caller_address();
            let mut t: Table = world.read_model(id);
            assert(t.spawned, 'missing');
            assert(t.phase == 3, 'not showdown');
            let seat = seat_of(ref t, caller);
            let hash = commit_hash(seed, salt);
            if seat == 0 {
                assert(hash == t.commit0, 'bad reveal');
                assert(!t.shown0, 'shown');
                t.seed0 = seed;
                t.salt0 = salt;
                t.shown0 = true;
            } else {
                assert(hash == t.commit1, 'bad reveal');
                assert(!t.shown1, 'shown');
                t.seed1 = seed;
                t.salt1 = salt;
                t.shown1 = true;
            }
            let mut paid = 0_u32;
            let mut rake = 0_u32;
            if t.shown0 && t.shown1 {
                let config = ready_config(@world);
                let done = settle_show(ref t, config.rake_bps, config.host_share_bps);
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
            let mut t: Table = world.read_model(id);
            assert(t.spawned, 'missing');
            assert(t.phase == 4, 'hand open');
            let seat = seat_of(ref t, caller);
            let chips = if seat == 0 {
                assert(!t.cash0, 'cashed');
                t.cash0 = true;
                let chips = t.stack0;
                t.stack0 = 0;
                chips
            } else {
                assert(!t.cash1, 'cashed');
                t.cash1 = true;
                let chips = t.stack1;
                t.stack1 = 0;
                chips
            };
            let amount = chips_to_strk(chips, t.buy_in);
            world.write_model(@t);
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

    fn seat_of(ref t: Table, caller: ContractAddress) -> u8 {
        assert(caller == t.host || caller == t.guest, 'not seated');
        if caller == t.host {
            0
        } else {
            1
        }
    }

    fn require_turn(ref t: Table, caller: ContractAddress) -> u8 {
        assert(t.spawned, 'missing');
        assert(t.phase == 2, 'not betting');
        let seat = seat_of(ref t, caller);
        assert(seat == t.turn, 'not turn');
        assert(can_act(ref t, seat), 'cannot act');
        seat
    }

    fn seal(ref t: Table) {
        t.hand_no = 1;
        t.phase = 2;
        t.street = 0;
        t.button = 0;
        t.min_raise = 20;
        pay(ref t, 0, 10);
        pay(ref t, 1, 20);
        t.current_bet = t.bet1;
        t.turn = 0;
        t.acted0 = false;
        t.acted1 = false;
    }

    fn fold_seat(ref t: Table, seat: u8, rake_bps: u16, host_share_bps: u16) -> (u32, u32) {
        set_folded(ref t, seat, true);
        return_uncalled(ref t);
        let winner = if seat == 0 {
            1
        } else {
            0
        };
        let done = award(ref t, winner, rake_bps, host_share_bps);
        (done.paid, done.rake)
    }

    fn do_raise(ref t: Table, seat: u8, total: u32) {
        let bet = bet_of(ref t, seat);
        let max = bet + stack_of(ref t, seat);
        assert(total <= max, 'over stack');
        assert(total > bet, 'no raise');
        assert(total > t.current_bet, 'no raise');
        let foe: u8 = if seat == 0 {
            1
        } else {
            0
        };
        let blocked = !can_act(ref t, foe) && bet_of(ref t, foe) == t.current_bet;
        assert(!blocked, 'cannot raise');
        let full = t.current_bet + t.min_raise;
        let short_all_in = total == max && total < full;
        assert(total >= full || short_all_in, 'short raise');
        let raise = total - t.current_bet;
        pay(ref t, seat, total - bet);
        if !short_all_in {
            t.min_raise = raise;
        }
        t.current_bet = bet_of(ref t, seat);
        set_acted(ref t, foe, false);
        set_acted(ref t, seat, true);
        after(ref t, seat);
    }

    fn after(ref t: Table, seat: u8) {
        if t.folded0 || t.folded1 {
            return;
        }
        if betting_closed(ref t) {
            next_street(ref t);
            return;
        }
        let next: u8 = if seat == 0 {
            1
        } else {
            0
        };
        if can_act(ref t, next) {
            t.turn = next;
        }
    }

    fn betting_closed(ref t: Table) -> bool {
        if t.folded0 || t.folded1 {
            return true;
        }
        let a_done = t.acted0 || t.all_in0;
        let b_done = t.acted1 || t.all_in1;
        if !(a_done && b_done) {
            return false;
        }
        t.bet0 == t.bet1 || t.all_in0 || t.all_in1
    }

    fn next_street(ref t: Table) {
        close_bets(ref t);
        if t.street == 3 {
            t.phase = 3;
            return;
        }
        t.street += 1;
        let bb: u8 = if t.button == 0 {
            1
        } else {
            0
        };
        if can_act(ref t, bb) {
            t.turn = bb;
        } else {
            t.turn = t.button;
        }
        if betting_closed(ref t) {
            next_street(ref t);
        }
    }

    fn close_bets(ref t: Table) {
        return_uncalled(ref t);
        t.bet0 = 0;
        t.bet1 = 0;
        t.acted0 = false;
        t.acted1 = false;
        t.current_bet = 0;
        t.min_raise = 20;
    }

    fn return_uncalled(ref t: Table) {
        if t.bet0 == t.bet1 {
            return;
        }
        if t.bet0 > t.bet1 {
            let extra = t.bet0 - t.bet1;
            t.bet0 -= extra;
            t.stack0 += extra;
            t.pot -= extra;
        } else {
            let extra = t.bet1 - t.bet0;
            t.bet1 -= extra;
            t.stack1 += extra;
            t.pot -= extra;
        }
    }

    #[derive(Copy, Drop)]
    struct Payout {
        paid: u32,
        rake: u32,
    }

    fn award(ref t: Table, winner: u8, rake_bps: u16, host_share_bps: u16) -> Payout {
        let pot = t.pot;
        let rake = rake_chips(pot, rake_bps);
        assert(rake <= pot, 'rake');
        t.pot = pot - rake;
        let paid = t.pot;
        if winner == 2 {
            let half = t.pot / 2;
            let rem = t.pot % 2;
            t.stack0 += half;
            t.stack1 += half;
            if t.button == 0 {
                t.stack0 += rem;
            } else {
                t.stack1 += rem;
            }
        } else if winner == 0 {
            t.stack0 += t.pot;
        } else {
            t.stack1 += t.pot;
        }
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
        Payout { paid, rake }
    }

    fn settle_show(ref t: Table, rake_bps: u16, host_share_bps: u16) -> Payout {
        assert(!t.settled, 'settled');
        let winner = settle_winner(t.seed0, t.seed1, t.button, t.hand_no);
        award(ref t, winner, rake_bps, host_share_bps)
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

    fn pay(ref t: Table, seat: u8, amount: u32) {
        let stack = stack_of(ref t, seat);
        let paid = if amount > stack {
            stack
        } else {
            amount
        };
        set_stack(ref t, seat, stack - paid);
        set_bet(ref t, seat, bet_of(ref t, seat) + paid);
        t.pot += paid;
        if stack - paid == 0 {
            set_all_in(ref t, seat, true);
        }
    }

    fn to_call(ref t: Table, seat: u8) -> u32 {
        let bet = bet_of(ref t, seat);
        assert(t.current_bet >= bet, 'bet above');
        t.current_bet - bet
    }

    fn can_act(ref t: Table, seat: u8) -> bool {
        !folded_of(ref t, seat) && !all_in_of(ref t, seat)
    }

    fn stack_of(ref t: Table, seat: u8) -> u32 {
        if seat == 0 {
            t.stack0
        } else {
            t.stack1
        }
    }

    fn set_stack(ref t: Table, seat: u8, value: u32) {
        if seat == 0 {
            t.stack0 = value;
        } else {
            t.stack1 = value;
        }
    }

    fn bet_of(ref t: Table, seat: u8) -> u32 {
        if seat == 0 {
            t.bet0
        } else {
            t.bet1
        }
    }

    fn set_bet(ref t: Table, seat: u8, value: u32) {
        if seat == 0 {
            t.bet0 = value;
        } else {
            t.bet1 = value;
        }
    }

    fn set_acted(ref t: Table, seat: u8, value: bool) {
        if seat == 0 {
            t.acted0 = value;
        } else {
            t.acted1 = value;
        }
    }

    fn set_folded(ref t: Table, seat: u8, value: bool) {
        if seat == 0 {
            t.folded0 = value;
        } else {
            t.folded1 = value;
        }
    }

    fn folded_of(ref t: Table, seat: u8) -> bool {
        if seat == 0 {
            t.folded0
        } else {
            t.folded1
        }
    }

    fn all_in_of(ref t: Table, seat: u8) -> bool {
        if seat == 0 {
            t.all_in0
        } else {
            t.all_in1
        }
    }

    fn set_all_in(ref t: Table, seat: u8, value: bool) {
        if seat == 0 {
            t.all_in0 = value;
        } else {
            t.all_in1 = value;
        }
    }
}

#[cfg(test)]
mod tests {
    use carmine::helpers::cards::{commit_hash, settle_winner};
    use carmine::helpers::fees::{chips_to_strk, open_fee};
    use carmine::mock_strk::{IMockStrkDispatcher, IMockStrkDispatcherTrait};
    use carmine::models::{Config, Table, m_Config, m_Counter, m_Table};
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
        actions.commit(id, commit_hash(7, 11));
        testing::set_contract_address(guest);
        actions.commit(id, commit_hash(99, 22));
        (world, actions, id, token)
    }

    #[test]
    fn test_fold_pays_the_other_seat() {
        let (mut world, actions, id, token) = seat_two();
        let host = player(0x111);
        testing::set_contract_address(host);
        actions.fold(id);
        let table: Table = world.read_model(id);
        assert(table.stack0 == 990, 'stack0');
        assert(table.stack1 == 1009, 'stack1');
        assert(table.pot == 0, 'pot');
        assert(table.winner == 1, 'winner');
        assert(table.settled, 'settled');
        assert(table.seed0 == 0, 'seed hidden');
        assert(table.host_earned + table.dev_earned == chips_to_strk(1, BUY), 'rake strk');
        let erc = IMockStrkDispatcher { contract_address: token };
        assert(erc.balance_of(dev_player()) >= open_fee(), 'open fee');
    }

    #[test]
    fn test_showdown_uses_the_evaluator() {
        let (mut world, actions, id, _) = seat_two();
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
        assert(mid.seed0 == 7, 'seed stored');
        assert(!mid.settled, 'wait guest');
        testing::set_contract_address(guest);
        actions.reveal(id, 99, 22);
        let table: Table = world.read_model(id);
        let winner = settle_winner(7, 99, 0, 1);
        assert(table.winner == winner, 'winner');
        assert(table.settled, 'settled');
        assert(table.stack0 + table.stack1 == 1998, 'chips');
        if winner == 0 {
            assert(table.stack0 == 1018, 'paid host');
        } else if winner == 1 {
            assert(table.stack1 == 1018, 'paid guest');
        } else {
            assert(table.stack0 == 999, 'split');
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
        actions.commit(id, 0);
    }

    #[test]
    #[should_panic(expected: ('table full', 'ENTRYPOINT_FAILED'))]
    fn test_a_third_player_cannot_join() {
        let (_, actions, id, _) = seat_two();
        let other = player(0x333);
        testing::set_contract_address(other);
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
        let (mut world, actions, id, token) = seat_two();
        let host = player(0x111);
        testing::set_contract_address(host);
        actions.fold(id);
        let before = IMockStrkDispatcher { contract_address: token }.balance_of(host);
        actions.cash_out(id);
        let table: Table = world.read_model(id);
        assert(table.cash0, 'cashed');
        assert(table.stack0 == 0, 'stack out');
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
