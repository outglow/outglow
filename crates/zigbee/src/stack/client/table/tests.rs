use super::worse;
use crate::stack::Outcome::{self, Delivered, NoAck, NoAddress};

#[test]
fn the_outcome_of_a_send_to_several_is_its_first_failure() {
    let cases: [(Option<Outcome>, Option<Outcome>, Option<Outcome>); 7] = [
        (None, None, None),
        (None, Some(Delivered), Some(Delivered)),
        (Some(Delivered), None, Some(Delivered)),
        (Some(Delivered), Some(Delivered), Some(Delivered)),
        (Some(Delivered), Some(NoAck), Some(NoAck)),
        (Some(NoAck), Some(Delivered), Some(NoAck)),
        (Some(NoAddress), Some(NoAck), Some(NoAddress)),
    ];
    for (kept, next, want) in cases {
        assert_eq!(worse(kept, next), want, "{kept:?} then {next:?}");
    }
}

#[cfg(feature = "ota-client")]
fn ota_client(s: &crate::stack::deadline::tests::Bulb) -> u8 {
    s.core.client.endpoints.iter().flatten().find(|e| e.out.contains(&crate::stack::ota::OTA)).expect("the bulb is a client of the OTA cluster").id
}

#[cfg(feature = "ota-client")]
fn told(s: &crate::stack::deadline::tests::Bulb) -> Option<Outcome> {
    s.core.client.open.iter().flatten().next().and_then(|t| t.sent)
}

#[cfg(feature = "ota-client")]
#[test]
fn a_send_dropped_for_a_parent_whose_timeout_ran_out_is_told_no_parent() {
    let mut s = crate::stack::deadline::tests::quiet(1_000);
    s.core.node.role = crate::mac::Role::EndDevice { rx_on_when_idle: true };
    s.core.ed_timeout.lapsed = true;
    let ep = ota_client(&s);
    assert!(s.core.client_send(ep, crate::stack::Dest::Node { short: 0x0000, ep: 1 }, crate::stack::ota::OTA, 0x01, &[], crate::stack::SendOptions::default()).is_ok());
    assert!(s.hal.sent.is_empty(), "dropped, a rejoin first");
    assert_eq!(told(&s), Some(Outcome::NoParent));
}

#[cfg(all(feature = "parent", feature = "ota-client"))]
#[test]
fn a_send_held_for_a_sleeping_child_is_told_delivered() {
    let mut s = crate::stack::deadline::tests::quiet(1_000);
    let c = &mut s.core.parent.children[0];
    (c.used, c.joined, c.short, c.ext, c.capability) = (true, true, 0x2000, 0x00124B00_0000_2000, 0);
    let ep = ota_client(&s);
    assert!(s.core.client_send(ep, crate::stack::Dest::Node { short: 0x2000, ep: 1 }, crate::stack::ota::OTA, 0x01, &[], crate::stack::SendOptions::default()).is_ok());
    assert!(s.hal.sent.is_empty(), "held until the child polls");
    assert_eq!(told(&s), Some(Outcome::Delivered));
}
