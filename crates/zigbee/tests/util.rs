use zigbee::util::{due, elapsed, le, pack};

#[test]
fn fields_are_packed_by_or_at_their_bit_positions() {
    let table: [(&[(u16, u32)], u16); 6] = [
        (&[], 0x0000),
        (&[(0x0001, 0)], 0x0001),
        (&[(0x0003, 2)], 0x000C),
        (&[(0x0001, 15)], 0x8000),
        (&[(0x0003, 0), (0x0001, 0)], 0x0003),
        (&[(0x0FFF, 0), (0x0001, 8), (0x0003, 14)], 0xCFFF),
    ];
    for (fields, packed) in table {
        assert_eq!(pack(fields), packed, "{fields:?}");
    }
    assert_eq!(pack(&[(0x0Fu8, 0), (0x03, 2)]), 0x0F);
    assert_eq!(pack(&[(0x1234_5678u64, 32), (0x9ABC_DEF0, 0), (1, 0)]), 0x1234_5678_9ABC_DEF1);
}

#[test]
fn up_to_four_little_endian_bytes_are_a_number() {
    let table: [(&[u8], u32); 6] = [
        (&[], 0),
        (&[0x7F], 0x7F),
        (&[0x34, 0x12], 0x1234),
        (&[0x56, 0x34, 0x12], 0x0012_3456),
        (&[0x78, 0x56, 0x34, 0x12], 0x1234_5678),
        (&[0x78, 0x56, 0x34, 0x12, 0xFF], 0x1234_5678),
    ];
    for (bytes, value) in table {
        assert_eq!(le(bytes), value, "{bytes:02X?}");
    }
}

#[test]
fn a_reader_tells_how_much_is_left() {
    let b = [1u8, 2, 3, 4, 5];
    let mut r = zigbee::util::Reader::new(&b);
    assert_eq!(r.remaining(), 5);
    r.skip(2);
    assert_eq!((r.remaining(), r.pos()), (3, 2));
    r.rest();
    assert_eq!(r.remaining(), 0);
}

#[test]
fn a_deadline_is_due_from_its_millisecond_on_for_half_the_range_of_the_clock() {
    for now in [0u32, 1_000, 0x7FFF_FFFF, 0x8000_0000, u32::MAX - 5_000, u32::MAX] {
        assert!(due(now, now), "{now}: at its millisecond");
        assert!(due(now, now.wrapping_sub(1)), "{now}: a millisecond later");
        assert!(!due(now, now.wrapping_add(1)), "{now}: a millisecond before");
        assert!(due(now, now.wrapping_sub(0x7FFF_FFFF)), "{now}: 2^31 - 1 ms late");
        assert!(!due(now, now.wrapping_add(0x7FFF_FFFF)), "{now}: 2^31 - 1 ms ahead");
        assert!(!due(now, now.wrapping_add(0x8000_0000)), "{now}: 2^31 ms either way is read as ahead");
        assert!(due(now, now.wrapping_add(0x8000_0001)), "{now}: 2^31 + 1 ms ahead is read as 2^31 - 1 ms late");
    }
    assert!(due(3, u32::MAX - 2), "across the wrap");
    assert!(!due(u32::MAX - 2, 3));
}

#[test]
fn the_time_elapsed_counts_the_whole_range_of_the_clock_across_the_wrap() {
    for since in [0u32, 1_000, 0x7FFF_FFFF, 0x8000_0000, u32::MAX - 5_000, u32::MAX] {
        for gone in [0u32, 1, 0x7FFF_FFFF, 0x8000_0000, u32::MAX] {
            assert_eq!(elapsed(since.wrapping_add(gone), since), gone, "{gone} ms after {since}");
        }
    }
}
