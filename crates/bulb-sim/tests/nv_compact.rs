use memcap as _;
use std::collections::BTreeMap;

use bulb_core::nv::{NvLog, MAX_ITEM};
use bulb_sim::cut::{cuts, Rng};
use bulb_sim::{FlashOp, NorFlash};

const SECTORS: [usize; 2] = [0xF_1000, 0xF_2000];
const SIZE: usize = 0x1000;
const N: usize = 22;
type Nv = NvLog<NorFlash, N>;
type Items = BTreeMap<u8, Vec<u8>>;

fn medium() -> NorFlash {
    NorFlash::new(SECTORS[0], 2 * SIZE, SIZE)
}

fn open(f: &NorFlash) -> Nv {
    NvLog::new(f.clone(), SECTORS, SIZE, || {})
}

fn all(f: &NorFlash) -> Items {
    let mut out = Items::new();
    open(f).each(|id, d| {
        out.insert(id, d.to_vec());
    });
    out
}

fn item(rng: &mut Rng, id: u8) -> Vec<u8> {
    let len = 1 + (rng.next() as usize) % MAX_ITEM;
    (0..len).map(|i| rng.byte() ^ id ^ i as u8).collect()
}

fn filled(f: &NorFlash, rng: &mut Rng) -> (Nv, Items) {
    let mut nv = open(f);
    assert!(nv.untidy() && !nv.fits(1, 1), "a blank log has no room until it is formatted");
    nv.compact();
    let mut model = Items::new();
    loop {
        let id = 1 + (rng.next() % (N as u64 - 1)) as u8;
        let data = item(rng, id);
        if !nv.try_store(id, &data) {
            return (nv, model);
        }
        model.insert(id, data);
    }
}

#[test]
fn a_full_sector_refuses_a_record_and_erases_nothing_until_compact() {
    for seed in 1..=8u64 {
        let f = medium();
        let mut rng = Rng(0xC0_4AC7 + seed * 7919);
        let (mut nv, mut model) = filled(&f, &mut rng);
        f.clear_ops();
        let big = vec![0x5A; MAX_ITEM];
        assert!(!nv.fits(1, big.len()), "seed {seed}");
        assert!(!nv.try_store(3, &big), "seed {seed}: no room before compact()");
        assert!(!nv.try_store_pair((2, &[1; 8]), (3, &big)), "seed {seed}: no room for the pair either");
        assert_eq!((f.erases(), f.programs()), (0, 0), "seed {seed}: nothing erased or written by a refused record");
        assert_eq!(all(&f), model, "seed {seed}: the log as it was");
        assert!(nv.untidy(), "seed {seed}: a full sector asks for housekeeping");
        nv.compact();
        assert!(f.erases() <= 1, "seed {seed}: one sector erased at most");
        assert_eq!(all(&f), model, "seed {seed}: every newest record kept by the compaction");
        assert!(!nv.untidy(), "seed {seed}: no second compaction before a write");
        assert!(nv.try_store(3, &big), "seed {seed}: room after compact()");
        assert!(nv.try_store_pair((2, &[1; 8]), (4, &[4; 20])), "seed {seed}");
        model.insert(3, big.clone());
        model.insert(2, vec![1; 8]);
        model.insert(4, vec![4; 20]);
        assert_eq!(all(&f), model, "seed {seed}: every newest record and the new ones");
    }
}

#[test]
fn a_record_that_fits_is_stored_without_an_erase_and_an_invalid_one_is_ignored_as_by_store() {
    let f = medium();
    let mut nv = open(&f);
    nv.compact();
    f.clear_ops();
    assert!(nv.try_store(1, &[1, 2, 3]));
    assert!(nv.try_store(2, &[]), "an empty record is ignored, as store ignores it");
    assert!(nv.try_store(2, &[0; MAX_ITEM + 1]), "a record over the limit is ignored, as store ignores it");
    assert!(nv.try_store_pair((5, &[5; 8]), (6, &[6; 100])));
    assert_eq!(f.erases(), 0);
    assert_eq!(all(&f), Items::from([(1, vec![1, 2, 3]), (5, vec![5; 8]), (6, vec![6; 100])]));
}

#[test]
fn the_log_is_untidy_from_three_quarters_and_tidy_again_after_compact_until_the_next_write() {
    let f = medium();
    let mut nv = open(&f);
    nv.compact();
    assert!(!nv.untidy());
    let mut id = 1;
    while !nv.untidy() {
        assert!(nv.try_store(id, &[id; 100]));
        id = id % 4 + 1;
    }
    assert!(!nv.fits(0, SIZE / 4 + 1), "untidy at three quarters full, not before");
    nv.compact();
    assert!(!nv.untidy());
    assert!(nv.fits(0, SIZE / 2), "four records of 103 octets left");
    assert!(nv.try_store(1, &[9; 4]));
    assert!(!nv.untidy(), "a compacted log far from full");
}

#[test]
fn a_power_cut_at_every_byte_of_compact_leaves_a_readable_log_with_every_record() {
    let (mut states, mut lost) = (0usize, Vec::new());
    for seed in 1..=6u64 {
        let f = medium();
        let mut rng = Rng(0xC0_C0FF + seed * 104_729);
        let (mut nv, model) = filled(&f, &mut rng);
        if seed % 2 == 0 {
            nv.compact();
            filled_on(&mut nv, &mut rng);
        }
        let model = if seed % 2 == 0 { all(&f) } else { model };
        let before = f.snapshot();
        f.clear_ops();
        nv.compact();
        let ops = f.ops();
        assert!(ops.iter().any(|o| matches!(o, FlashOp::Erase { .. })) == (seed % 2 == 0), "seed {seed}: the spare erased when it is not blank");
        let replay = before.snapshot();
        for (j, op) in ops.iter().enumerate() {
            for (label, cut) in cuts(&replay, op, &mut rng) {
                states += 1;
                if all(&cut) != model {
                    lost.push(format!("seed {seed}: cut {label} in op {j}/{}", ops.len()));
                }
                let mut again = open(&cut);
                let probe = [0x42u8; 7];
                again.store(5, &probe);
                let mut want = model.clone();
                want.insert(5, probe.to_vec());
                if all(&cut) != want {
                    lost.push(format!("seed {seed}: a store after cut {label} in op {j}"));
                }
            }
            replay.apply(op);
        }
        assert_eq!(all(&f), model, "seed {seed}");
    }
    eprintln!("NvLog compact(): {states} cut states, {} lost", lost.len());
    assert!(lost.is_empty(), "{lost:#?}");
}

fn filled_on(nv: &mut Nv, rng: &mut Rng) {
    loop {
        let id = 1 + (rng.next() % (N as u64 - 1)) as u8;
        if !nv.try_store(id, &item(rng, id)) {
            return;
        }
    }
}
