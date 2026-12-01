use crate::sim::leap::{under, Polling};
use crate::Net;
use zigbee::stack::State;
use zigbee_sense::{ON_RATE, SENSE};

const MFG: u16 = 0x1141;

type Outcome = (Vec<(u32, usize, Vec<u8>)>, Vec<Vec<(u8, Vec<u8>)>>, Vec<u32>, Vec<String>);

fn outcome(net: &Net) -> Outcome {
    let air = net.air.borrow();
    let ports = || net.nodes.iter().map(|n| &air.ports[n.id]);
    let sorted = |nv: &std::collections::HashMap<u8, Vec<u8>>| {
        let mut all: Vec<(u8, Vec<u8>)> = nv.iter().map(|(k, v)| (*k, v.clone())).collect();
        all.sort();
        all
    };
    let states = net.nodes.iter().map(|n| n.seen().state().to_string()).collect();
    (air.log.clone(), ports().map(|p| sorted(&p.nv)).collect(), ports().map(|p| p.nv_writes).collect(), states)
}

fn a_bulb_that_senses() -> Net {
    let mut net = Net::empty();
    let n = net.add_node();
    net.run(10_000);
    assert_eq!(net.nodes[n].stack.state(), State::Up);
    let short = net.nodes[n].short();
    net.run(2_000);
    net.coord.zcl_mfr(short, SENSE, 0x00, MFG, 0x02, &[0x01, 0x00, 0x20, ON_RATE]);
    net.run(70_000);
    assert!(net.nodes[n].stack.app().on());
    net
}

#[test]
fn a_bulb_that_senses_asks_for_every_poll() {
    let (polled, _) = under(Polling::Every, || outcome(&a_bulb_that_senses()));
    let (watched, _) = under(Polling::Watched, || outcome(&a_bulb_that_senses()));
    let (leaping, skipped) = under(Polling::Leaping, || outcome(&a_bulb_that_senses()));
    assert!(polled == watched, "polled every millisecond and watched");
    assert!(polled == leaping, "polled only when the stack asks");
    assert!(skipped > 5_000 && skipped < 12_500, "polls are left out only before the sensing is switched on: {skipped}");
}
