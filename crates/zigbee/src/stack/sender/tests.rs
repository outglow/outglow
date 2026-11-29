use crate::mac::Role;
use crate::stack::deadline::tests::quiet;

const TRUST_CENTER: u64 = 0x00124B00_0000_7C7C;
const SLEEPY: Role = Role::EndDevice { rx_on_when_idle: false };

#[test]
fn the_trust_center_is_known_by_the_short_address_0x0000_with_no_entry_of_any_table_for_it() {
    for (tc_ext, want) in [(TRUST_CENTER, Some(TRUST_CENTER)), (0, None)] {
        let mut s = quiet(1_000);
        s.core.node.role = SLEEPY;
        s.core.nib.tc_ext = tc_ext;
        s.core.neighbors.iter_mut().for_each(|n| n.used = false);
        s.core.addr_map.iter_mut().for_each(|e| *e = (0, 0xFFFF));
        assert_eq!(s.core.upstream.ext_of(0x0000), None, "a sleepy end device under a router parent has heard nothing of the coordinator itself");
        let known = s.with_app(|_, cx| (cx.ext_of(0x0000), cx.ext_of(0x1234)));
        assert_eq!(known, (want, None), "Trust Center {tc_ext:#x}: the coordinator 0x0000 is the Trust Center whose IEEE address the network record holds (apsTrustCenterAddress, R22 4.4.11, Table 4-28), before the network key brings it (0) there is none; another address unknown stays unknown");
    }
}
