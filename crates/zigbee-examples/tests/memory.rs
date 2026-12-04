use std::mem::size_of;

use zigbee::stack::memory::{OUTSIDE_PROFILES, OUTSIDE_PROFILES_PADDING};
use zigbee::stack::{Application, Stack};
use zigbee_examples::Plug;
use zigbee_sim::SimHal;

type Bound = (&'static str, usize, usize);

#[cfg(all(feature = "thermometer", feature = "switch"))]
const STACKS_WITHOUT_THE_HAL_AT_MOST_ON_A_64_BIT_HOST_AT_LEAST_ON_THE_CHIP: &[Bound] =
    &[("Stack<_, Plug>", 15192, 15048), ("Stack<_, ClimateSensor>", 15328, 15184), ("Stack<_, Switch>", 15216, 15072)];
#[cfg(not(any(feature = "thermometer", feature = "switch")))]
const STACKS_WITHOUT_THE_HAL_AT_MOST_ON_A_64_BIT_HOST_AT_LEAST_ON_THE_CHIP: &[Bound] = &[("Stack<_, Plug>", 14656, 14600)];
#[cfg(all(any(feature = "thermometer", feature = "switch"), not(all(feature = "thermometer", feature = "switch"))))]
const STACKS_WITHOUT_THE_HAL_AT_MOST_ON_A_64_BIT_HOST_AT_LEAST_ON_THE_CHIP: &[Bound] = &[];

fn without_the_hal<A: Application>() -> usize {
    size_of::<Stack<SimHal, A>>() - size_of::<SimHal>()
}

fn measured() -> Vec<(&'static str, usize)> {
    [
        Some(("Stack<_, Plug>", without_the_hal::<Plug>())),
        #[cfg(feature = "thermometer")]
        Some(("Stack<_, ClimateSensor>", without_the_hal::<zigbee_examples::thermometer::ClimateSensor>())),
        #[cfg(feature = "switch")]
        Some(("Stack<_, Switch>", without_the_hal::<zigbee_examples::switch::Switch>())),
    ]
    .into_iter()
    .flatten()
    .collect()
}

#[test]
fn the_applications_have_no_pointer_sized_field_and_are_pinned_to_the_octet() {
    assert_eq!(size_of::<Plug>(), 10);
    #[cfg(feature = "thermometer")]
    assert_eq!(size_of::<zigbee_examples::thermometer::ClimateSensor>(), 148);
    #[cfg(feature = "switch")]
    assert_eq!(size_of::<zigbee_examples::switch::Switch>(), 36);
}

#[test]
fn each_stack_is_held_between_its_size_on_the_chip_and_on_a_64_bit_host() {
    let now = measured();
    let bounds = STACKS_WITHOUT_THE_HAL_AT_MOST_ON_A_64_BIT_HOST_AT_LEAST_ON_THE_CHIP;
    for (name, is) in &now {
        println!("{name}\t{is} B without the HAL");
    }
    for (name, on_a_64_bit_host, on_the_chip) in bounds {
        let is = now.iter().find(|m| m.0 == *name).map(|m| m.1).expect("measured");
        let on_the_chip = *on_the_chip;
        let on_a_64_bit_host = on_a_64_bit_host + OUTSIDE_PROFILES + OUTSIDE_PROFILES_PADDING;
        assert!((on_the_chip..=on_a_64_bit_host).contains(&is), "{name}: {is} B is not between the {on_the_chip} B of the chip and the {on_a_64_bit_host} B of a 64-bit host");
    }
    assert!(bounds.is_empty() || bounds.len() == now.len(), "a bound for every stack of the feature set");
}
