use crate::*;
use zigbee_examples::plug::{ON, ON_OFF};
use zigbee_sim::{make_image, make_ota_file, OtaFile};

const NEW: u32 = 0x0002_0000;

fn activated(net: &Net, n: usize) -> bool {
    net.air.borrow().ports[net.nodes[n].id].activated
}

#[test]
fn the_core_downloads_an_image_for_the_plug_and_the_plug_keeps_switching_meanwhile() {
    let (mut net, n, short) = joined();
    let image = make_image(3_000, 7);
    let data = make_ota_file(&image, NODE.manufacturer_code, NODE.image_type, NEW, 0, false);
    net.coord.ota_file = Some(OtaFile { manufacturer: NODE.manufacturer_code, image_type: NODE.image_type, version: NEW, data });
    net.coord.ota_upgrade_time = None;
    net.coord.ota_notify(short);
    net.run(2_000);
    assert!(net.coord.ota_blocks > 0, "the download began");
    net.coord.zcl(short, ON_OFF, ZCL_SPECIFIC, ON, &[]);
    net.run(200);
    assert!(net.nodes[n].stack.app().relay(), "a command between two blocks");
    net.run_until(120_000, "the upgrade end request", |net| net.coord.ota_end.is_some());
    assert_eq!(net.coord.ota_end, Some(0x00), "SUCCESS: the image is whole");
    assert_eq!(net.coord.ota_asked_on, Some(1), "asked from the plug's endpoint, the first with OTA among its output clusters");
    net.run(1_000);
    assert!(!activated(&net, n), "not before the server says when");
    net.coord.ota_upgrade_end_response(short, NODE.manufacturer_code, NODE.image_type, NEW, 0);
    net.run(2_000);
    assert!(activated(&net, n));
    assert_eq!(net.air.borrow().ports[net.nodes[n].id].staging[..image.len()], image[..]);
}

#[test]
fn an_image_for_another_device_is_not_taken() {
    let (mut net, _, short) = joined();
    let image = make_image(1_000, 3);
    let bulb = 0x0390;
    let data = make_ota_file(&image, NODE.manufacturer_code, bulb, NEW, 0, false);
    net.coord.ota_file = Some(OtaFile { manufacturer: NODE.manufacturer_code, image_type: bulb, version: NEW, data });
    net.coord.ota_offer_anyway = true;
    net.coord.ota_notify(short);
    net.run(10_000);
    assert!(net.coord.ota_queries > 0);
    assert_eq!(net.coord.ota_blocks, 0, "the image type of the plug (0x0400) is in its query");
}
