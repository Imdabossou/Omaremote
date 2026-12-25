// SPDX-License-Identifier: GPL-3.0-or-later
//! The code pack: thousands of remotes in one file that opens at once. It
//! starts with an index of kinds of device, brands and models; each
//! brand's remotes are compressed on their own and read when asked for.
//! `examples/make-pack.rs` writes it.

use std::io::{Read, Write};

use anyhow::{ensure, Context};
use flate2::{read::ZlibDecoder, write::ZlibEncoder, Compression};
use serde::{Deserialize, Serialize};

use crate::store::Button;

const MAGIC: &[u8; 8] = b"OMRPACK1";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Model {
    pub name: String,
    pub buttons: Vec<Button>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Brand {
    pub category: String,
    pub name: String,
    /// How many remotes it has.
    pub models: usize,
    offset: usize,
    length: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Index {
    /// Where the codes come from.
    source: String,
    brands: Vec<Brand>,
}

pub struct Pack {
    data: &'static [u8],
    index: Index,
}

/// The pack in the program.
pub fn builtin() -> anyhow::Result<Pack> {
    Pack::open(include_bytes!("../data/codes.pack"))
}

impl Pack {
    pub fn open(data: &'static [u8]) -> anyhow::Result<Pack> {
        let rest = data.strip_prefix(MAGIC).context("not a code pack")?;
        let (length, rest) = rest.split_first_chunk::<4>().context("no index")?;
        let length = u32::from_le_bytes(*length) as usize;
        ensure!(length <= rest.len(), "the index is cut off");
        let (index, data) = rest.split_at(length);
        let index = serde_json::from_reader(ZlibDecoder::new(index)).context("index")?;
        Ok(Pack { data, index })
    }

    pub fn source(&self) -> &str {
        &self.index.source
    }

    /// The kinds of device, in the pack's order, with how many brands each
    /// has.
    pub fn categories(&self) -> Vec<(&str, usize)> {
        let mut out: Vec<(&str, usize)> = Vec::new();
        for b in &self.index.brands {
            match out.last_mut() {
                Some((name, n)) if *name == b.category => *n += 1,
                _ => out.push((&b.category, 1)),
            }
        }
        out
    }

    pub fn brands(&self, category: &str) -> Vec<&Brand> {
        self.index
            .brands
            .iter()
            .filter(|b| b.category == category)
            .collect()
    }

    pub fn models(&self, brand: &Brand) -> anyhow::Result<Vec<Model>> {
        let end = brand
            .offset
            .checked_add(brand.length)
            .context("past the end")?;
        let blob = self.data.get(brand.offset..end).context("past the end")?;
        let mut text = Vec::new();
        ZlibDecoder::new(blob).read_to_end(&mut text)?;
        Ok(serde_json::from_slice(&text)?)
    }
}

/// A pack of `brands` ((kind of device, brand, its remotes), with one
/// kind's brands together).
pub fn write(
    source: &str,
    brands: Vec<(String, String, Vec<Model>)>,
    mut out: impl Write,
) -> anyhow::Result<()> {
    let squeeze = |bytes: &[u8]| -> std::io::Result<Vec<u8>> {
        let mut z = ZlibEncoder::new(Vec::new(), Compression::best());
        z.write_all(bytes)?;
        z.finish()
    };
    let mut data = Vec::new();
    let mut index = Index {
        source: source.into(),
        brands: Vec::new(),
    };
    for (category, name, models) in brands {
        let blob = squeeze(&serde_json::to_vec(&models)?)?;
        index.brands.push(Brand {
            category,
            name,
            models: models.len(),
            offset: data.len(),
            length: blob.len(),
        });
        data.extend(blob);
    }
    let index = squeeze(&serde_json::to_vec(&index)?)?;
    out.write_all(MAGIC)?;
    out.write_all(&u32::try_from(index.len())?.to_le_bytes())?;
    out.write_all(&index)?;
    out.write_all(&data)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::find::{Finder, Next};
    use crate::signal::{Protocol, Signal};

    #[test]
    fn written_and_read_back() {
        let model = |name: &str| Model {
            name: name.into(),
            buttons: vec![Button {
                name: "Power".into(),
                signal: Signal::Code {
                    protocol: Protocol::Rc5,
                    address: 0,
                    command: 12,
                },
            }],
        };
        let brand = |c: &str, b: &str, m: Vec<Model>| (c.to_string(), b.to_string(), m);
        let mut out = Vec::new();
        write(
            "test",
            vec![
                brand("TV", "Aaa", vec![model("1"), model("2")]),
                brand("TV", "Bbb", vec![model("3")]),
                brand("Fan", "Aaa", vec![model("4")]),
            ],
            &mut out,
        )
        .unwrap();
        let bytes: &'static [u8] = out.leak();
        let p = Pack::open(bytes).unwrap();
        assert_eq!(p.categories(), [("TV", 2), ("Fan", 1)]);
        let tv = p.brands("TV");
        assert_eq!((tv[0].models, tv[1].name.as_str()), (2, "Bbb"));
        assert_eq!(p.models(tv[1]).unwrap(), [model("3")]);
        assert!(Pack::open(&bytes[..20]).is_err());
        assert!(Pack::open(b"something else").is_err());
    }

    /// Every remote in the built-in pack can be sent, and every brand's
    /// search ends.
    #[test]
    fn the_builtin_pack_is_sound() {
        let p = builtin().unwrap();
        assert!(p.categories().len() > 5);
        assert_eq!(p.categories()[0].0, "TV");
        for (category, _) in p.categories() {
            for brand in p.brands(category) {
                let models = p.models(brand).unwrap();
                assert_eq!(models.len(), brand.models);
                assert!(!models.is_empty());
                let slices: Vec<&[Button]> = models.iter().map(|m| m.buttons.as_slice()).collect();
                for b in slices.iter().copied().flatten() {
                    assert!(b.signal.valid(), "{category} {}: {}", brand.name, b.name);
                    let press = b.signal.press(true);
                    for burst in [press.first, press.repeat] {
                        assert!(burst.times.len() % 2 == 1 && burst.times.len() < 1024);
                        assert!(burst.length_us() <= 1_000_000);
                    }
                }
                for answer in [true, false] {
                    let mut f = Finder::new(slices.iter().copied());
                    let mut n = 0;
                    while let Next::Try { .. } = f.next(&slices) {
                        match answer {
                            true => f.worked(),
                            false => f.did_nothing(),
                        }
                        n += 1;
                        assert!(n < 2000, "{category} {} never ends", brand.name);
                    }
                }
            }
        }
    }
}
