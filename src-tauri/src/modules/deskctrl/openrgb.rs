//! Colors through OpenRGB, a program of its own that the user installs and starts. Holistic only talks to the server OpenRGB
//! offers on this PC, over 127.0.0.1, after the user switched that on, and only on a click. Nothing of OpenRGB comes with
//! Holistic, no driver either. This is version 0 of its protocol, which every version of OpenRGB still speaks.
use serde::Serialize;
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    time::{Duration, Instant},
};

const PORT: u16 = 6742;
const COUNT: u32 = 0;
const DATA: u32 = 1;
const CLIENT_NAME: u32 = 50;
const UPDATE_LEDS: u32 = 1050;
const CUSTOM_MODE: u32 = 1100;
/// Far more than a real answer needs.
const MOST_BYTES: usize = 4 << 20;
const MOST_DEVICES: u32 = 64;
const MOST_LEDS: usize = 4096;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Light {
    pub name: String,
    pub leds: usize,
    /// USB vendor and product, if OpenRGB reaches the device that way.
    pub model: String,
    #[serde(skip)]
    index: u32,
}

/// Reads the answers of a program this one does not control, so nothing in them is trusted.
struct Bytes<'a>(&'a [u8]);
impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }
    fn u16(&mut self) -> Option<usize> {
        Some(u16::from_le_bytes(*self.take(2)?.first_chunk()?) as usize)
    }
    fn text(&mut self) -> Option<String> {
        let n = self.u16()?;
        Some(String::from_utf8_lossy(self.take(n)?).trim_end_matches('\0').trim().to_string())
    }
}

fn parse(data: &[u8], index: u32) -> Option<Light> {
    let mut b = Bytes(data);
    // Size and type of the device.
    b.take(8)?;
    let name = b.text()?;
    let (_description, _version, _serial, location) = (b.text()?, b.text()?, b.text()?, b.text()?);
    let modes = b.u16()?;
    b.take(4)?;
    for _ in 0..modes {
        b.text()?;
        // Value, flags, speeds, numbers of colors, speed, direction, color mode.
        b.take(9 * 4)?;
        let colors = b.u16()?;
        b.take(colors * 4)?;
    }
    for _ in 0..b.u16()? {
        b.text()?;
        b.take(4 * 4)?;
        let matrix = b.u16()?;
        b.take(matrix)?;
    }
    let leds = b.u16()?;
    Some(Light { name, leds, model: super::battery::model(&location.to_uppercase()).unwrap_or_default(), index })
}

struct Server(TcpStream);

impl Server {
    fn connect(port: u16) -> Result<Self, String> {
        let at = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let s = TcpStream::connect_timeout(&at, Duration::from_millis(300))
            .map_err(|_| "OpenRGB does not answer. Start OpenRGB and its SDK server, then try again".to_string())?;
        let wait = Some(Duration::from_millis(1000));
        s.set_read_timeout(wait).and_then(|()| s.set_write_timeout(wait)).map_err(|e| e.to_string())?;
        let mut server = Self(s);
        server.send(0, CLIENT_NAME, b"Holistic\0")?;
        Ok(server)
    }
    fn send(&mut self, device: u32, packet: u32, data: &[u8]) -> Result<(), String> {
        let mut p = b"ORGB".to_vec();
        for n in [device, packet, data.len() as u32] {
            p.extend(n.to_le_bytes());
        }
        p.extend(data);
        self.0.write_all(&p).map_err(|_| "OpenRGB closed the connection".into())
    }
    /// Skips what was not asked for, such as the news that the list changed.
    fn answer(&mut self, packet: u32) -> Result<Vec<u8>, String> {
        let wrong = || "OpenRGB gave an answer Holistic does not understand".to_string();
        let end = Instant::now() + Duration::from_secs(3);
        while Instant::now() < end {
            let mut head = [0; 16];
            self.0.read_exact(&mut head).map_err(|_| wrong())?;
            let word = |at: usize| u32::from_le_bytes(*head[at..].first_chunk().unwrap());
            let size = word(12) as usize;
            if &head[..4] != b"ORGB" || size > MOST_BYTES {
                return Err(wrong());
            }
            let mut data = vec![0; size];
            self.0.read_exact(&mut data).map_err(|_| wrong())?;
            if word(8) == packet {
                return Ok(data);
            }
        }
        Err(wrong())
    }
    fn lights(&mut self) -> Result<Vec<Light>, String> {
        self.send(0, COUNT, &[])?;
        let count = self.answer(COUNT)?.first_chunk().map_or(0, |b| u32::from_le_bytes(*b));
        let mut out = vec![];
        for index in 0..count.min(MOST_DEVICES) {
            self.send(index, DATA, &[])?;
            out.extend(parse(&self.answer(DATA)?, index));
        }
        Ok(out)
    }
}

/// `#rrggbb`
fn color(text: &str) -> Option<[u8; 3]> {
    let hex = text.strip_prefix('#').filter(|h| h.len() == 6 && h.chars().all(|c| c.is_ascii_hexdigit()))?;
    let n = u32::from_str_radix(hex, 16).ok()?.to_be_bytes();
    Some([n[1], n[2], n[3]])
}

pub fn lights() -> Result<Vec<Light>, String> {
    Server::connect(PORT)?.lights()
}

/// Gives every light of every device one color. Returns the number of devices.
pub fn paint(to: &str) -> Result<usize, String> {
    paint_at(PORT, to)
}
fn paint_at(port: u16, to: &str) -> Result<usize, String> {
    let [r, g, b] = color(to).ok_or("That is not a color")?;
    let mut server = Server::connect(port)?;
    let lights: Vec<Light> = server.lights()?.into_iter().filter(|l| (1..=MOST_LEDS).contains(&l.leds)).collect();
    for l in &lights {
        server.send(l.index, CUSTOM_MODE, &[])?;
        let mut data = (6 + 4 * l.leds as u32).to_le_bytes().to_vec();
        data.extend((l.leds as u16).to_le_bytes());
        (0..l.leds).for_each(|_| data.extend([r, g, b, 0]));
        server.send(l.index, UPDATE_LEDS, &data)?;
    }
    Ok(lights.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{net::TcpListener, thread};

    fn device(name: &str, location: &str, leds: u16) -> Vec<u8> {
        let text = |t: &str| [&(t.len() as u16 + 1).to_le_bytes()[..], t.as_bytes(), &[0]].concat();
        let mut d = vec![0; 8];
        for t in [name, "a description", "1.0", "", location] {
            d.extend(text(t));
        }
        // One mode with two colors, one zone with a matrix of 12 bytes.
        d.extend([1, 0, 0, 0, 0, 0]);
        d.extend(text("Direct"));
        d.extend([7; 36]);
        d.extend([2, 0, 1, 1, 1, 1, 2, 2, 2, 2]);
        d.extend([1, 0]);
        d.extend(text("Keys"));
        d.extend([9; 16]);
        d.extend([12, 0]);
        d.extend([5; 12]);
        d.extend(leds.to_le_bytes());
        d
    }

    #[test]
    fn devices_are_understood_and_broken_data_is_not_followed() {
        let d = device("Razer Viper", r"HID: \\?\hid#vid_1532&pid_00c1&mi_00", 3);
        let l = parse(&d, 4).unwrap();
        assert_eq!((l.name.as_str(), l.leds, l.model.as_str(), l.index), ("Razer Viper", 3, "1532:00C1", 4));
        for cut in 0..d.len() {
            assert_eq!(parse(&d[..cut], 0), None);
        }
        assert_eq!(color("#ff8000"), Some([255, 128, 0]));
        assert!(["ff8000", "#ff80", "#gg8000", "#+f8000"].iter().all(|t| color(t).is_none()));
    }

    #[test]
    fn a_color_reaches_every_light() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let mut s = listener.accept().unwrap().0;
            let mut seen = vec![];
            let mut head = [0; 16];
            while s.read_exact(&mut head).is_ok() {
                let word = |at: usize| u32::from_le_bytes(*head[at..].first_chunk().unwrap());
                let mut data = vec![0; word(12) as usize];
                s.read_exact(&mut data).unwrap();
                let mut reply = |id: u32, body: &[u8]| {
                    let p = [b"ORGB", &[0; 4], &id.to_le_bytes(), &(body.len() as u32).to_le_bytes(), body].concat();
                    s.write_all(&p).unwrap();
                };
                match word(8) {
                    COUNT => {
                        reply(100, &[]);
                        reply(COUNT, &2u32.to_le_bytes());
                    }
                    DATA => reply(DATA, &if word(4) == 0 { device("Mouse", "", 2) } else { device("No lights", "", 0) }),
                    id => seen.push((word(4), id, data)),
                }
            }
            seen
        });
        assert_eq!(paint_at(port, "#102030"), Ok(1));
        let seen = server.join().unwrap();
        assert_eq!(seen[0], (0, CLIENT_NAME, b"Holistic\0".to_vec()));
        assert_eq!(seen[1], (0, CUSTOM_MODE, vec![]));
        assert_eq!(seen[2], (0, UPDATE_LEDS, vec![14, 0, 0, 0, 2, 0, 0x10, 0x20, 0x30, 0, 0x10, 0x20, 0x30, 0]));
        assert_eq!(seen.len(), 3);
    }

    #[test]
    fn nobody_listening_is_said_plainly() {
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap().local_addr().unwrap().port();
        assert!(paint_at(port, "#102030").unwrap_err().starts_with("OpenRGB does not answer"));
    }
}
