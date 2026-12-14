//! Test token. `sozo test` compiles this module only for tests.
//! A public mint is safe here because the published world never deploys it.

#[starknet::interface]
pub trait IMockStrk<T> {
    fn mint(ref self: T, to: starknet::ContractAddress, amount: u256);
    fn approve(ref self: T, spender: starknet::ContractAddress, amount: u256) -> bool;
    fn transfer(ref self: T, recipient: starknet::ContractAddress, amount: u256) -> bool;
    fn transfer_from(
        ref self: T,
        sender: starknet::ContractAddress,
        recipient: starknet::ContractAddress,
        amount: u256,
    ) -> bool;
    fn balance_of(self: @T, account: starknet::ContractAddress) -> u256;
}

#[starknet::contract]
pub mod mock_strk {
    use starknet::storage::{
        Map, StoragePathEntry, StoragePointerReadAccess, StoragePointerWriteAccess,
    };
    use starknet::{ContractAddress, get_caller_address};
    use super::IMockStrk;

    #[storage]
    struct Storage {
        balances: Map<ContractAddress, u256>,
        allowances: Map<(ContractAddress, ContractAddress), u256>,
    }

    #[abi(embed_v0)]
    impl MockImpl of IMockStrk<ContractState> {
        fn mint(ref self: ContractState, to: ContractAddress, amount: u256) {
            let next = self.balances.entry(to).read() + amount;
            self.balances.entry(to).write(next);
        }

        fn approve(ref self: ContractState, spender: ContractAddress, amount: u256) -> bool {
            let owner = get_caller_address();
            self.allowances.entry((owner, spender)).write(amount);
            true
        }

        fn transfer(ref self: ContractState, recipient: ContractAddress, amount: u256) -> bool {
            let sender = get_caller_address();
            self.pull(sender, recipient, amount);
            true
        }

        fn transfer_from(
            ref self: ContractState,
            sender: ContractAddress,
            recipient: ContractAddress,
            amount: u256,
        ) -> bool {
            let spender = get_caller_address();
            let allowed = self.allowances.entry((sender, spender)).read();
            assert(allowed >= amount, 'allowance');
            self.allowances.entry((sender, spender)).write(allowed - amount);
            self.pull(sender, recipient, amount);
            true
        }

        fn balance_of(self: @ContractState, account: ContractAddress) -> u256 {
            self.balances.entry(account).read()
        }
    }

    #[generate_trait]
    impl Internal of InternalTrait {
        fn pull(
            ref self: ContractState,
            sender: ContractAddress,
            recipient: ContractAddress,
            amount: u256,
        ) {
            let from = self.balances.entry(sender).read();
            assert(from >= amount, 'balance');
            self.balances.entry(sender).write(from - amount);
            let to = self.balances.entry(recipient).read();
            self.balances.entry(recipient).write(to + amount);
        }
    }
}
