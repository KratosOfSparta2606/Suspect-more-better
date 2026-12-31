//! A reflection takes the light of rays of this frame alone, where that is tried ([`super::TOUCH_REFLECTIONS`]).
//!
//! Eleven programs that resolve or enlarge the reflections ask at one place whether a texel has a ray: its id is not -1. They do not ask whether that
//! ray was sent in this frame: bit 29 of the id is set where the engine left the ray out (`by_hash/code.rs`, on the light of water), and the light
//! that lies there is of an earlier frame: spots that come and go. There the comparison is of that bit alone (`lower`): -1 has it too, so what goes
//! through has a ray, and one of this frame. Where anything is not as expected the program stays as it is, and the log says so.

use super::{Container, by_hash, sites};
use crate::gfx10::{Fields, Operand, Valu};
use crate::ir::Program;

/// The bit of an id whose ray was left out of this frame.
pub(super) const LEFT_OUT: u32 = 1 << 29;

/// The programs, and where each asks.
const PLACES: [(u64, usize); 11] = [
    (0x1069_ceb5_74bc_92ca, 0x03d4), // glass, resolved with a ray for each point
    (0x3499_2f2b_65a7_89a5, 0x0350), // glass, resolved over time
    (0x441c_0b39_40dd_fa2d, 0x03cc), // water, resolved with a ray for each point
    (0x5bd8_c98d_531f_1ffb, 0x1170), // opaque, enlarged
    (0x70b2_05a9_bd63_b9f0, 0x1254), // glass, enlarged
    (0xa1e3_9804_6e06_4c21, 0x0398), // water, enlarged and blurred
    (0xb1ef_93ea_4cf2_4e66, 0x1328), // opaque, enlarged (another form)
    (0xc2e7_9432_ea3a_a5fe, 0x34cc), // opaque, enlarged (another form)
    (0xc6e2_5bcb_f786_246b, 0x369c), // opaque, enlarged (another form)
    (0xcdaa_46da_629c_a631, 0x0268), // water, resolved over time first
    (0xefa0_8e9c_39dd_660b, 0x1394), // water, enlarged
];

/// Whether program `hash` is one of them.
pub fn has_fresh_rays(hash: u64) -> bool {
    PLACES.iter().any(|p| p.0 == hash)
}

/// Where program `c`, built as `p`, is to ask for the bit, if it is one of them and somebody asked for it.
pub(super) fn place(c: &Container, p: &Program) -> Option<usize> {
    if !super::touched(super::TOUCH_REFLECTIONS) {
        return None;
    }
    let hash = by_hash::hash(c);
    let at = PLACES.iter().find(|e| e.0 == hash)?.1;
    match fits(p, at) {
        Ok(()) => Some(at),
        Err(why) => {
            sites::note(
                hash,
                &format!(
                    "its reflections take rays of earlier frames as before, at {at:#x}: {why}"
                ),
            );
            None
        }
    }
}

/// Whether `p` compares a number with -1 at `at`, in every copy of that place.
fn fits(p: &Program, at: usize) -> Result<(), &'static str> {
    let mut found = Err("there is no instruction");
    for inst in p
        .blocks
        .iter()
        .flat_map(|b| &b.insts)
        .filter(|i| i.machine.offset == at)
    {
        if inst.name() != "v_cmpx_ne_u32" {
            return Err("another instruction than v_cmpx_ne_u32");
        }
        let Fields::Valu(Valu {
            src,
            sdwa: None,
            dpp: None,
            ..
        }) = &inst.fields
        else {
            return Err("a part of a number is compared");
        };
        let (&[
            Operand::Const(193) | Operand::Literal(u32::MAX),
            Operand::Vector { .. },
        ]
        | &[
            Operand::Vector { .. },
            Operand::Const(193) | Operand::Literal(u32::MAX),
        ]) = src.as_slice()
        else {
            return Err("it is not compared with -1");
        };
        found = Ok(());
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir;

    const NE_NO_RAY_V1: u32 = 0x7DAA_02C1; // v_cmpx_ne_u32 -1, v1

    /// Whether the rule takes a program of these words, at `at`.
    fn of(words: &[u32], at: usize) -> Result<(), &'static str> {
        let code: Vec<u8> = words
            .iter()
            .chain(&[0xBF81_0000])
            .flat_map(|w| w.to_le_bytes())
            .collect();
        fits(&ir::build(&code, false, 8).unwrap(), at)
    }

    #[test]
    fn only_an_id_compared_with_no_ray_is_taken() {
        // image_load v1, [v2,v3], s[16:23]: the id as it lies in its texture.
        let load = [0xF000_110A, 0x0004_0102, 3];
        let with = |last| of(&[&load[..], &[last]].concat(), 12);
        assert_eq!(with(NE_NO_RAY_V1), Ok(()));
        // The place before it, one behind the program, one inside an instruction.
        for at in [0, 0x40, 14] {
            assert!(
                of(&[&load[..], &[NE_NO_RAY_V1]].concat(), at).is_err(),
                "{at:#x}"
            );
        }
        // v_cmpx_ne_u32 0, v1; v_cmpx_eq_u32 -1, v1; v_cmp_ne_u32 vcc, -1, v1; v_cmpx_ne_u32 1, v1; v_cmpx_ne_u32 v2, v1
        for other in [
            0x7DAA_0280,
            0x7DA4_02C1,
            0x7D8A_02C1,
            0x7DAA_0281,
            0x7DAA_0302,
        ] {
            assert!(with(other).is_err(), "{other:#x}");
        }
    }

    #[test]
    fn eleven_programs_have_the_rule() {
        assert!(
            PLACES.is_sorted_by(|a, b| a.0 < b.0)
                && PLACES.iter().all(|p| p.1 % 4 == 0 && has_fresh_rays(p.0))
        );
        assert!(!has_fresh_rays(0x9a33_a94e_2820_9a2f));
    }
}
