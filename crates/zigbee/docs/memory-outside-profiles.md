The octets of the core's state that the features outside every profile
add: the initiator of finding & binding (`finding-binding`) and the node
of the frame being handled (`sender-check`); 0 when neither is on. The
other features outside the profiles (`eui64`, `extra-default-reports`,
`fwlog`, `touchlink-initiator`) add code and no state.

A product's test that pins the size of its stack for the features it
names adds this, and [`OUTSIDE_PROFILES_PADDING`] (the padding each of the
two fields may bring, up to the alignment of a `u64` less one), to its upper
bound, so the same test holds when feature unification turns on those
features for another crate of the same build (`cargo test -p zigbee-light
-p zigbee-examples --all-features`), and still fails when the stack or the
application grows by more than that slack. The lower bound stays: state
added by features never makes the stack smaller.
