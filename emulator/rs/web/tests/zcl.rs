use scenarios::frames::zcl_parse;
use webemu::layout::*;
use webemu::zcl::attrs_body;

#[derive(Debug, PartialEq)]
struct Entry {
    attr: u16,
    status: u8,
    ty: u8,
    dir: u8,
    value: Vec<u8>,
}

fn parse(b: &[u8]) -> (u32, u8, u8, u8, Vec<Entry>) {
    let mut v = Vec::new();
    let mut at = ATTRS_LEN;
    while at < b.len() {
        let len = b[at + 5] as usize;
        v.push(Entry {
            attr: u16::from_le_bytes([b[at], b[at + 1]]),
            status: b[at + 2],
            ty: b[at + 3],
            dir: b[at + 4],
            value: b[at + ATTR_LEN..at + ATTR_LEN + len].to_vec(),
        });
        at += ATTR_LEN + len;
    }
    assert_eq!(v.len(), b[4] as usize);
    (u32::from_le_bytes(b[0..4].try_into().unwrap()), b[5], b[6], b[7], v)
}

fn e(attr: u16, status: u8, ty: u8, dir: u8, value: &[u8]) -> Entry {
    Entry { attr, status, ty, dir, value: value.to_vec() }
}

fn body(zcl: &[u8]) -> Option<(u32, u8, u8, u8, Vec<Entry>)> {
    attrs_body(7, &zcl_parse(zcl).unwrap()).map(|b| parse(&b))
}

const N: u8 = ATTR_NONE;

#[test]
fn a_read_attributes_response_gives_each_attribute_with_its_status_type_and_value() {
    let p = [0x18, 0x05, 0x01, 0x05, 0x00, 0x00, 0x42, 0x03, b'a', b'b', b'c', 0x34, 0x12, 0x86, 0x00, 0x00, 0x00, 0x20, 0x08];
    let (seq, status, of, flags, v) = body(&p).unwrap();
    assert_eq!((seq, status, of, flags), (7, N, N, 0));
    assert_eq!(v, vec![e(0x0005, 0, 0x42, N, &[3, b'a', b'b', b'c']), e(0x1234, 0x86, N, N, &[]), e(0x0000, 0, 0x20, N, &[8])]);
}

#[test]
fn reads_reports_writes_and_their_responses() {
    let (.., v) = body(&[0x10, 0x01, 0x00, 0x00, 0x00, 0x05, 0x00]).unwrap();
    assert_eq!(v, vec![e(0, N, N, N, &[]), e(5, N, N, N, &[])]);
    let (.., v) = body(&[0x18, 0x02, 0x0a, 0x00, 0x00, 0x10, 0x01]).unwrap();
    assert_eq!(v, vec![e(0, N, 0x10, N, &[1])]);
    let (.., v) = body(&[0x10, 0x03, 0x02, 0x00, 0x40, 0x21, 0x2c, 0x01]).unwrap();
    assert_eq!(v, vec![e(0x4000, N, 0x21, N, &[0x2c, 0x01])]);
    let (_, status, _, flags, v) = body(&[0x18, 0x03, 0x04, 0x00]).unwrap();
    assert_eq!((status, flags, v.len()), (0, 0, 0));
    let (_, status, _, _, v) = body(&[0x18, 0x03, 0x04, 0x88, 0x00, 0x40]).unwrap();
    assert_eq!((status, v), (N, vec![e(0x4000, 0x88, N, N, &[])]));
}

#[test]
fn a_reporting_configuration_keeps_its_interval_and_change() {
    let p = [0x10, 0x04, 0x06, 0x00, 0x00, 0x00, 0x20, 0x01, 0x00, 0x2c, 0x01, 0x05, 0x00, 0x00, 0x00, 0x10, 0x00, 0x00, 0x10, 0x0e];
    let (_, _, _, flags, v) = body(&p).unwrap();
    assert_eq!(flags, 0);
    assert_eq!(v, vec![e(0x0000, N, 0x20, 0, &[0x01, 0x00, 0x2c, 0x01, 0x05]), e(0x0000, N, 0x10, 0, &[0x00, 0x00, 0x10, 0x0e])]);
    let (_, status, ..) = body(&[0x18, 0x04, 0x07, 0x00]).unwrap();
    assert_eq!(status, 0);
}

#[test]
fn a_default_response_names_the_command_and_status_and_a_cut_payload_is_marked() {
    let (_, status, of, flags, v) = body(&[0x18, 0x09, 0x0b, 0x01, 0x81]).unwrap();
    assert_eq!((status, of, flags, v.len()), (0x81, 0x01, 0, 0));
    let (_, _, _, flags, v) = body(&[0x18, 0x05, 0x01, 0x05, 0x00, 0x00, 0x42, 0x09, b'a']).unwrap();
    assert_eq!((flags, v.len()), (ATTRS_TRUNCATED, 0));
    assert!(body(&[0x01, 0x05, 0x01]).is_none(), "a cluster-specific On has no attributes");
    assert!(body(&[0x10, 0x05, 0x0c, 0x00, 0x00, 0x10]).is_none());
}
