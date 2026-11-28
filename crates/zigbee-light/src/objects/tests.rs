#[cfg(all(feature = "parent", feature = "diagnostics"))]
use crate::tests::{stack_at, COLOUR};

#[cfg(all(feature = "parent", feature = "diagnostics"))]
#[test]
fn the_objects_show_the_frames_lost_the_retries_and_whether_end_devices_may_join() {
    let mut s = stack_at(100_000, COLOUR);
    let mut present = |ep: u8, allow: Option<bool>| {
        s.with_cx(|app, cx| {
            if let Some(allow) = allow {
                cx.allow_children(allow);
            }
            app.object_present(cx, super::object(ep).unwrap())
        })
    };
    assert_eq!([2, 3].map(|ep| f32::from_bits(present(ep, None))), [0.0, 0.0], "nothing relayed, nothing sent");
    assert_eq!(present(7, None), 1, "end devices may join");
    assert_eq!(present(7, Some(false)), 0);
}
