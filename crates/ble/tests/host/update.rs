
use crate::sim::{make_image, ota_packet, Rig, DIMMABLE, MS};

const OTA: u16 = 0x1b;
const OTA_CLASSIC: u16 = 0x18;

fn send_blocks(rig: &mut Rig, handle: u16, image: &[u8]) -> u16 {
    for (i, block) in image.chunks(16).enumerate() {
        let mut b = block.to_vec();
        b.resize(16, 0xff);
        rig.write(handle, &ota_packet(i as u16, &b));
    }
    image.len().div_ceil(16) as u16
}

fn erase(rig: &mut Rig, image: &[u8]) {
    let mut packet = [0u8; 20];
    packet[2] = (image.len() / 4096 + 2) as u8;
    rig.write(OTA, &packet);
}

fn status(rig: &mut Rig) -> (u8, u8, u16) {
    let s = rig.read(OTA);
    assert_eq!(s.len(), 20);
    assert_eq!(s[2..4], s[4..6]);
    (s[0], s[1], u16::from_le_bytes([s[2], s[3]]))
}

#[test]
fn an_image_is_staged_checked_and_started() {
    let mut rig = Rig::new(DIMMABLE);
    rig.connect();
    assert_eq!(status(&mut rig), (0, 0, 0));
    let image = make_image(20000, 3);
    erase(&mut rig, &image);
    assert_eq!(status(&mut rig).0, 1, "erasing, one sector at a time");
    rig.run(500);
    assert_eq!(status(&mut rig), (2, 0, 0));
    assert_eq!(rig.world.borrow().erased_sectors, [0, 0x1000, 0x2000, 0x3000, 0x4000, 0x5000]);
    assert!(rig.ble.borrow().ota_active());

    let blocks = send_blocks(&mut rig, OTA, &image);
    assert_eq!(status(&mut rig), (3, 0, blocks));
    assert_eq!(rig.read(OTA)[7], 100, "percent");
    rig.write(OTA, &ota_packet(blocks, &[]));
    assert_eq!(status(&mut rig), (4, 0, blocks));
    {
        let w = rig.world.borrow();
        assert!(!w.activated, "the status can still be read before the restart");
        assert_eq!(w.staging[8], 0xff, "not bootable until then");
        assert_eq!(w.staging[..8], image[..8]);
        assert_eq!(w.staging[9..image.len()], image[9..]);
    }
    rig.run(1200);
    let w = rig.world.borrow();
    assert!(w.activated);
    assert_eq!(w.staging[..image.len()], image[..], "the staging area holds the image, bootable mark included");
}

#[test]
fn the_app_way_without_an_erase_packet_and_with_ffff_at_the_end() {
    let mut rig = Rig::new(DIMMABLE);
    rig.connect();
    let image = make_image(0x1100, 9);
    send_blocks(&mut rig, OTA_CLASSIC, &image);
    assert_eq!(rig.world.borrow().erased_sectors, [0, 0x1000], "sectors erased as the image reached them");
    rig.write(OTA_CLASSIC, &ota_packet(0xffff, &[]));
    assert_eq!(status(&mut rig).0, 4);
    rig.run(1200);
    let w = rig.world.borrow();
    assert!(w.activated);
    assert_eq!(w.staging[..image.len()], image[..]);
}

#[test]
fn an_image_that_fails_its_checksum_is_not_started() {
    for damage in ["body", "magic", "size", "short"] {
        let mut rig = Rig::new(DIMMABLE);
        rig.connect();
        let mut image = make_image(2000, 1);
        match damage {
            "body" => image[700] ^= 1,
            "size" => image[0x19] ^= 0x40,
            "short" => image.truncate(1600),
            _ => {}
        }
        let mut sent = image.clone();
        if damage == "magic" {
            sent[9] = b'X';
        }
        let blocks = send_blocks(&mut rig, OTA, &sent);
        if damage != "magic" {
            assert_eq!(status(&mut rig), (3, 0, blocks), "{damage}");
            rig.write(OTA, &ota_packet(blocks, &[]));
        }
        assert_eq!((status(&mut rig).0, status(&mut rig).1), (4, 2), "{damage}: done, failed");
        rig.run(1500);
        let w = rig.world.borrow();
        assert!(!w.activated, "{damage}");
        assert_ne!(w.staging[8], b'K', "{damage}: never marked bootable");
    }
}

#[test]
fn blocks_must_come_in_order_and_whole() {
    let mut rig = Rig::new(DIMMABLE);
    rig.connect();
    let image = make_image(1024, 5);
    let block = |i: usize| ota_packet(i as u16, &image[16 * i..16 * i + 16]);
    rig.write(OTA, &block(0));
    rig.write(OTA, &block(1));
    rig.write(OTA, &block(1));
    assert_eq!(status(&mut rig), (3, 0, 2));
    let mut bad = block(2);
    bad[5] ^= 0x10;
    rig.write(OTA, &bad);
    assert_eq!(status(&mut rig), (3, 0, 2));
    rig.write(OTA, &block(2));
    rig.write(OTA, &block(4));
    assert_eq!((status(&mut rig).0, status(&mut rig).1), (4, 2));
    rig.write(OTA, &block(0));
    assert_eq!(status(&mut rig), (3, 0, 1));
}

#[test]
fn an_end_packet_must_match() {
    let mut rig = Rig::new(DIMMABLE);
    rig.connect();
    let image = make_image(640, 5);
    let blocks = send_blocks(&mut rig, OTA, &image);
    rig.write(OTA, &ota_packet(blocks - 1, &[]));
    assert_eq!(status(&mut rig).1, 2);
    rig.run(1500);
    assert!(!rig.world.borrow().activated);

    let mut rig = Rig::new(DIMMABLE);
    rig.connect();
    rig.write(OTA, &ota_packet(0xffff, &[]));
    assert_eq!(status(&mut rig).1, 2);
}

#[test]
fn a_transfer_that_failed_while_erasing_is_not_started() {
    let mut rig = Rig::new(DIMMABLE);
    rig.connect();
    let image = make_image(20000, 3);
    erase(&mut rig, &image);
    rig.central().send_att(&[&[0x52, OTA as u8, 0][..], &ota_packet(0xffff, &[])].concat());
    rig.run(100);
    assert_eq!((status(&mut rig).0, status(&mut rig).1), (4, 2));
    rig.run(2000);
    assert!(!rig.world.borrow().activated);
}

#[test]
fn an_image_the_flash_did_not_keep_is_reported_as_failed() {
    let mut rig = Rig::new(DIMMABLE);
    rig.connect();
    rig.world.borrow_mut().flash_fault = true;
    let image = make_image(640, 5);
    let blocks = send_blocks(&mut rig, OTA, &image);
    rig.write(OTA, &ota_packet(blocks, &[]));
    assert_eq!((status(&mut rig).0, status(&mut rig).1), (4, 0), "the transfer itself was good");
    rig.run(1200);
    assert!(!rig.world.borrow().activated);
    assert_eq!((status(&mut rig).0, status(&mut rig).1), (4, 2), "the check before the restart was not");
}

#[test]
fn a_lost_connection_starts_the_transfer_over() {
    let mut rig = Rig::new(DIMMABLE);
    rig.connect();
    let image = make_image(2048, 7);
    for (i, block) in image.chunks(16).take(40).enumerate() {
        rig.write(OTA, &ota_packet(i as u16, block));
    }
    rig.central().terminate();
    rig.run(300);
    assert!(!rig.ble.borrow().ota_active());
    rig.connect();
    assert_eq!(status(&mut rig), (0, 0, 0));
    rig.write(OTA, &ota_packet(40, &image[640..656]));
    assert_eq!(status(&mut rig), (0, 0, 0));
    let blocks = send_blocks(&mut rig, OTA, &image);
    rig.write(OTA, &ota_packet(blocks, &[]));
    rig.run(1200);
    assert!(rig.world.borrow().activated);
}

#[test]
fn an_update_is_busy_until_its_restart_or_the_end_of_its_connection() {
    let mut rig = Rig::new(DIMMABLE);
    rig.connect();
    assert!(!rig.ble.borrow().ota_busy(), "a connection without an update");
    let image = make_image(640, 5);
    let blocks = send_blocks(&mut rig, OTA, &image);
    assert!(rig.ble.borrow().ota_busy(), "the transfer");
    rig.write(OTA, &ota_packet(blocks, &[]));
    assert_eq!((status(&mut rig).0, status(&mut rig).1), (4, 0));
    assert!(!rig.ble.borrow().ota_active());
    assert!(rig.ble.borrow().ota_busy(), "a good image waiting for its restart");

    let mut rig = Rig::new(DIMMABLE);
    rig.connect();
    let mut image = make_image(640, 5);
    image[300] ^= 1;
    let blocks = send_blocks(&mut rig, OTA, &image);
    rig.write(OTA, &ota_packet(blocks, &[]));
    assert_eq!((status(&mut rig).0, status(&mut rig).1), (4, 2), "failed");
    assert!(rig.ble.borrow().ota_busy(), "its central still reads the status");
    rig.central().terminate();
    rig.run(300);
    assert!(!rig.ble.borrow().ota_busy(), "not once that connection has ended");
    rig.connect();
    assert!(!rig.ble.borrow().ota_busy(), "nor in the next one, which has not touched the update");
    assert_eq!((status(&mut rig).0, status(&mut rig).1), (4, 2), "which still reads how the last one went");
    assert!(!rig.ble.borrow().ota_busy(), "reading the status holds nothing: anyone may");
    rig.write(OTA, &ota_packet(0, &image[..16]));
    assert!(rig.ble.borrow().ota_busy(), "a new transfer does");
}

#[test]
fn larger_blocks_after_an_mtu_exchange() {
    let mut rig = Rig::new(DIMMABLE);
    rig.connect();
    assert_eq!(rig.att(&[0x02, 64, 0]), [0x03, 64, 0]);
    let image = make_image(3000, 2);
    for (i, block) in image.chunks(57).enumerate() {
        let mut b = block.to_vec();
        b.resize(57, 0xff);
        rig.write(OTA, &ota_packet(i as u16, &b));
    }
    rig.write(OTA, &ota_packet(image.len().div_ceil(57) as u16, &[]));
    assert_eq!((status(&mut rig).0, status(&mut rig).1), (4, 0));
    rig.run(1200);
    let w = rig.world.borrow();
    assert!(w.activated);
    assert_eq!(w.staging[..image.len()], image[..]);
}

#[test]
fn an_image_larger_than_the_staging_area_is_refused() {
    let mut rig = Rig::new(DIMMABLE);
    rig.connect();
    let mut image = make_image(256, 5);
    image[0x18..0x1c].copy_from_slice(&(crate::sim::STAGING as u32 + 16).to_le_bytes());
    rig.write(OTA, &ota_packet(0, &image[..16]));
    rig.write(OTA, &ota_packet(1, &image[16..32]));
    assert_eq!(status(&mut rig).1, 2);
}

#[test]
fn a_block_while_erasing_stops_the_erase_and_each_block_erases_only_its_own_sector() {
    let mut rig = Rig::new(DIMMABLE);
    rig.connect();
    let image = make_image(20000, 3);
    let mut erase = [0u8; 20];
    erase[2] = 6;
    rig.central().send_att(&[&[0x52, OTA as u8, 0][..], &erase].concat());
    rig.central().send_att(&[&[0x52, OTA as u8, 0][..], &ota_packet(0, &image[..16])].concat());
    rig.run(100);
    assert_eq!(rig.world.borrow().erased_sectors, [0], "only the sector the block went to");
    assert_eq!(status(&mut rig), (3, 0, 1));
    rig.run(500);
    assert_eq!(rig.world.borrow().erased_sectors, [0], "the erase does not go on afterwards");
    for (i, block) in image.chunks(16).enumerate().skip(1) {
        let mut b = block.to_vec();
        b.resize(16, 0xff);
        rig.write(OTA, &ota_packet(i as u16, &b));
    }
    assert_eq!(rig.world.borrow().erased_sectors, [0, 0x1000, 0x2000, 0x3000, 0x4000], "one sector at a time, as the blocks reach it");
    let blocks = image.len().div_ceil(16) as u16;
    rig.write(OTA, &ota_packet(blocks, &[]));
    rig.run(1200);
    assert!(rig.world.borrow().activated);
}

#[test]
fn after_an_erase_the_first_block_must_be_block_zero() {
    let mut rig = Rig::new(DIMMABLE);
    rig.connect();
    let image = make_image(4000, 3);
    erase(&mut rig, &image);
    rig.run(500);
    assert_eq!(status(&mut rig).0, 2);
    rig.write(OTA, &ota_packet(1, &image[16..32]));
    assert_eq!((status(&mut rig).0, status(&mut rig).1), (4, 2));
}

#[test]
fn packets_too_short_for_a_block_are_ignored() {
    let mut rig = Rig::new(DIMMABLE);
    rig.connect();
    let image = make_image(640, 5);
    rig.write(OTA, &ota_packet(0, &image[..16]));
    for packet in [&[0x01, 0x00, 0x00][..], &[0x01], &[0x01, 0x00, 0x00, 0x00, 0x00]] {
        rig.write(OTA, packet);
        assert_eq!(status(&mut rig), (3, 0, 1), "{packet:02x?}");
    }
}

#[test]
fn a_finished_transfer_takes_nothing_more_until_its_restart() {
    let mut rig = Rig::new(DIMMABLE);
    rig.connect();
    let image = make_image(640, 5);
    let blocks = send_blocks(&mut rig, OTA, &image);
    rig.write(OTA, &ota_packet(blocks, &[]));
    rig.write(OTA, &ota_packet(0, &image[..16]));
    rig.write(OTA, &[0, 0, 4, 0]);
    rig.write(OTA, &ota_packet(0xfffe, &[]));
    assert_eq!(status(&mut rig), (4, 0, blocks));
    rig.run(1200);
    let w = rig.world.borrow();
    assert!(w.activated);
    assert_eq!(w.staging[..image.len()], image[..]);
}

fn send_in(rig: &mut Rig, image: &[u8], size: usize) -> u16 {
    for (i, block) in image.chunks(size).enumerate() {
        let mut b = block.to_vec();
        b.resize(size, 0xff);
        rig.write(OTA, &ota_packet(i as u16, &b));
    }
    image.len().div_ceil(size) as u16
}

#[test]
fn the_erase_goes_a_sector_every_10_ms_and_stops_at_the_end_of_the_staging_area() {
    let mut rig = Rig::new(DIMMABLE);
    rig.connect();
    let mut packet = [0u8; 20];
    packet[2] = 0xff;
    rig.write(OTA, &packet);
    rig.run(2000);
    let w = rig.world.borrow();
    assert_eq!(w.erased_sectors, (0..8).map(|i| i * 0x1000).collect::<Vec<u32>>(), "eight sectors of 4 KiB in the 32 KiB here");
    for pair in w.erased_at.windows(2) {
        let pause = pair[1] - pair[0] - 40 * MS;
        assert!((10 * MS..10 * MS + MS / 5).contains(&pause), "{pause} ticks between the end of an erase and the next");
    }
}

#[test]
fn what_an_erase_packet_is() {
    for (packet, erase) in [
        (&[0u8, 0, 2][..], true),
        (&[0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], true),
        (&[0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1], false),
        (&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], false),
        (&[1, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], false),
        (&[0, 1, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], false),
        (&[0, 0], false),
    ] {
        let mut rig = Rig::new(DIMMABLE);
        rig.connect();
        rig.write(OTA, packet);
        rig.run(500);
        assert_eq!(rig.world.borrow().erased_sectors.len(), if erase { 2 } else { 0 }, "{packet:02x?}");
        assert_eq!(status(&mut rig).0, if erase { 2 } else { 0 }, "{packet:02x?}");
    }
}

#[test]
fn the_status_tells_how_far_the_transfer_is() {
    let mut rig = Rig::new(DIMMABLE);
    rig.connect();
    let image = make_image(16_000, 4);
    for (i, block) in image.chunks(16).take(333).enumerate() {
        rig.write(OTA, &ota_packet(i as u16, block));
    }
    let s = rig.read(OTA);
    assert_eq!(s[..8], [3, 0, 0x4d, 0x01, 0x4d, 0x01, 0, 33], "333 blocks of 16 octets: 33 % of 16000");
    assert_eq!(s[8..], [0; 12]);
}

#[test]
fn the_smallest_image_is_64_octets() {
    for (len, good) in [(0x40, true), (0x3c, false)] {
        let mut rig = Rig::new(DIMMABLE);
        rig.connect();
        let image = make_image(len, 6);
        let blocks = send_blocks(&mut rig, OTA, &image);
        rig.write(OTA, &ota_packet(blocks, &[]));
        assert_eq!(status(&mut rig).1, if good { 0 } else { 2 }, "{len} octets");
        rig.run(1200);
        assert_eq!(rig.world.borrow().activated, good, "{len} octets");
    }
}

#[test]
fn an_image_fills_the_staging_area_exactly_and_no_block_reaches_past_it() {
    let mut rig = Rig::new(DIMMABLE);
    rig.connect();
    let image = make_image(crate::sim::STAGING, 8);
    let blocks = send_blocks(&mut rig, OTA, &image);
    rig.write(OTA, &ota_packet(blocks, &[]));
    assert_eq!(status(&mut rig), (4, 0, blocks));
    rig.run(1200);
    assert!(rig.world.borrow().activated);

    let mut rig = Rig::new(DIMMABLE);
    rig.connect();
    assert_eq!(rig.att(&[0x02, 64, 0]), [0x03, 64, 0]);
    let blocks = send_in(&mut rig, &image, 48);
    assert_eq!((status(&mut rig).0, status(&mut rig).1), (4, 2), "the last of {blocks} blocks of 48 octets reached past the end");
}

#[test]
fn the_boot_mark_is_held_back_whichever_block_brings_it() {
    for size in [8, 12, 9] {
        let mut rig = Rig::new(DIMMABLE);
        rig.connect();
        let image = make_image(600, 2);
        let blocks = send_in(&mut rig, &image, size);
        assert_eq!(rig.world.borrow().staging[8], 0xff, "blocks of {size}");
        rig.write(OTA, &ota_packet(blocks, &[]));
        rig.run(1200);
        let w = rig.world.borrow();
        assert!(w.activated, "blocks of {size}");
        assert_eq!(w.staging[..image.len()], image[..], "blocks of {size}");
    }
}

#[test]
fn blocks_may_be_one_octet_and_the_last_shorter_but_none_longer_than_the_first() {
    let mut rig = Rig::new(DIMMABLE);
    rig.connect();
    rig.write(OTA, &ota_packet(0, &[0x11]));
    assert_eq!(status(&mut rig), (3, 0, 1), "a block of one octet");

    let mut rig = Rig::new(DIMMABLE);
    rig.connect();
    let image = make_image(1000, 4);
    for (i, block) in image.chunks(16).enumerate() {
        rig.write(OTA, &ota_packet(i as u16, block));
    }
    let blocks = image.len().div_ceil(16) as u16;
    rig.write(OTA, &ota_packet(blocks, &[]));
    assert_eq!(status(&mut rig), (4, 0, blocks), "the last block of 8 octets");
    rig.run(1200);
    assert!(rig.world.borrow().activated);

    let mut rig = Rig::new(DIMMABLE);
    rig.connect();
    rig.write(OTA, &ota_packet(0, &image[..16]));
    rig.write(OTA, &ota_packet(1, &image[16..33]));
    assert_eq!((status(&mut rig).0, status(&mut rig).1), (4, 2), "17 octets after 16");
}
