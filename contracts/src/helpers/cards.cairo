//! Same shuffle and hand score as the motor client.
//! A card is `suit * 13 + rank`. Rank 0 is a deuce, rank 12 is an ace.
//! Suits are spades, hearts, diamonds, clubs.

use core::num::traits::{WrappingAdd, WrappingMul};
use core::poseidon::poseidon_hash_span;

pub fn commit_hash(seed: u64, salt: u64) -> felt252 {
    poseidon_hash_span(array![seed.into(), salt.into()].span())
}

pub fn splitmix(x: u64) -> u64 {
    let x = x.wrapping_add(0x9E3779B97F4A7C15);
    let mut z = x;
    z = (z ^ (z / 0x40000000)).wrapping_mul(0xBF58476D1CE4E5B9);
    z = (z ^ (z / 0x8000000)).wrapping_mul(0x94D049BB133111EB);
    z ^ (z / 0x80000000)
}

fn rotl17(x: u64) -> u64 {
    let hi = x / 0x800000000000;
    let lo = x % 0x800000000000;
    lo.wrapping_mul(131072) + hi
}

pub fn mix_seed(seed0: u64, seed1: u64, hand_no: u32) -> u64 {
    let hand: u64 = hand_no.into();
    splitmix(seed0 ^ rotl17(seed1) ^ hand.wrapping_mul(0x9E3779B97F4A7C15))
}

/// Fold every revealed seed into one shuffle key. Order is seat order.
pub fn mix_seeds(seeds: Span<u64>, hand_no: u32) -> u64 {
    let mut mix: u64 = hand_no.into();
    let mut i: u32 = 0;
    while i < seeds.len() {
        mix = splitmix(mix ^ *seeds.at(i));
        i += 1;
    }
    mix
}

pub fn shuffle(seed: u64) -> Array<u8> {
    let mut deck: Array<u8> = ArrayTrait::new();
    let mut n: u32 = 0;
    while n < 52 {
        deck.append(n.try_into().unwrap());
        n += 1;
    }
    let mut x = seed;
    let mut i: u32 = 51;
    while i != 0 {
        x = splitmix(x);
        let j_u: u64 = x % (i.into() + 1);
        let j: u32 = j_u.try_into().unwrap();
        deck = swap_at(deck, i, j);
        i -= 1;
    }
    deck
}

fn swap_at(deck: Array<u8>, i: u32, j: u32) -> Array<u8> {
    let span = deck.span();
    let vi = *span.at(i);
    let vj = *span.at(j);
    let mut out: Array<u8> = ArrayTrait::new();
    let mut k: u32 = 0;
    while k < 52 {
        if k == i {
            out.append(vj);
        } else if k == j {
            out.append(vi);
        } else {
            out.append(*span.at(k));
        }
        k += 1;
    }
    out
}

/// Score one seated hand. Deal starts left of the button and goes around `players` seats.
pub fn seat_score(deck: @Array<u8>, button: u8, seat: u8, players: u8) -> u32 {
    let (h0, h1) = hole_of(deck, button, seat, players);
    let board = board_of(deck, players);
    best7(h0, h1, @board)
}

fn board_of(deck: @Array<u8>, players: u8) -> Array<u8> {
    let base: u32 = (players * 2).into();
    array![
        *deck.at(base + 1),
        *deck.at(base + 2),
        *deck.at(base + 3),
        *deck.at(base + 5),
        *deck.at(base + 7),
    ]
}

fn hole_of(deck: @Array<u8>, button: u8, seat: u8, players: u8) -> (u8, u8) {
    let mut order: u8 = 0;
    let mut step: u8 = 1;
    while step <= players {
        let idx = (button + step) % players;
        if idx == seat {
            order = step - 1;
        }
        step += 1;
    }
    let first: u32 = order.into();
    let second: u32 = (players + order).into();
    (*deck.at(first), *deck.at(second))
}

fn best7(h0: u8, h1: u8, board: @Array<u8>) -> u32 {
    let mut cards: Array<u8> = ArrayTrait::new();
    cards.append(h0);
    cards.append(h1);
    cards.append(*board.at(0));
    cards.append(*board.at(1));
    cards.append(*board.at(2));
    cards.append(*board.at(3));
    cards.append(*board.at(4));
    let mut best = 0_u32;
    let mut i = 0_u32;
    while i < 21 {
        let (a, b, c, d, e) = combo(i);
        let score = score5(
            *cards.at(a), *cards.at(b), *cards.at(c), *cards.at(d), *cards.at(e),
        );
        if score > best {
            best = score;
        }
        i += 1;
    }
    best
}

fn combo(i: u32) -> (u32, u32, u32, u32, u32) {
    if i == 0 {
        (0, 1, 2, 3, 4)
    } else if i == 1 {
        (0, 1, 2, 3, 5)
    } else if i == 2 {
        (0, 1, 2, 3, 6)
    } else if i == 3 {
        (0, 1, 2, 4, 5)
    } else if i == 4 {
        (0, 1, 2, 4, 6)
    } else if i == 5 {
        (0, 1, 2, 5, 6)
    } else if i == 6 {
        (0, 1, 3, 4, 5)
    } else if i == 7 {
        (0, 1, 3, 4, 6)
    } else if i == 8 {
        (0, 1, 3, 5, 6)
    } else if i == 9 {
        (0, 1, 4, 5, 6)
    } else if i == 10 {
        (0, 2, 3, 4, 5)
    } else if i == 11 {
        (0, 2, 3, 4, 6)
    } else if i == 12 {
        (0, 2, 3, 5, 6)
    } else if i == 13 {
        (0, 2, 4, 5, 6)
    } else if i == 14 {
        (0, 3, 4, 5, 6)
    } else if i == 15 {
        (1, 2, 3, 4, 5)
    } else if i == 16 {
        (1, 2, 3, 4, 6)
    } else if i == 17 {
        (1, 2, 3, 5, 6)
    } else if i == 18 {
        (1, 2, 4, 5, 6)
    } else if i == 19 {
        (1, 3, 4, 5, 6)
    } else {
        (2, 3, 4, 5, 6)
    }
}

fn score5(c0: u8, c1: u8, c2: u8, c3: u8, c4: u8) -> u32 {
    let (r0, r1, r2, r3, r4) = sort5(
        rank_of(c0), rank_of(c1), rank_of(c2), rank_of(c3), rank_of(c4),
    );
    let s0 = suit_of(c0);
    let flush = suit_of(c1) == s0 && suit_of(c2) == s0 && suit_of(c3) == s0 && suit_of(c4) == s0;
    let straight = straight_high(r0, r1, r2, r3, r4);
    if flush {
        match straight {
            Option::Some(high) => { return cat(8, high.into()); },
            Option::None => {},
        }
    }
    let mut quads: u8 = 255;
    let mut trips: u8 = 255;
    let mut pair0: u8 = 255;
    let mut pair1: u8 = 255;
    let mut pair_n: u8 = 0;
    let mut k0: u8 = 0;
    let mut k1: u8 = 0;
    let mut k2: u8 = 0;
    let mut kick_n: u8 = 0;
    let mut rank: u8 = 12;
    let mut scanning = true;
    while scanning {
        let c = count_of(rank, r0, r1, r2, r3, r4);
        if c == 4 {
            quads = rank;
        } else if c == 3 {
            trips = rank;
        } else if c == 2 {
            if pair_n == 0 {
                pair0 = rank;
            } else if pair_n == 1 {
                pair1 = rank;
            }
            pair_n += 1;
        } else if c == 1 {
            if kick_n == 0 {
                k0 = rank;
            } else if kick_n == 1 {
                k1 = rank;
            } else if kick_n == 2 {
                k2 = rank;
            }
            kick_n += 1;
        }
        if rank == 0 {
            scanning = false;
        } else {
            rank -= 1;
        }
    }
    if quads != 255 {
        return cat(7, quads.into() * 16 + k0.into());
    }
    if trips != 255 && pair0 != 255 {
        return cat(6, trips.into() * 16 + pair0.into());
    }
    if flush {
        return cat(5, pack_desc(r0, r1, r2, r3, r4));
    }
    match straight {
        Option::Some(high) => { return cat(4, high.into()); },
        Option::None => {},
    }
    if trips != 255 {
        return cat(3, trips.into() * 256 + k0.into() * 16 + k1.into());
    }
    if pair_n == 2 {
        return cat(2, pair0.into() * 256 + pair1.into() * 16 + k0.into());
    }
    if pair_n == 1 {
        return cat(1, pair0.into() * 4096 + k0.into() * 256 + k1.into() * 16 + k2.into());
    }
    cat(0, pack_desc(r0, r1, r2, r3, r4))
}

fn rank_of(id: u8) -> u8 {
    id % 13
}

fn suit_of(id: u8) -> u8 {
    id / 13
}

fn sort5(mut a: u8, mut b: u8, mut c: u8, mut d: u8, mut e: u8) -> (u8, u8, u8, u8, u8) {
    let mut n = 0_u8;
    while n < 5 {
        if a > b {
            let t = a;
            a = b;
            b = t;
        }
        if b > c {
            let t = b;
            b = c;
            c = t;
        }
        if c > d {
            let t = c;
            c = d;
            d = t;
        }
        if d > e {
            let t = d;
            d = e;
            e = t;
        }
        n += 1;
    }
    (a, b, c, d, e)
}

fn count_of(rank: u8, a: u8, b: u8, c: u8, d: u8, e: u8) -> u8 {
    let mut n = 0_u8;
    if a == rank {
        n += 1;
    }
    if b == rank {
        n += 1;
    }
    if c == rank {
        n += 1;
    }
    if d == rank {
        n += 1;
    }
    if e == rank {
        n += 1;
    }
    n
}

fn straight_high(a: u8, b: u8, c: u8, d: u8, e: u8) -> Option<u8> {
    if a + 1 == b && b + 1 == c && c + 1 == d && d + 1 == e {
        return Option::Some(e);
    }
    if a == 0 && b == 1 && c == 2 && d == 3 && e == 12 {
        return Option::Some(3);
    }
    Option::None
}

fn pack_desc(a: u8, b: u8, c: u8, d: u8, e: u8) -> u32 {
    let mut p: u32 = e.into();
    p = p * 16 + d.into();
    p = p * 16 + c.into();
    p = p * 16 + b.into();
    p * 16 + a.into()
}

fn cat(category: u32, kick: u32) -> u32 {
    category * 1048576 + kick
}

#[cfg(test)]
mod tests {
    use super::{mix_seed, score5, shuffle, splitmix};

    #[test]
    fn splitmix_matches_the_motor() {
        assert(splitmix(1) == 0x910a2dec89025cc1, 'splitmix');
    }

    #[test]
    fn shuffle_matches_the_motor() {
        let d = shuffle(1);
        assert(*d.at(0) == 11, 'c0');
        assert(*d.at(1) == 32, 'c1');
        assert(*d.at(2) == 43, 'c2');
        assert(*d.at(3) == 41, 'c3');
        assert(*d.at(4) == 47, 'c4');
        assert(*d.at(5) == 35, 'c5');
        assert(*d.at(6) == 20, 'c6');
        assert(*d.at(7) == 39, 'c7');
    }

    #[test]
    fn deal_matches_the_motor() {
        let d = shuffle(mix_seed(7, 99, 1));
        assert(*d.at(0) == 5, 'h0');
        assert(*d.at(8) == 34, 'hero');
        assert(*d.at(17) == 7, 'hero2');
        let board = super::board_of(@d, 9);
        assert(*board.at(0) == 31, 'b0');
        assert(*board.at(1) == 51, 'b1');
        assert(*board.at(2) == 4, 'b2');
        assert(*board.at(3) == 17, 'b3');
        assert(*board.at(4) == 40, 'b4');
    }

    #[test]
    fn royal_beats_wheel_and_quads() {
        let royal = score5(21, 22, 23, 24, 25);
        let wheel = score5(12, 0, 1, 2, 3);
        let quads = score5(12, 25, 38, 51, 0);
        assert(royal == 8388620, 'royal');
        assert(wheel == 8388611, 'wheel');
        assert(quads == 7340224, 'quads');
        assert(royal > wheel, 'royal wheel');
        assert(wheel > quads, 'wheel quads');
    }
}
