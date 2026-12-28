//! Changes that Rove makes to the Chromium library in memory. The file on the disk stays as it is. CEF has no setting
//! for these. Rove knows the code of two builds, the one of Arch Linux and the official one. A library with other code
//! is left alone.

use std::fs;
use std::io::{Error, Result};
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::Path;

struct Change {
    what: &'static str,
    /// One for each build.
    places: &'static [Place],
}

struct Place {
    /// The code around the place, as hex. `??` is any byte, but not in the first four.
    code: &'static str,
    /// Where in that code the new bytes go.
    at: usize,
    new: New,
}

enum New {
    Bytes([u8; 4]),
    /// The place has "mov esi, 1" and "call A". It becomes "mov esi, with" and "call B".
    Call {
        with: u8,
        /// From A to B.
        away: i32,
        /// How B starts. Nothing changes when B is not there.
        start: &'static str,
    },
}
use New::{Bytes, Call};

const CHANGES: [Change; 9] = [
    Change {
        what: "DevTools at the side of the page",
        // CEF: "if (browser->cef_delegate()) can_dock = false". It becomes "can_dock = true".
        places: &[
            Place {
                code: "4120c64180fe0175114889dfe8????????4885c0410f94c6eb034531f6",
                at: 20,
                new: Bytes([0x41, 0xb6, 0x01, 0x90]),
            },
            Place {
                code: "4120c54180fd0175104c89ffe8????????4885c00f94c1eb0231c9",
                at: 20,
                new: Bytes([0xb1, 0x01, 0x90, 0xeb]),
            },
        ],
    },
    Change {
        what: "popups of extensions without a delay",
        // CEF before 160 waits 2 seconds for an answer that never comes. It becomes 0.1 seconds.
        places: &[
            Place { code: "488d7598b980841e004c89ff4c89e2ff104d85ff", at: 5, new: Bytes(100_000_u32.to_le_bytes()) },
            Place {
                code: "4d896c2440498b07b980841e004c89ff4889de4c89e2ff104d85ff",
                at: 9,
                new: Bytes(100_000_u32.to_le_bytes()),
            },
        ],
    },
    Change {
        what: "windows without a profile button",
        // CEF asks the app only for the first window, and the others show every button. They become hidden.
        places: &[
            Place {
                code: "e85020f1ff4189c6498b07488b48c0498b040f4c89e24829c248c1ca034881fa84670700776642f6042a01745f4901cf4c89ffff5008eb0841b601eb2e41b601",
                at: 56,
                new: Bytes([0x41, 0xb6, 0x00, 0xeb]),
            },
            Place {
                code: "4489f64989c7e88d72f6ff4189c6498b07488b40c04c89ff4801c7498b0407ff5008488b03488b40c0488d3c03488b0403ff50084489f04883c4085b415e415f5dc341b601ebdb41b601ebe8",
                at: 71,
                new: Bytes([0x41, 0xb6, 0x00, 0xeb]),
            },
        ],
    },
    Change {
        what: "tab menu without the reading list",
        // The function that asks if the window has one answers "no".
        places: &[Place {
            code: "554889e553504889fb488b7f08e8????????4889c7e8????????84c0740431c0eb0a4889dfe8????????34014883c4085b5dc3",
            at: 0,
            new: Bytes([0x31, 0xc0, 0xc3, 0xcc]),
        }],
    },
    Change {
        what: "history menu without other devices",
        // The function that adds them returns at once.
        places: &[
            Place {
                code: "554889e54157415641554154534881ecd80000004889fb64488b042528000000488945d0488d3d????????67e8????????84c00f85????????488b7b58e8????????4889c767e8????????84c0",
                at: 0,
                new: Bytes([0xc3, 0x48, 0x89, 0xe5]),
            },
            Place {
                code: "554889e54157415641554154534881ecb80000004889fb488d3d????????e8????????84c07519488b7b58e8????????4889c7e8????????84c0",
                at: 0,
                new: Bytes([0xc3, 0x48, 0x89, 0xe5]),
            },
        ],
    },
    Change {
        what: "history menu without the side panel",
        // "Jump if there is no window" becomes "jump".
        places: &[
            Place {
                code: "488b7b5867e8????????4885c00f84b6000000488b7b58e8????????4889c767e8????????41be0100000084c07446be01000000",
                at: 13,
                new: Bytes([0xe9, 0xb7, 0x00, 0x00]),
            },
            Place {
                code: "488b7b58e8????????4885c00f84ae000000488b7b58e8????????4889c7e8????????41be0100000084c07443be01000000",
                at: 12,
                new: Bytes([0xe9, 0xaf, 0x00, 0x00]),
            },
        ],
    },
    Change {
        what: "larger titles of tabs",
        // TabTitle: "SetCollapseWhenHidden(true)", which the layout of tabs does not need. It becomes
        // "SetTextContext(CONTEXT_TOUCH_MENU)", the text with 14 pixels. Tabs have 12.
        places: &[Place {
            code: "4889dfbe0100000067e8????????4889df31f667e8????????4889dfbe0100000067e8????????64488b0425280000",
            at: 28,
            new: Call { with: 12, away: -0x2110, start: "554889e5415741564154534883ec103bb758030000750d" },
        }],
    },
    Change {
        what: "higher tabs at the side",
        // GetLayoutConstant: 30 pixels become 34.
        places: &[Place { code: "bb1e000000e9????????0fb6c08d1c4083c309e9", at: 1, new: Bytes([34, 0, 0, 0]) }],
    },
    Change {
        what: "wider tabs at the side",
        // GetLayoutConstant: the space around them, 12 pixels, becomes 8. The label in the address bar gets corners of 8.
        places: &[Place {
            code: "bb0c000000e9????????bb02000000e9????????bb10000000e9",
            at: 1,
            new: Bytes([8, 0, 0, 0]),
        }],
    },
];

/// The search reads the whole library, so `dir` keeps the result until Rove or the library changes.
pub fn change(dir: &Path) -> Result<()> {
    let maps = fs::read_to_string("/proc/self/maps")?;
    let line = maps.lines().find(|l| l.ends_with("/libcef.so") && l.split(' ').nth(1) == Some("r-xp"));
    let line = line.ok_or(Error::other("it is not loaded"))?;
    let hex = |text: &str| u64::from_str_radix(text, 16).map_err(Error::other);
    let (start, end) = line.split(' ').next().and_then(|range| range.split_once('-')).unwrap_or_default();
    let (start, end) = (hex(start)?, hex(end)?);
    let memory = fs::OpenOptions::new().read(true).write(true).open("/proc/self/mem")?;

    let file = fs::metadata(&line[line.find('/').unwrap_or_default()..])?;
    let key = format!("{} {} {}", env!("CARGO_PKG_VERSION"), file.size(), file.mtime());
    let saved = dir.join("library");
    let text = fs::read_to_string(&saved).unwrap_or_default();
    let known = text.split_once('\n').filter(|(of, _)| *of == key);
    let found: Vec<Option<u64>> = match known {
        Some((_, places)) => places.split(',').map(|place| place.parse().ok()).collect(),
        None => {
            // The library stays loaded until the program ends, and nothing else writes to its code.
            let code = unsafe { std::slice::from_raw_parts(start as *const u8, (end - start) as usize) };
            let found = find(code);
            let places: Vec<String> = found.iter().map(|p| p.map(|p| p.to_string()).unwrap_or_default()).collect();
            fs::write(saved, format!("{key}\n{}", places.join(",")))?;
            found
        }
    };
    for (change, found) in CHANGES.iter().zip(found) {
        let mut done = false;
        for place in change.places {
            let Some(address) = found.map(|found| start + found) else { continue };
            let read = |address: u64, code: &str| -> Result<bool> {
                let code = bytes(code);
                let mut now = vec![0; code.len()];
                memory.read_exact_at(&mut now, address)?;
                Ok(is_at(&code, &now))
            };
            if !read(address, place.code)? {
                continue;
            }
            let at = address + place.at as u64;
            match place.new {
                Bytes(new) => memory.write_all_at(&new, at)?,
                Call { with, away, start } => {
                    // 5 bytes of "mov", 2 of "call", and then the distance from the end of the call.
                    let mut distance = [0; 4];
                    memory.read_exact_at(&mut distance, at + 7)?;
                    let distance = i32::from_le_bytes(distance) + away;
                    if !read((at + 11).wrapping_add_signed(distance.into()), start)? {
                        continue;
                    }
                    memory.write_all_at(&[with], at + 1)?;
                    memory.write_all_at(&distance.to_le_bytes(), at + 7)?;
                }
            }
            done = true;
        }
        if !done {
            eprintln!("rove: this build of Chromium is new to Rove, so it has no {}", change.what);
        }
    }
    Ok(())
}

/// The position of each change, or nothing when the code is not there exactly once. It reads 240 MB, so every
/// processor takes a part.
fn find(code: &[u8]) -> Vec<Option<u64>> {
    let places =
        CHANGES.iter().enumerate().flat_map(|(id, change)| change.places.iter().map(move |p| (id, bytes(p.code))));
    let places: Vec<(usize, Vec<Option<u8>>)> = places.collect();
    let firsts: Vec<u32> =
        places.iter().map(|(_, p)| u32::from_le_bytes([0, 1, 2, 3].map(|at| p[at].unwrap_or_default()))).collect();
    let mut starts = [false; 256];
    firsts.iter().for_each(|first| starts[*first as usize & 0xff] = true);

    let search = |from: usize, to: usize| {
        let mut found = Vec::new();
        for at in from..to {
            if !starts[code[at] as usize] {
                continue;
            }
            let four = u32::from_le_bytes([code[at], code[at + 1], code[at + 2], code[at + 3]]);
            for (first, (id, place)) in firsts.iter().zip(&places) {
                if four == *first && is_at(place, &code[at..]) {
                    found.push((*id, at as u64));
                }
            }
        }
        found
    };
    let end = code.len().saturating_sub(3);
    let part = end / std::thread::available_parallelism().map_or(1, |n| n.get()) + 1;
    let found: Vec<(usize, u64)> = std::thread::scope(|scope| {
        let search = &search;
        let parts: Vec<_> =
            (0..end).step_by(part).map(|from| scope.spawn(move || search(from, end.min(from + part)))).collect();
        parts.into_iter().flat_map(|part| part.join().unwrap_or_default()).collect()
    });
    let only = |id| {
        let mut places = found.iter().filter(|(of, _)| *of == id).map(|(_, at)| *at);
        places.next().filter(|_| places.next().is_none())
    };
    (0..CHANGES.len()).map(only).collect()
}

fn is_at(place: &[Option<u8>], code: &[u8]) -> bool {
    code.len() >= place.len()
        && place.iter().zip(code).all(|(wanted, byte)| wanted.is_none_or(|wanted| wanted == *byte))
}

/// `??` becomes nothing.
fn bytes(code: &str) -> Vec<Option<u8>> {
    (0..code.len()).step_by(2).map(|at| u8::from_str_radix(&code[at..at + 2], 16).ok()).collect()
}
