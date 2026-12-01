use super::*;

#[test]
fn every_event_has_its_own_identifier() {
    for (i, a) in EVENTS.iter().enumerate() {
        assert!(EVENTS[i + 1..].iter().all(|b| b.id != a.id), "{} and another event share {:#x}", a.name, a.id);
        assert!(EVENTS[i + 1..].iter().all(|b| b.name != a.name), "{} twice", a.name);
    }
    assert!(EVENTS.len() > 60);
}

fn placeholders(text: &str) -> impl Iterator<Item = &str> {
    text.split('{').skip(1).map(|s| s.split_once('}').map_or(s, |x| x.0))
}

#[test]
fn the_words_of_an_event_name_only_its_arguments_and_each_argument_has_a_field_of_its_own() {
    for d in EVENTS {
        for p in placeholders(d.text) {
            assert!(d.args.iter().any(|a| a.name == p), "{}: {{{p}}} is not an argument", d.name);
        }
        for (i, a) in d.args.iter().enumerate() {
            assert!(d.args[i + 1..].iter().all(|b| b.slot != a.slot), "{}: two arguments in {}", d.name, a.slot.name());
            if let Show::Enum(e) = a.show {
                assert!(values(e).is_some(), "{}: no enumeration {e}", d.name);
            }
        }
    }
}

#[test]
fn every_enumeration_names_each_value_once() {
    for (i, (name, v)) in ENUMS.iter().enumerate() {
        assert!(ENUMS[i + 1..].iter().all(|e| e.0 != *name), "{name} twice");
        for (j, x) in v.iter().enumerate() {
            assert!(v[j + 1..].iter().all(|y| y.0 != x.0), "{name}: {} twice", x.0);
        }
    }
}

#[test]
fn a_level_can_depend_on_the_detail() {
    let tx = def(id::TX).unwrap();
    assert_eq!(tx.level_of(trace::TX_OK), Level::Debug);
    assert_eq!(tx.level_of(trace::TX_NO_ACK), Level::Warn);
    assert_eq!(def(id::STATE).unwrap().level_of(3), Level::Info);
    assert_eq!(def(DIAG + diag::UP).unwrap().name, "DIAG_UP");
    assert!(def(0xff).is_none());
}

#[test]
fn the_ring_keeps_an_event_in_four_words() {
    let t = Trace { kind: 0x12, detail: 0x34, seq: 0x56, src: 0x789a, peer: 0xbcde, aux: 0xf012_3456 };
    let w = ring::encode(0x1010, &t);
    assert_eq!(w, [0x1010, 0x0056_3412, 0xbcde_789a, 0xf012_3456]);
    assert_eq!(ring::decode(w), (0x1010, t));
    assert_eq!(ring::at(0), 8);
    assert_eq!(ring::at(ring::ENTRIES as u32 + 1), 8 + 16);
    assert_eq!(ring::LEN, 8_200);
    assert_eq!(Slot::Aux.of(&t), 0xf012_3456);
    assert_eq!(Slot::Src.bits() + Slot::Detail.bits(), 24);
}

struct Counting(usize);

impl crate::hal::Platform for Counting {
    fn reset_cause(&mut self) -> ResetCause {
        ResetCause::PowerOn
    }

    fn counters(&mut self) -> crate::hal::HalCounters {
        crate::hal::HalCounters::default()
    }

    fn trace(&mut self, _ev: Trace) {
        self.0 += 1;
    }
}

#[test]
fn the_macro_writes_an_event_only_with_the_feature_and_evaluates_nothing_without() {
    let h = &mut Counting(0);
    #[allow(unused_mut)]
    let mut evaluated = 0;
    crate::fwlog!(h, scan({
        evaluated += 1;
        11
    }));
    assert_eq!((h.0, evaluated), if cfg!(feature = "fwlog") { (1, 1) } else { (0, 0) });
}

#[cfg(feature = "fwlog")]
#[test]
fn a_constructor_puts_each_argument_in_its_field() {
    let t = ev::state(State::Scan, State::Up, why::HOME_FOUND);
    assert_eq!(t, Trace { kind: id::STATE, detail: State::Scan as u8, seq: State::Up as u8, src: why::HOME_FOUND as u16, ..Trace::default() });
    let t = ev::zcl(1, 2, 0x1234, 0x0006, 0x11);
    assert_eq!((t.detail, t.seq, t.src, t.peer, t.aux), (1, 2, 0x1234, 6, 0x11));
    assert_eq!(ev::diag(diag::NEIGHBOR_ADDED, 7, 8), Trace { kind: DIAG + diag::NEIGHBOR_ADDED, src: 7, peer: 8, ..Trace::default() });
    assert_eq!(ev::nv_erase().kind, id::NV_ERASE);
}

#[test]
fn the_names_of_levels_subsystems_slots_and_shows_are_those_the_viewers_read() {
    assert_eq!(Level::ALL.map(Level::name), ["error", "warn", "info", "debug"]);
    let subs = ["sys", "net", "nbr", "route", "child", "sec", "nv", "zcl", "light", "report", "ota", "frame", "mac", "flash", "ble"];
    assert_eq!(Sub::ALL.map(Sub::name), subs);
    let slots = [Slot::Detail, Slot::Seq, Slot::Src, Slot::Peer, Slot::Aux];
    assert_eq!(slots.map(Slot::name), ["detail", "seq", "src", "peer", "aux"]);
    assert_eq!(slots.map(Slot::bits), [8, 8, 16, 16, 32]);
    let t = Trace { kind: 1, detail: 2, seq: 3, src: 4, peer: 5, aux: 6 };
    assert_eq!(slots.map(|s| s.of(&t)), [2, 3, 4, 5, 6]);
    let shows = [Show::Dec, Show::Hex, Show::Addr, Show::Signed, Show::Enum("x"), Show::Cluster, Show::Command, Show::TxAux, Show::Ticks];
    assert_eq!(shows.map(Show::name), ["dec", "hex", "addr", "signed", "enum", "cluster", "command", "txaux", "ticks"]);
}
