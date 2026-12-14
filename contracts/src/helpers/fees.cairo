//! Table fees. Chips stay the betting unit. STRK follows the same chip share.

pub const STACK: u32 = 1000;
pub const RAKE_BPS: u16 = 500;
pub const HOST_SHARE_BPS: u16 = 6000;
pub const BPS: u256 = 10000;

pub fn open_fee() -> u256 {
    2 * pow10_18()
}

pub fn min_buy_in() -> u256 {
    pow10_18()
}

pub fn rake_chips(pot: u32, rake_bps: u16) -> u32 {
    let raw: u64 = pot.into() * rake_bps.into() / 10000;
    raw.try_into().unwrap()
}

pub fn chips_to_strk(chips: u32, buy_in: u256) -> u256 {
    chips.into() * buy_in / STACK.into()
}

pub fn split_rake(rake: u256, host_share_bps: u16) -> (u256, u256) {
    let host = rake * host_share_bps.into() / BPS;
    (host, rake - host)
}

fn pow10_18() -> u256 {
    1_000_000_000_000_000_000
}

#[cfg(test)]
mod tests {
    use super::{chips_to_strk, min_buy_in, open_fee, rake_chips, split_rake};

    #[test]
    fn rake_is_five_percent_of_the_pot() {
        assert(rake_chips(20, 500) == 1, 'rake 20');
        assert(rake_chips(30, 500) == 1, 'rake 30');
        assert(rake_chips(0, 500) == 0, 'rake 0');
    }

    #[test]
    fn host_keeps_sixty_percent_of_the_rake() {
        let (host, dev) = split_rake(1000, 6000);
        assert(host == 600, 'host');
        assert(dev == 400, 'dev');
        let (host0, dev0) = split_rake(1, 6000);
        assert(host0 == 0, 'dust host');
        assert(dev0 == 1, 'dust dev');
    }

    #[test]
    fn a_chip_maps_onto_the_buy_in() {
        let buy = min_buy_in();
        assert(chips_to_strk(1000, buy) == buy, 'full stack');
        assert(chips_to_strk(1, buy) == buy / 1000, 'one chip');
        assert(open_fee() == 2 * buy, 'open fee');
    }
}
