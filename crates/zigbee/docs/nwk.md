The Zigbee network layer on the wire: headers, frame security and link costs.

This module is the stateless part of the network layer. The behaviour —
routing, joining, broadcasts — is in [`stack`](crate::stack).

- [`Header`](nwk::Header) is the NWK frame header with its optional fields (extended
  addresses, multicast control, source route).
- [`secure`](nwk::secure) and [`unsecure`](nwk::unsecure) apply and remove network security: the
  auxiliary header and CCM\* with a 32-bit integrity code (R22 clause 4.3).
  The key is an [`Aes128`](crate::aes::Aes128).
- [`cost_from_lqi`](nwk::cost_from_lqi) and [`cost_from_delivery`](nwk::cost_from_delivery) turn a link quality or a
  measured delivery ratio into a link cost of 1 (best) to 7.
- [`is_broadcast`](nwk::is_broadcast) tells the broadcast addresses from device addresses.

A frame secured and opened again:

```
use zigbee::aes::Aes128;
use zigbee::nwk::{self, Header};
use zigbee::util::Buf;

let key = Aes128::new(&[0x5A; 16]);
let sender = 0x0011_2233_4455_6677;
let counter = 41;

let header = Header::new(nwk::FRAME_DATA, 0x0000, 0x1234, nwk::DEFAULT_RADIUS, 7);
let mut frame = Buf::new();
header.write(&mut frame);
let header_len = frame.len();
nwk::secure(&key, 0, sender, counter, &mut frame, 0, b"payload");
assert!(frame.ok());
assert_eq!(frame.len(), header_len + nwk::AUX_LEN + 7 + 4);

let mut received = frame.as_slice().to_vec();
let (parsed, at) = Header::parse(&received).unwrap();
assert_eq!((parsed, at), (header, header_len));
let aux = nwk::parse_aux(&received, at).unwrap();
assert_eq!((aux.ext, aux.counter), (sender, counter));
let n = nwk::unsecure(&key, &aux, &mut received, at).unwrap();
assert_eq!(&received[at + nwk::AUX_LEN..][..n], b"payload");

received[at + nwk::AUX_LEN] ^= 1;
assert!(nwk::unsecure(&key, &aux, &mut received, at).is_none());
```

`secure` takes the position of the NWK header in the buffer (`header_at`, 0
here) because in the stack the buffer starts with the MAC header, which is
not authenticated.
