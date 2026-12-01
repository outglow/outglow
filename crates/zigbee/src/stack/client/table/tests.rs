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
#[cfg(feature = "ota-client")]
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

#[cfg(feature = "ota-client")]
#[test]
fn an_acknowledged_send_without_a_parent_ends_at_once_and_is_not_kept() {
    let mut s = crate::stack::deadline::tests::quiet(1_000);
    s.core.node.role = crate::mac::Role::EndDevice { rx_on_when_idle: true };
    s.core.ed_timeout.lapsed = true;
    let ep = ota_client(&s);
    let options = crate::stack::SendOptions { aps_ack: true, ..crate::stack::SendOptions::default() };
    assert!(s.core.client_send(ep, crate::stack::Dest::Node { short: 0x0000, ep: 1 }, crate::stack::ota::OTA, 0x01, &[], options).is_ok());
    const { assert!(!super::acked::WAITS_FOR_A_PARENT, "R22 2.2.4.1.1: the confirmation of a request the NWK refused") };
    assert_eq!(told(&s), Some(Outcome::NoParent));
    assert!(!s.core.acked_waits(), "nothing kept for after the rejoin");
    assert_eq!(s.core.client.open.iter().flatten().next().map(|t| t.acks), Some(0));
}

#[cfg(feature = "diagnostics")]
#[cfg(feature = "ota-client")]
#[test]
fn every_copy_after_the_first_is_counted_a_retry_and_the_end_a_failure() {
    use crate::stack::diag::k;
    let mut s = crate::stack::deadline::tests::quiet(1_000);
    let ep = ota_client(&s);
    let (retries, failures) = (s.core.diag.n[k::APS_TX_UCAST_RETRY], s.core.diag.n[k::APS_TX_UCAST_FAIL]);
    let options = crate::stack::SendOptions { aps_ack: true, ..crate::stack::SendOptions::default() };
    assert!(s.core.client_send(ep, crate::stack::Dest::Node { short: 0x0000, ep: 1 }, crate::stack::ota::OTA, 0x01, &[], options).is_ok());
    for copy in 1..=4 {
        s.hal.now = 1_000 + copy * super::super::super::aps::ACK_WAIT_MS;
        s.core.acked_timers();
    }
    assert_eq!((s.core.diag.n[k::APS_TX_UCAST_RETRY] - retries, s.core.diag.n[k::APS_TX_UCAST_FAIL] - failures), (3, 1));
    assert!(!s.core.acked_waits());
}
