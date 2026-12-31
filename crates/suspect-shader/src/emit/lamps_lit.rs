//! A lamp too many for its place on the screen is lit without a shadow there, not dark, where that is tried ([`super::TOUCH_LAMPS`]).
//!
//! `2620618869072a85` goes through the lamps that reach a block of 16 x 16 pixels and says of each that throws a shadow by how many rays it is looked
//! for there, or that it needs none and is dark. It does so for sixteen to a block. Of every other it says nothing: the table of the shadows keeps what
//! it was cleared with, which the lighting takes for dark. At night, among many lamps, that is dark boxes that come and go with every lamp.
//!
//! Here the program goes on to the others, by the way it has for a lamp that needs no rays, and writes that they are seen whole ([`WHOLE`]) where that
//! way writes that they are dark. The first sixteen get the very numbers they had. None of the others gets a ray, or a place in one of the program's
//! lists: how much those hold is not to be seen here, and the next programs run as often as the lists are said to be long. The price: a lamp behind a
//! wall shines through it in such a block.
//!
//! Which of the four pictures that way writes is the table is read from where it stands, right before the tiles' flags, as in the programs that trace.
//! If any word is not as expected the program stays as it is, and the log says so.

use super::strands::{CNDMASK, LIT, LONG, of, v, vop3};
use super::{Container, by_hash, sites};
use crate::ShaderError;
use crate::gfx10;
use crate::ir::{self, Inst, Program};

const PROGRAM: u64 = 0x2620_6188_6907_2a85;
/// A lamp that is seen whole, in the table. (0: not at all. From 256 on: where its mask is.)
const WHOLE: u32 = 255;
/// Whether the lamp is behind the sixteenth: s80 and s81, free since 0x21a4.
const BEHIND: u32 = 80;
/// What the table gets: v52 to v55, free since the program's first way through the lamps.
const TOLD: u32 = 52;
const LESS_I32: u32 = 0x81;
/// The numbers from 0 to 64 as operands.
const N: u32 = 128;

/// Words `put` in place of the program's own `has` at `at`.
struct Edit {
    at: usize,
    has: Vec<u32>,
    put: Vec<u32>,
}

fn edits() -> Vec<Edit> {
    // `to`: `behind` for a lamp behind the sixteenth, else `other`.
    let pick = |to: u32, other: u32, behind: u32| [vop3(LONG + CNDMASK, to), of(other, behind, BEHIND)];
    let then = |at: usize, has: &[u32], more: &[u32]| Edit { at, has: has.to_vec(), put: [has, more].concat() };
    let told: Vec<u32> = (0..4).flat_map(|i| [pick(TOLD + i, v(44 + i), LIT).as_slice(), &[WHOLE]].concat()).collect();
    let mut edits = vec![
        // The lamp has a shadow, and is one of sixteen: the first is enough.
        Edit { at: 0x2594, has: vec![0x8780_0002], put: Vec::new() },
        // v38, the lamps so far, has this one in it now.
        then(0x26cc, &[0x4A4C_4C81], &[vop3(LESS_I32, BEHIND), of(N + 16, v(38), 0)]),
        // v45, how it is traced: not at all. That keeps it out of every list but the two of the next place.
        then(0x2948, &[0xD501_002D, 0x0001_112C], &pick(45, v(45), N)),
        // v46: 0 sends a lamp to one of those two, whatever v45 is.
        then(0x2a50, &[0xD548_002E, 0x0205_2B2E], &pick(46, v(46), N + 1)),
        // v44 to v47, the noughts for a lamp without rays.
        then(0x2f44, &[0x7E66_0233], &told),
    ];
    // The table, at the block's four tiles.
    for (at, x, y) in [(0x2f4c, 41, 40), (0x2f7c, 42, 40), (0x2fac, 41, 43), (0x2fdc, 42, 43)] {
        let of_data = |data: u32| vec![0xF020_1F0A, 0x0007_0000 | data << 8 | x, y];
        edits.push(Edit { at, has: of_data(44), put: of_data(TOLD) });
    }
    edits
}

/// `p`, which is the program in `c`, with a word for every lamp if it is that one and somebody asked for it.
pub(super) fn apply(c: &Container, p: Program) -> Program {
    if !super::touched(super::TOUCH_LAMPS) || by_hash::hash(c) != PROGRAM {
        return p;
    }
    match all_told(&p) {
        Ok(with) => with,
        Err(why) => {
            sites::note(PROGRAM, &format!("no word for the lamps behind the sixteenth: {why}"));
            p
        }
    }
}

fn all_told(p: &Program) -> Result<Program, ShaderError> {
    let edits = edits();
    ir::rebuilt(p, |blocks| {
        // (By their places: copies of a block have the same ones.)
        let mut found = std::collections::BTreeSet::new();
        for block in blocks.iter_mut() {
            for inst in std::mem::take(&mut block.insts) {
                match edits.iter().find(|e| e.at == inst.machine.offset) {
                    Some(edit) if edit.has == inst.machine.words => {
                        found.insert(edit.at);
                        block.insts.extend(made(edit, p.wave64, p.vgprs)?);
                    }
                    Some(_) => return Err("other words in one of the places"),
                    None => block.insts.push(inst),
                }
            }
        }
        if found.len() == edits.len() { Ok(()) } else { Err("not all of the places") }
    })
}

/// What `edit` puts in.
fn made(edit: &Edit, wave64: bool, vgprs: u16) -> Result<Vec<Inst>, &'static str> {
    const END: u32 = 0xBF81_0000;
    let code: Vec<u8> = edit.put.iter().chain([&END]).flat_map(|w| w.to_le_bytes()).collect();
    let mut machine = gfx10::decode(&code).map_err(|_| "words that are no code")?;
    machine.pop();
    machine
        .into_iter()
        .map(|mut one| {
            one.offset = edit.at;
            ir::inst_of(one, wave64, vgprs).ok().flatten().ok_or("an instruction put in")
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A program with the words the rule looks for where it does, and nothing else of the title's; `other`: with another word in one place.
    fn program(other: Option<(usize, u32)>) -> Program {
        let mut code = vec![0xBF80_0000u32; 0x3048 / 4];
        code.push(0xBF81_0000);
        for e in edits() {
            code[e.at / 4..e.at / 4 + e.has.len()].copy_from_slice(&e.has);
        }
        if let Some((at, word)) = other {
            code[at / 4] = word;
        }
        let code: Vec<u8> = code.into_iter().flat_map(u32::to_le_bytes).collect();
        ir::build(&code, true, 120).unwrap()
    }

    fn text(p: &Program) -> Vec<String> {
        p.blocks.iter().flat_map(|b| &b.insts).map(|i| i.machine.text(p.wave64)).collect()
    }

    #[test]
    fn a_lamp_behind_the_sixteenth_is_lit_and_in_no_list() {
        let (was, now) = (text(&program(None)), text(&all_told(&program(None)).unwrap()));
        let new: Vec<&str> = now.iter().filter(|i| !was.contains(i) && !i.starts_with("image_store")).map(String::as_str).collect();
        assert_eq!(
            new,
            [
                "v_cmp_lt_i32 s[80:81], 16, v38",
                "v_cndmask_b32 v45, v45, 0, s[80:81]",
                "v_cndmask_b32 v46, v46, 1, s[80:81]",
                "v_cndmask_b32 v52, v44, lit(0x000000ff), s[80:81]",
                "v_cndmask_b32 v53, v45, lit(0x000000ff), s[80:81]",
                "v_cndmask_b32 v54, v46, lit(0x000000ff), s[80:81]",
                "v_cndmask_b32 v55, v47, lit(0x000000ff), s[80:81]",
            ]
        );
        // Only what stopped at sixteen is gone; the table is written at the same four tiles, from those.
        let gone: Vec<&String> = was.iter().filter(|i| !now.contains(i) && !i.starts_with("image_store")).collect();
        assert!(gone.len() == 1 && gone[0].starts_with("s_and_b64 s[0:1]"), "{gone:?}");
        let stores = |all: &[String]| all.iter().filter(|i| i.starts_with("image_store")).cloned().collect::<Vec<_>>();
        let told: Vec<String> = stores(&was).iter().map(|i| i.replace("v[44:47]", "v[52:55]")).collect();
        assert!(told.len() == 4 && told.iter().all(|i| i.contains("v[52:55]")), "{told:?}");
        assert_eq!(stores(&now), told);
    }

    #[test]
    fn another_program_stays() {
        // A lamp more counted as two, a word gone, another picture.
        for other in [(0x26cc, 0x4A4C_4C82), (0x2594, 0xBF80_0000), (0x2fb0, 0x0005_2C29)] {
            assert!(all_told(&program(Some(other))).is_err(), "{other:x?}");
        }
    }

    /// The very program, as `2620618869072a85.bin` in the folder `SUSPECT_NATIVE_TEST_STRANDS` names: it takes the rule and is translated with it.
    #[test]
    #[ignore = "wants the title's programs"]
    fn the_program_takes_it() {
        let folder = std::path::PathBuf::from(std::env::var_os("SUSPECT_NATIVE_TEST_STRANDS").unwrap());
        let bytes = std::fs::read(folder.join(format!("{PROGRAM:016x}.bin"))).unwrap();
        let c = Container::parse(&bytes).unwrap();
        let native = crate::emit::translated_program(&c).unwrap();
        let with = all_told(&crate::spill::build(&native).unwrap()).expect("the rule");
        // Nobody else has the registers it takes, from the first of its places on.
        let taken = |r: &ir::Reg| matches!(r, ir::Reg::S(80 | 81) | ir::Reg::V(52..=55));
        for i in with.blocks.iter().flat_map(|b| &b.insts).filter(|i| i.machine.offset > 0x2500 && i.writes.iter().any(|w| taken(&w.0))) {
            assert!(edits().iter().any(|e| e.at == i.machine.offset), "{:#x} {}", i.machine.offset, i.machine.text(true));
        }
        crate::emit::translated(&c, &native, &with).expect("its translation");
    }
}
