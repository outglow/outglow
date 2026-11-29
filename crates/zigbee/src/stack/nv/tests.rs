use super::digest;
extern crate std;

#[test]
fn the_digest_is_32_bit_fnv_1a() {
    assert_eq!(digest(b""), 0x811C_9DC5);
    assert_eq!(digest(b"a"), 0xE40C_292C);
    assert_eq!(digest(b"foobar"), 0xBF9C_F968);
}

#[cfg(feature = "parent")]
#[test]
fn only_joined_children_are_stored() {
    let stored = |unjoined: bool| {
        let mut s = crate::stack::Stack::new(super::super::address_tests::Scripted { random: std::vec::Vec::new(), now: 1_000, sent: std::vec::Vec::new(), deaf: std::vec::Vec::new(), busy: false, attempts: 0, bx: None }, super::super::address_tests::IDENTITY);
        let c = &mut s.parent.children[0];
        (c.used, c.joined, c.ext, c.short) = (true, true, 0xA, 0x2000);
        if unjoined {
            let c = &mut s.parent.children[1];
            (c.used, c.joined, c.ext, c.short) = (true, false, 0xB, 0x2001);
        }
        s.store_children();
        s.parent.children_stored[0]
    };
    assert_eq!(stored(true), stored(false));
}

#[test]
fn a_default_blob_is_empty_and_takes_what_is_put() {
    let mut b = super::Blob::default();
    assert_eq!(b.slice(), []);
    b.u16(0x1234);
    assert_eq!(b.slice(), [0x34, 0x12]);
}
