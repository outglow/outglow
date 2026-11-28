use std::collections::HashSet;
use std::path::PathBuf;

use webemu::layout::*;
use webemu::records::Ring;

fn gen_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../site/src/emulator/protocol.gen.ts")
}

#[test]
fn every_observation_field_has_its_own_indices_below_the_length() {
    let mut used = HashSet::new();
    let mut names = HashSet::new();
    for f in OBS.iter() {
        assert!(f.len > 0, "{}", f.name);
        assert!(names.insert(f.name), "{} twice", f.name);
        for i in f.index..f.index + f.len {
            assert!(i < OBS_LEN, "{} at {i}", f.name);
            assert!(used.insert(i), "{} overlaps at {i}", f.name);
        }
    }
}

#[test]
fn every_ble_field_has_its_own_index_below_the_length() {
    let mut used = HashSet::new();
    for f in BLE_OBS.iter() {
        assert!(f.len == 1 && f.index < BLE_OBS_LEN, "{}", f.name);
        assert!(used.insert(f.index), "{} shares its index", f.name);
    }
    assert_eq!(used.len(), BLE_OBS_LEN);
    let ops: HashSet<u8> = BLE_OPS.iter().map(|k| k.1).collect();
    assert_eq!(ops.len(), BLE_OPS.len());
}

#[test]
fn every_pin_and_pwm_field_has_its_own_index_inside_its_stride() {
    for (table, stride) in [(&PIN, PIN_STRIDE), (&PWM, PWM_STRIDE)] {
        let mut seen = HashSet::new();
        for f in table.iter() {
            assert!(f.index < stride && f.len == 1, "{}", f.name);
            assert!(seen.insert(f.index), "{} shares its index", f.name);
        }
    }
    assert_eq!(PINS_LEN, OBS_PINS * PIN_STRIDE + PWM_CHANNELS * PWM_STRIDE);
}

#[test]
fn every_record_slot_lies_apart_and_inside_its_fixed_part() {
    let fixed = [
        ("BUF_HEAD", BUF_HEAD_LEN),
        ("REC_HEAD", REC_HEAD_LEN),
        ("FRAME", FRAME_LEN),
        ("LAYERS", LAYERS_LEN),
        ("RESET", RESET_LEN),
        ("JOINED", 10),
        ("WORLD", 0),
        ("STOPPED", 0),
        ("FIRMWARE", FIRMWARE_LEN),
        ("ZCL", ZCL_LEN),
        ("ATTRS", ATTRS_LEN),
        ("ATTR", ATTR_LEN),
        ("WAKE", WAKE_LEN),
        ("BLE_PDU", BLE_PDU_LEN),
        ("BLE_APP", BLE_APP_LEN),
        ("ADV", ADV_LEN),
        ("CHR", CHR_LEN - CHR_UUID_MAX),
    ];
    for (name, slots) in RECORDS.iter() {
        let len = fixed.iter().find(|x| x.0 == *name).map(|x| x.1).unwrap();
        let mut used = HashSet::new();
        for s in slots.iter() {
            if s.ty == Ty::Bytes {
                assert_eq!(s.at, len, "{name}.{}: the bytes follow the fixed part", s.name);
                continue;
            }
            for b in s.at..s.at + s.ty.size() {
                assert!(b < len, "{name}.{} at {b} past {len}", s.name);
                assert!(used.insert(b), "{name}.{} overlaps at {b}", s.name);
            }
        }
    }
    let kinds: HashSet<u8> = KINDS.iter().map(|k| k.1).collect();
    assert_eq!(kinds.len(), KINDS.len());
    let bits: Vec<u8> = WAKE_BITS.iter().map(|b| b.1).collect();
    assert_eq!(bits, tc32emu::WakeSource::ALL.map(|w| w.status()).to_vec());
    let codes: HashSet<i32> = ERRORS.iter().map(|k| k.1).collect();
    assert_eq!(codes.len(), ERRORS.len());
}

#[test]
fn protocol_gen_ts_is_current() {
    let want = protocol_ts();
    let path = gen_path();
    if std::env::var_os("WEBEMU_WRITE_PROTOCOL").is_some() {
        std::fs::write(&path, &want).unwrap();
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(have == want, "{} differs from layout.rs: WEBEMU_WRITE_PROTOCOL=1 cargo test rewrites it", path.display());
}

#[test]
fn names_gen_ts_is_current() {
    let want = webemu::zcl::names_ts();
    let path = gen_path().with_file_name("names.gen.ts");
    if std::env::var_os("WEBEMU_WRITE_PROTOCOL").is_some() {
        std::fs::write(&path, &want).unwrap();
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(have == want, "{} differs from zcl.rs: WEBEMU_WRITE_PROTOCOL=1 cargo test rewrites it", path.display());
}

#[test]
fn fwlog_gen_ts_is_current() {
    let want = webemu::fwlog::fwlog_ts();
    let path = gen_path().with_file_name("fwlog.gen.ts");
    if std::env::var_os("WEBEMU_WRITE_PROTOCOL").is_some() {
        std::fs::write(&path, &want).unwrap();
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(have == want, "{} differs from crates/zigbee/src/fwlog.rs: WEBEMU_WRITE_PROTOCOL=1 cargo test rewrites it", path.display());
}

#[test]
fn every_name_table_has_each_key_once() {
    use webemu::zcl::*;
    fn once<K: std::hash::Hash + Eq + std::fmt::Debug>(what: &str, keys: impl IntoIterator<Item = K>) {
        let mut seen = HashSet::new();
        for k in keys {
            assert!(seen.insert(format!("{k:?}")), "{what}: {k:?} twice");
        }
    }
    once("clusters", CLUSTERS.iter().map(|x| x.0));
    once("general", GENERAL.iter().map(|x| x.0));
    once("specific", SPECIFIC.iter().map(|x| (x.0, x.1, x.2)));
    once("attributes", ATTR_NAMES.iter().map(|x| (x.0, x.1)));
    once("status", STATUS.iter().map(|x| x.0));
    once("types", TYPES.iter().map(|x| x.0));
    once("zdo", ZDO.iter().map(|x| x.0));
    for cl in SPECIFIC.iter().map(|x| x.0).chain(ATTR_NAMES.iter().map(|x| x.0).filter(|&c| c != GLOBAL)) {
        assert!(CLUSTERS.iter().any(|c| c.0 == cl), "cluster {cl:#06x} has no name");
    }
}

type Parsed = (u8, u32, Vec<u8>);

fn records(buf: &[u8]) -> (u32, u32, Vec<Parsed>) {
    let u32_at = |i: usize| u32::from_le_bytes(buf[i..i + 4].try_into().unwrap());
    let (count, dropped, first, bytes) = (u32_at(0), u32_at(4), u32_at(8), u32_at(12));
    assert_eq!(bytes as usize, buf.len());
    let mut v = Vec::new();
    let mut at = BUF_HEAD_LEN;
    while at < buf.len() {
        let len = u16::from_le_bytes([buf[at + 2], buf[at + 3]]) as usize;
        let seq = u32_at(at + 4);
        v.push((buf[at], seq, buf[at + REC_HEAD_LEN..at + REC_HEAD_LEN + len].to_vec()));
        at += REC_HEAD_LEN + len;
    }
    assert_eq!(v.len(), count as usize);
    if let Some(r) = v.first() {
        assert_eq!(r.1, first);
    }
    (count, dropped, v)
}

#[test]
fn a_small_ring_drops_the_oldest_records_and_counts_them() {
    let mut r = Ring::new(5 * (REC_HEAD_LEN + 4));
    for i in 0..12u32 {
        r.push(0, K_RESET, i as f64, i.to_le_bytes().to_vec());
    }
    let mut out = Vec::new();
    r.take_into(&mut out);
    let (count, dropped, v) = records(&out);
    assert_eq!((count, dropped), (5, 7));
    let seqs: Vec<u32> = v.iter().map(|x| x.1).collect();
    assert_eq!(seqs, vec![7, 8, 9, 10, 11]);
    let bodies: Vec<u32> = v.iter().map(|x| u32::from_le_bytes(x.2[..4].try_into().unwrap())).collect();
    assert_eq!(bodies, seqs);
    r.take_into(&mut out);
    let (count, dropped, _) = records(&out);
    assert_eq!((count, dropped), (0, 7));
    assert_eq!(u32::from_le_bytes(out[8..12].try_into().unwrap()), 12);
}
