//! Experimental: the Govee app's "Vibrant" look of the H16B0, over LAN.
//!
//! The app paints the lamp with a blend of up to five colours. Over LAN that
//! is an upload that gives every position of the lamp its own colour (kind
//! `03` of the `a3` upload that also carries scene parameters), followed by
//! `33 05 0a 84 03`, which shows the painting.
//!
//! Found by kaisengit by painting on their own H16B0; see
//! <https://github.com/kaisengit/govee2mqtt/blob/custom/docs/PROBING.md>.
//! The layout of the upload is the one that
//! <https://github.com/teh-hippo/ha-govee-led-ble/blob/master/tools/ble/kaitai/speculative/h607c_paint_body.ksy>
//! assumes for the H607C. Add a model only once someone with that lamp has
//! seen it painted.
//!
//! The lamp reports none of this back, so what is shown is what was last
//! asked for.

/// The effect that paints the lamp, as offered in its effect list
pub const VIBRANT_EFFECT: &str = "Vibrant";

/// How many colours the blend is made of, as in the Govee app
pub const VIBRANT_SLOTS: usize = 5;

/// One of the colours of the blend. One that is off is left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VibrantSlot {
    pub rgb: (u8, u8, u8),
    pub on: bool,
}

/// The colours a lamp is painted with until others are chosen
pub const DEFAULT_SLOTS: [VibrantSlot; VIBRANT_SLOTS] = [
    slot(0xff, 0x00, 0x00),
    slot(0xff, 0xc8, 0x00),
    slot(0x00, 0xff, 0x40),
    slot(0x00, 0x60, 0xff),
    slot(0xff, 0x00, 0xc8),
];

const fn slot(r: u8, g: u8, b: u8) -> VibrantSlot {
    VibrantSlot {
        rgb: (r, g, b),
        on: true,
    }
}

/// The positions that can be painted, from the top of the lamp to its
/// bottom, or None for a model that is not known to take a painting.
///
/// On the H16B0 the bar has 6 positions for each of its 8 segments, counted
/// from its bottom, then the upper ring has 8 and the lower ring 10.
pub fn paint_order(sku: &str) -> Option<Vec<u8>> {
    match sku {
        "H16B0" => Some((0..48).rev().chain(48..66).collect()),
        _ => None,
    }
}

/// Whether the model takes a painting
pub fn can_paint(sku: &str) -> bool {
    paint_order(sku).is_some()
}

/// Spreads the colours evenly over `count` positions, blending from each to
/// the next. Empty when there are no colours.
fn blend(colours: &[(u8, u8, u8)], count: usize) -> Vec<(u8, u8, u8)> {
    let Some(&first) = colours.first() else {
        return vec![];
    };
    if colours.len() < 2 || count < 2 {
        return vec![first; count];
    }
    let last_pair = colours.len() - 2;
    (0..count)
        .map(|n| {
            let at = n as f32 / (count - 1) as f32 * (colours.len() - 1) as f32;
            let index = (at as usize).min(last_pair);
            let fraction = at - index as f32;
            let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * fraction).round() as u8;
            match (colours.get(index), colours.get(index + 1)) {
                (Some(a), Some(b)) => (mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2)),
                _ => first,
            }
        })
        .collect()
}

/// A multi-packet upload of the given kind: lines of 19 bytes that start
/// with `a3` and their number, the first of which also holds the number of
/// lines and the kind, and the last of which is numbered `ff`
fn upload(kind: u8, body: &[u8]) -> Vec<Vec<u8>> {
    const LINE: usize = 19;
    // What a line holds besides `a3` and its number
    const FIRST: usize = LINE - 5;
    const OTHER: usize = LINE - 2;

    let (head, rest) = body.split_at(body.len().min(FIRST));
    let more: Vec<&[u8]> = rest.chunks(OTHER).collect();
    let count = (more.len() + 1) as u8;

    let mut first = vec![0xa3, 0x00, 0x01, count, kind];
    first.extend_from_slice(head);
    let mut lines = vec![first];
    for (n, chunk) in more.iter().enumerate() {
        let number = if n + 1 == more.len() {
            0xff
        } else {
            (n + 1) as u8
        };
        let mut line = vec![0xa3, number];
        line.extend_from_slice(chunk);
        lines.push(line);
    }
    lines
}

/// The packets that paint the lamp with a blend of the colours of the slots
/// that are on: the first at the top of the lamp, the last at its bottom.
/// None when the model takes no painting, or when every slot is off.
pub fn vibrant_packets(sku: &str, slots: &[VibrantSlot]) -> Option<Vec<Vec<u8>>> {
    const UPWARD: u8 = 9;
    const SHOW_PAINTING: [u8; 5] = [0x33, 0x05, 0x0a, 0x84, 0x03];

    let positions = paint_order(sku)?;
    let colours: Vec<(u8, u8, u8)> = slots
        .iter()
        .filter(|slot| slot.on)
        .map(|slot| slot.rgb)
        .collect();
    if colours.is_empty() {
        return None;
    }
    let colours = blend(&colours, positions.len());

    // Direction, speed, then the brightness and the colour of the background
    let mut body = vec![UPWARD, 0, 100, 0, 0, 0, positions.len() as u8];
    for (position, (r, g, b)) in positions.iter().zip(&colours) {
        body.extend_from_slice(&[1, *r, *g, *b, *position]);
    }

    let mut packets = upload(0x03, &body);
    packets.push(SHOW_PAINTING.to_vec());
    Some(packets)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(packet: &[u8]) -> String {
        packet.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// A painting that kaisengit's H16B0 has shown, as their probe sent it
    #[test]
    fn upload_matches_what_the_lamp_took() {
        let mut body = vec![9, 0, 100, 0, 0, 0, 2, 10, 0xff, 0, 0];
        body.extend(0..10);
        body.extend([10, 0, 0, 0xff]);
        body.extend(10..20);
        let lines: Vec<String> = upload(0x03, &body).iter().map(|l| hex(l)).collect();
        assert_eq!(
            lines,
            [
                "a300010303090064000000020aff0000000102",
                "a301030405060708090a0000ff0a0b0c0d0e0f",
                "a3ff10111213",
            ]
        );
    }

    #[test]
    fn blend_runs_from_the_first_colour_to_the_last() {
        let red = (255, 0, 0);
        let blue = (0, 0, 255);
        assert_eq!(blend(&[], 3), vec![]);
        assert_eq!(blend(&[red], 3), vec![red; 3]);
        assert_eq!(blend(&[red, blue], 3), vec![red, (128, 0, 128), blue]);
        assert_eq!(blend(&[red, blue], 1), vec![red]);
    }

    #[test]
    fn the_h16b0_is_painted_from_the_top_of_its_bar_down() {
        let order = paint_order("H16B0").unwrap();
        assert_eq!(order.len(), 66);
        assert_eq!(order.first(), Some(&47));
        assert_eq!(order.get(47), Some(&0));
        assert_eq!(order.get(48), Some(&48));
        assert_eq!(order.last(), Some(&65));

        let red = slot(255, 0, 0);
        let blue = slot(0, 0, 255);
        let packets = vibrant_packets("H16B0", &[red, blue]).unwrap();
        // 7 bytes of settings and 5 for each of the 66 positions, 14 in the
        // first line and 17 in each of the others
        assert_eq!(packets.len(), 1 + (7 + 66 * 5 - 14usize).div_ceil(17) + 1);
        // The first colour is at the top of the bar, which is position 47
        assert_eq!(
            hex(packets.first().unwrap()),
            "a3000114030900640000004201ff00002f01fb"
        );
        assert_eq!(hex(packets.last().unwrap()), "33050a8403");
        for line in &packets {
            assert!(line.len() <= 19);
        }
    }

    #[test]
    fn slots_that_are_off_are_left_out() {
        let red = slot(255, 0, 0);
        let off = VibrantSlot {
            on: false,
            ..slot(0, 0, 255)
        };
        assert_eq!(
            vibrant_packets("H16B0", &[red, off]),
            vibrant_packets("H16B0", &[red])
        );
        assert_eq!(vibrant_packets("H16B0", &[off]), None);
        assert_eq!(vibrant_packets("H60B0", &[red]), None);
        assert!(can_paint("H16B0"));
        assert!(!can_paint("H7025"));
    }
}
