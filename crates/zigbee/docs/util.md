Byte readers, fixed-capacity buffers and the comparison of wrapping times.

Nothing here allocates. [`Reader`](util::Reader) takes little-endian values off a slice and
returns `None` when the slice is too short. [`Buffer`](util::Buffer) is an array with a
length that values are appended to; writing past its capacity does not panic
but marks the buffer ([`Buffer::ok`](util::Buffer::ok) turns `false`), and the stack does not
send such a frame. [`Buf`](util::Buf) holds one MAC frame, [`Long`](util::Long) the largest APS payload the
stack sends: a fragmented transfer of `MAX_TRANSFER` (250) octets with the feature
`fragmentation`, one APS frame (80 octets) without it.

```
use zigbee::util::{Buf, Reader};

let mut b = Buf::new();
b.u8(0x01);
b.u16(0x1234);
b.u64(0x0011_2233_4455_6677);
assert_eq!(b.len(), 11);

let mut r = Reader::new(b.as_slice());
assert_eq!(r.u8(), Some(0x01));
assert_eq!(r.u16(), Some(0x1234));
assert_eq!(r.u64(), Some(0x0011_2233_4455_6677));
assert_eq!(r.u8(), None);

b.bytes(&[0; 200]);
assert!(!b.ok());
```

[`due`](util::due) is how every timer of the stack compares a deadline with the clock
of the HAL. It stays correct when the millisecond counter wraps, as long as
the two times are less than 2³¹ ms apart:

```
use zigbee::util::due;

assert!(due(1_000, 1_000));
assert!(!due(999, 1_000));

let before_the_wrap = u32::MAX - 5;
let after_the_wrap = before_the_wrap.wrapping_add(10);
assert_eq!(after_the_wrap, 4);
assert!(due(after_the_wrap, before_the_wrap));
assert!(!due(before_the_wrap, after_the_wrap));
```

A deadline is therefore never set 2³¹ ms or more ahead, and a stack is never
left without a call for that long: [`MAX_SLEEP_MS`](crate::stack::MAX_SLEEP_MS) bounds what
[`next_deadline`](crate::Stack::next_deadline) tells.

[`elapsed`](util::elapsed) is the other comparison: the milliseconds from `since` to
`now`, for "more than X has passed since". It counts the whole range of
`u32` across the wrap, so it is right for up to 2³² − 1 ms (49.7 days); every
"silent for longer than" of the stack is one.

```
use zigbee::util::elapsed;

assert_eq!(elapsed(1_000, 400), 600);
assert_eq!(elapsed(4, u32::MAX - 5), 10);
assert_eq!(elapsed(0x8000_0000, 0), 0x8000_0000);
```
