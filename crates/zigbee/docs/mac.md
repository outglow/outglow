IEEE 802.15.4 MAC frames as the stack builds and parses them, and the device role.

The stack handles the *framing* of the MAC layer: the header ([`Header`](mac::Header)),
the beacon with its Zigbee payload ([`Beacon`](mac::Beacon)) and the MAC commands used for
joining. Everything timed — channel access, acknowledgements,
retransmission — is the HAL's (see [`hal`](crate::hal)).

A frame here is always an MPDU without the frame check sequence.

```
use zigbee::mac::{self, Addr, Header};
use zigbee::util::Buf;

let beacon_request = Header {
    frame_type: mac::FRAME_CMD,
    security: false,
    pending: false,
    ack_request: false,
    seq: 0x2A,
    dst_pan: 0xFFFF,
    dst: Addr::Short(mac::BROADCAST),
    src_pan: 0,
    src: Addr::None,
};
let mut frame = Buf::new();
beacon_request.write(&mut frame);
frame.u8(mac::CMD_BEACON_REQ);
assert_eq!(frame.as_slice(), [0x03, 0x08, 0x2A, 0xFF, 0xFF, 0xFF, 0xFF, 0x07]);

let (parsed, payload_at) = Header::parse(frame.as_slice()).unwrap();
assert_eq!(parsed, beacon_request);
assert_eq!(frame.as_slice()[payload_at..], [mac::CMD_BEACON_REQ]);
```

[`Role`](mac::Role) and [`capability`](mac::capability) say what kind of device this is; the Cargo
features of the crate are described under [`Role`](mac::Role).
