//! The colours of a light effect, to play one of Govee's scenes in others.
//!
//! Each layer of an effect ends its description with a palette, see
//! `scene_speed` for the layout. Only the bytes of the palettes are replaced,
//! so the rest of the effect stays as Govee made it.

use crate::scene_speed::parse_scene;

pub type Rgb = [u8; 3];

pub struct SceneColours {
    data: Vec<u8>,
    /// Where each colour of each palette starts
    places: Vec<usize>,
}

impl SceneColours {
    /// `None` if the effect has no colours, or is laid out in a way that is not
    /// understood
    pub fn of(scence_param: &str) -> Option<Self> {
        let data = data_encoding::BASE64.decode(scence_param.as_bytes()).ok()?;
        let places = places_of(&data, 0)?;
        Some(Self { data, places })
    }

    /// The same, of an effect as it is sent to a light, which differs from the
    /// one in the library at its start (see `ScenePrefixRules` in `ble`)
    pub fn of_upload(data: Vec<u8>) -> Option<Self> {
        let places = match *data.as_slice() {
            // The layers of an H60B0 effect, and then its ripple light
            [0x5a, high, low, ..] => {
                let len = usize::from(u16::from_be_bytes([high, low]));
                places_of(data.get(3..3 + len)?, 3)
            }
            // Most models have a marker in front
            [0x02, ref rest @ ..] => places_of(rest, 1).or_else(|| places_of(&data, 0)),
            _ => places_of(&data, 0),
        }?;
        Some(Self { data, places })
    }

    fn at(&self, place: usize) -> Option<Rgb> {
        self.data.get(place..place + 3)?.try_into().ok()
    }

    /// Each colour once, in the order in which the effect names them
    pub fn distinct(&self) -> Vec<Rgb> {
        let mut result = vec![];
        for colour in self.places.iter().filter_map(|place| self.at(*place)) {
            if !result.contains(&colour) {
                result.push(colour);
            }
        }
        result
    }

    /// The effect with each of its `distinct` colours replaced by the one at the
    /// same position in `wanted`
    pub fn replaced(&self, wanted: &[Rgb]) -> anyhow::Result<Vec<u8>> {
        let distinct = self.distinct();
        anyhow::ensure!(
            wanted.len() == distinct.len(),
            "the scene has {} colors, not {}",
            distinct.len(),
            wanted.len()
        );
        let mut data = self.data.clone();
        for place in &self.places {
            let old = self.at(*place);
            let new = distinct
                .iter()
                .zip(wanted)
                .find(|(colour, _)| Some(**colour) == old)
                .map(|(_, new)| new);
            if let (Some(new), Some(bytes)) = (new, data.get_mut(*place..place + 3)) {
                bytes.copy_from_slice(new);
            }
        }
        Ok(data)
    }
}

/// Where each colour of `data` starts. The data starts `base` bytes into the
/// effect.
fn places_of(data: &[u8], base: usize) -> Option<Vec<usize>> {
    let places: Vec<usize> = parse_scene(data)?
        .layers
        .iter()
        .flat_map(|layer| (0..layer.num_colours).map(|nth| layer.palette + 3 * nth))
        .collect();
    let is_whole = places.iter().all(|at| data.get(*at..at + 3).is_some());
    (is_whole && !places.is_empty()).then(|| places.iter().map(|at| base + at).collect())
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::scene_speed::tests::{DUSK_PARAM, FIREFLY_PARAM, H16B0_FIRE_PARAM, RIVER_PARAM};

    fn decode(param: &str) -> Vec<u8> {
        data_encoding::BASE64.decode(param.as_bytes()).unwrap()
    }

    #[test]
    fn a_scene_keeps_all_but_its_colours() {
        let river = SceneColours::of(RIVER_PARAM).unwrap();
        let colours = river.distinct();
        assert_eq!(colours[0], [0x21, 0xfe, 0x77]);
        assert_eq!(river.replaced(&colours).unwrap(), decode(RIVER_PARAM));

        let wanted: Vec<Rgb> = (0..colours.len() as u8).map(|n| [n, 200, n]).collect();
        let (before, after) = (decode(RIVER_PARAM), river.replaced(&wanted).unwrap());
        let changed = data_encoding::BASE64.encode(&after);
        assert_eq!(SceneColours::of(&changed).unwrap().distinct(), wanted);
        assert_eq!(before.len(), after.len());
        for (at, (a, b)) in before.iter().zip(&after).enumerate() {
            let is_colour = river.places.iter().any(|p| (*p..p + 3).contains(&at));
            assert!(a == b || is_colour, "byte {at}");
        }
        assert!(river.replaced(&wanted[1..]).is_err());

        // Two that become the same can no longer be told apart
        let same = river.replaced(&vec![[1, 2, 3]; colours.len()]).unwrap();
        let same = SceneColours::of(&data_encoding::BASE64.encode(&same));
        assert_eq!(same.unwrap().distinct(), [[1, 2, 3]]);
    }

    #[test]
    fn the_other_kinds_of_scenes() {
        let fire = SceneColours::of(H16B0_FIRE_PARAM).unwrap().distinct();
        assert_eq!(fire[..2], [[0xff, 0x2a, 0x00], [0xff, 0x00, 0x00]]);
        // Its ripple light keeps its colours
        let dusk = SceneColours::of(DUSK_PARAM).unwrap().distinct();
        assert_eq!(dusk, [[0x00, 0x00, 0xff], [0x4c, 0x11, 0xfe]]);
        assert!(SceneColours::of(FIREFLY_PARAM).is_none());
        assert!(SceneColours::of("").is_none());
        assert!(SceneColours::of("not base64").is_none());

        for param in [RIVER_PARAM, H16B0_FIRE_PARAM, DUSK_PARAM] {
            let data = decode(param);
            for len in 0..data.len() {
                SceneColours::of_upload(data[..len].to_vec());
                let marked = [&[0x5a, 0, 40], &data[..len]].concat();
                SceneColours::of_upload(marked);
                if let Some(cut) = SceneColours::of(&data_encoding::BASE64.encode(&data[..len])) {
                    cut.replaced(&cut.distinct()).unwrap();
                }
            }
        }
    }
}
