use std::fs::File;
use std::io::{self, Write};
use std::path::Path;

pub const MAGIC: u32 = 0xA1B2C3D4;
pub const SNAPLEN: u32 = 256;
pub const LINKTYPE_IEEE802_15_4_WITHFCS: u32 = 195;
pub const HEADER_LEN: usize = 24;
pub const RECORD_HEAD_LEN: usize = 16;

pub fn header() -> [u8; HEADER_LEN] {
    let mut h = [0u8; HEADER_LEN];
    h[0..4].copy_from_slice(&MAGIC.to_le_bytes());
    h[4..6].copy_from_slice(&2u16.to_le_bytes());
    h[6..8].copy_from_slice(&4u16.to_le_bytes());
    h[16..20].copy_from_slice(&SNAPLEN.to_le_bytes());
    h[20..24].copy_from_slice(&LINKTYPE_IEEE802_15_4_WITHFCS.to_le_bytes());
    h
}

pub fn record(ms: f64, psdu: &[u8], orig_len: usize) -> Vec<u8> {
    let us = (ms * 1000.0) as u64;
    let mut r = Vec::with_capacity(RECORD_HEAD_LEN + psdu.len());
    r.extend_from_slice(&((us / 1_000_000) as u32).to_le_bytes());
    r.extend_from_slice(&((us % 1_000_000) as u32).to_le_bytes());
    r.extend_from_slice(&(psdu.len() as u32).to_le_bytes());
    r.extend_from_slice(&(orig_len.max(psdu.len()) as u32).to_le_bytes());
    r.extend_from_slice(psdu);
    r
}

pub struct Pcap<W: Write = File> {
    w: W,
}

impl Pcap<File> {
    pub fn create(path: &Path) -> io::Result<Pcap<File>> {
        Pcap::new(File::create(path)?)
    }
}

impl<W: Write> Pcap<W> {
    pub fn new(mut w: W) -> io::Result<Pcap<W>> {
        w.write_all(&header())?;
        Ok(Pcap { w })
    }

    pub fn write(&mut self, ms: f64, psdu: &[u8]) -> io::Result<()> {
        self.write_cut(ms, psdu, psdu.len())
    }

    pub fn write_cut(&mut self, ms: f64, psdu: &[u8], orig_len: usize) -> io::Result<()> {
        self.w.write_all(&record(ms, psdu, orig_len))?;
        self.w.flush()
    }

    pub fn into_inner(self) -> W {
        self.w
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_a_vec_and_to_a_file_the_same_bytes() {
        let frames: [(f64, &[u8]); 3] = [(0.0, &[0x02, 0x00, 0x41, 0x8d, 0x5e]), (1234.5, &[0x41, 0x88, 0x10, 0xff, 0xff]), (61_000.25, &[])];
        let path = std::env::temp_dir().join(format!("scenarios-pcap-{}.pcap", std::process::id()));
        let mut f = Pcap::create(&path).unwrap();
        let mut v = Pcap::new(Vec::new()).unwrap();
        for (t, p) in frames {
            f.write(t, p).unwrap();
            v.write(t, p).unwrap();
        }
        drop(f);
        let file = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        let v = v.into_inner();
        assert_eq!(file, v);
        assert_eq!(v.len(), HEADER_LEN + 3 * RECORD_HEAD_LEN + 10);
        assert_eq!(&v[20..24], &195u32.to_le_bytes());
        let r1 = &v[HEADER_LEN + RECORD_HEAD_LEN + 5..];
        assert_eq!(&r1[..16], [1, 0, 0, 0, 0x04, 0x94, 0x03, 0, 5, 0, 0, 0, 5, 0, 0, 0]);
    }
}
