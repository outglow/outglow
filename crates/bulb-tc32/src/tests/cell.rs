use super::*;
use crate::sim;

#[test]
fn a_shared_array_reads_and_writes_inside_its_bounds_only() {
    static A: Shared<[u16; 3]> = Shared::new([1, 2, 3]);
    let _s = sim::session();
    assert_eq!((A.at(0), A.at(2), A.at(3)), (Some(1), Some(3), None));
    A.set_at(2, 7);
    A.set_at(3, 9);
    assert_eq!(A.get(), [1, 2, 7]);
    A.update(|[x, y, z]| [z, y, x]);
    assert_eq!(A.get(), [7, 2, 1]);
}

#[test]
fn a_shared_buffer_reads_zero_and_ignores_writes_past_its_end() {
    static B: SharedBuf<8> = SharedBuf::new([0; 8]);
    let _s = sim::session();
    B.write(7, 0x77);
    B.write(8, 0x88);
    assert_eq!((B.read(7), B.read(8)), (0x77, 0));
    B.copy_from(5, &[1, 2, 3, 4]);
    let mut out = [0xee; 5];
    B.copy_to(4, &mut out);
    assert_eq!(out, [0, 1, 2, 3, 0]);
    let mut none = [0u8; 0];
    B.copy_to(0, &mut none);
    let made = SharedBuf::new([5, 6]);
    assert_eq!((made.read(1), made.read(2)), (6, 0), "one made at run time as a static is at compile time");
}

#[test]
fn a_shared_buffer_reads_and_writes_aligned_words_that_fit() {
    static B: SharedBuf<8> = SharedBuf::new([0; 8]);
    static C: SharedBuf<6> = SharedBuf::new([1, 2, 3, 4, 5, 6]);
    let _s = sim::session();
    B.write32(4, 0x0403_0201);
    assert_eq!((0..8).map(|i| B.read(i)).collect::<Vec<_>>(), vec![0, 0, 0, 0, 1, 2, 3, 4]);
    assert_eq!(B.read32(4), 0x0403_0201);
    B.write32(0, 0x0807_0605);
    assert_eq!(B.read32(0), 0x0807_0605);
    for i in [1, 2, 3, 5, 8, 12] {
        B.write32(i, 0xffff_ffff);
        assert_eq!(B.read32(i), 0, "{i}");
    }
    assert_eq!((B.read32(0), B.read32(4)), (0x0807_0605, 0x0403_0201));
    assert_eq!(C.read32(4), 0);
    C.write32(4, 0);
    assert_eq!((C.read(4), C.read(5)), (5, 6));
    assert_ne!(B.addr(), C.addr());
}

#[test]
fn a_take_once_gives_its_value_only_the_first_time() {
    let once: &'static TakeOnce<u32> = Box::leak(Box::new(TakeOnce::new()));
    static ONCE: TakeOnce<u32> = TakeOnce::new();
    let _s = sim::session();
    assert_eq!(once.take_with(|| 1).copied(), Some(1));
    let v = ONCE.take_with(|| 5).expect("the first take");
    *v += 1;
    assert!(ONCE.take_with(|| 9).is_none());
    ONCE.release();
    assert_eq!(ONCE.take_with(|| 11).copied(), Some(11));
}

#[repr(C)]
struct GuardedBuf {
    buf: SharedBuf<8>,
    guard: [u8; 4],
}

#[repr(C)]
struct GuardedArray {
    array: Shared<[u16; 3]>,
    guard: u16,
}

#[test]
fn nothing_is_read_or_written_past_the_end() {
    static G: GuardedBuf = GuardedBuf { buf: SharedBuf::new([0; 8]), guard: [0x5a; 4] };
    static A: GuardedArray = GuardedArray { array: Shared::new([1, 2, 3]), guard: 0x5a5a };
    let _s = sim::session();
    assert_eq!(G.buf.read(8), 0);
    G.buf.write(8, 0x88);
    G.buf.copy_from(6, &[1, 2, 3, 4]);
    assert_eq!(std::hint::black_box(&G).guard, [0x5a; 4]);
    A.array.set_at(3, 9);
    assert_eq!(A.array.at(3), None);
    assert_eq!(std::hint::black_box(&A).guard, 0x5a5a);
}

#[test]
fn what_a_test_wrote_to_the_driver_s_state_is_undone_when_its_session_ends() {
    static CELL: Shared<u8> = Shared::new(5);
    static ARRAY: Shared<[u16; 2]> = Shared::new([1, 2]);
    static BYTES: SharedBuf<4> = SharedBuf::new([1, 2, 3, 4]);
    static WORDS: SharedBuf<4> = SharedBuf::new([5, 6, 7, 8]);
    static ONCE: TakeOnce<u32> = TakeOnce::new();
    {
        let _s = sim::session();
        CELL.set(6);
        CELL.set(7);
        ARRAY.set_at(1, 9);
        ARRAY.set_at(0, 8);
        BYTES.write(0, 9);
        BYTES.write(3, 9);
        WORDS.write32(0, 0);
        WORDS.write32(0, 1);
        assert!(ONCE.take_with(|| 1).is_some());
        assert_eq!((CELL.get(), ARRAY.get(), BYTES.read32(0), WORDS.read32(0)), (7, [8, 9], 0x0903_0209, 1));
    }
    let _s = sim::session();
    assert_eq!((CELL.get(), ARRAY.get(), BYTES.read32(0), WORDS.read32(0)), (5, [1, 2], 0x0403_0201, 0x0807_0605));
    assert_eq!(ONCE.take_with(|| 2).copied(), Some(2));
}

static OUTSIDE: Shared<[u8; 2]> = Shared::new([0; 2]);
static OUTSIDE_BUF: SharedBuf<4> = SharedBuf::new([0; 4]);

#[test]
#[should_panic(expected = "holds no session")]
fn reading_the_driver_s_state_with_no_session_fails_the_test() {
    OUTSIDE.get();
}

#[test]
#[should_panic(expected = "holds no session")]
fn reading_an_element_of_the_driver_s_state_with_no_session_fails_the_test() {
    OUTSIDE.at(0);
}

#[test]
#[should_panic(expected = "holds no session")]
fn writing_the_driver_s_state_with_no_session_fails_the_test() {
    OUTSIDE.set([1; 2]);
}

#[test]
#[should_panic(expected = "holds no session")]
fn writing_an_element_of_the_driver_s_state_with_no_session_fails_the_test() {
    OUTSIDE.set_at(0, 1);
}

#[test]
#[should_panic(expected = "holds no session")]
fn reading_a_driver_s_buffer_with_no_session_fails_the_test() {
    OUTSIDE_BUF.read(0);
}

#[test]
#[should_panic(expected = "holds no session")]
fn reading_a_word_of_a_driver_s_buffer_with_no_session_fails_the_test() {
    OUTSIDE_BUF.read32(0);
}

#[test]
#[should_panic(expected = "holds no session")]
fn writing_a_driver_s_buffer_with_no_session_fails_the_test() {
    OUTSIDE_BUF.write(0, 1);
}

#[test]
#[should_panic(expected = "holds no session")]
fn writing_a_word_of_a_driver_s_buffer_with_no_session_fails_the_test() {
    OUTSIDE_BUF.write32(0, 1);
}

#[test]
#[should_panic(expected = "holds no session")]
fn a_register_access_with_no_session_fails_the_test() {
    crate::reg::read8(0x100);
}

#[test]
#[should_panic(expected = "holds no session")]
fn a_thread_started_by_a_test_does_not_hold_the_test_s_session() {
    let _s = sim::session();
    let touched = std::thread::spawn(|| OUTSIDE.get()).join();
    std::panic::resume_unwind(touched.expect_err("the thread holds no session"));
}

#[test]
fn a_take_once_kept_through_a_deep_sleep_gives_its_value_again_only_once_taken() {
    static KEPT: TakeOnce<u32> = TakeOnce::new();
    let _s = sim::session();
    assert!(KEPT.kept().is_none());
    *KEPT.take_with(|| 3).unwrap() += 4;
    assert_eq!(KEPT.kept().copied(), Some(7));
    KEPT.release();
}
