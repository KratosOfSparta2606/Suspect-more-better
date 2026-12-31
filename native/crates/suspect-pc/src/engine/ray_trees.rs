//! Trees in reflections and windows look like trees farther away.
//!
//! What was wrong: the rays have trees of their own, and from a certain distance on such a tree is only two flat pictures. A ray cannot see through the
//! gaps between the leaves of a picture, it hits whole squares of it; a clear reflection shows a heap of blocks.
//!
//! What this does: that distance is one for the kind of tree, multiplied by the tree's scale, but never by less than 1. We raise this 1 to the number
//! that is asked for. So trees up to that scale all get the same distance, and one that is larger already keeps what it had.
//!
//! Why it does no harm: one instruction reads our number in place of the engine's 1, which stays for all others that read it. It changes what rays see:
//! reflections, windows and, where they are on, traced shadows. The meshes the camera draws are the same as before. It costs memory and time, as more
//! meshes are built for the rays; whether what moves still finds room is in the log ([`super::corner_room`]).
//!
//! `SUSPECT_NATIVE_RAYS_TREES`: the number, at most [`MOST`]. Unset or 1: off.
//!
//! The places and the numbers are from Tequila (see NOTICE.md).
use crate::engine::{
    finer,
    title_code::{self, Site},
};

const SWITCH: &str = "SUSPECT_NATIVE_RAYS_TREES";
/// Twice the number is four times the ground on which trees have meshes: past this it is all cost.
const MOST: f32 = 8.0;

/// `vmovss xmm2, [ONE]`: the lower end for the scale.
const LOADS: [u8; 8] = [0xC5, 0xFA, 0x10, 0x15, 0x17, 0x25, 0xD6, 0x02];
const LEAST: Site = Site {
    at: 0x326_49B9,
    bytes: &LOADS,
};
/// A 1 that code all over the game reads, so it is not to be written to.
const ONE: usize = 0x5FC_6ED8;
const _: () = assert!(LEAST.at + 8 + 0x2D6_2517 == ONE);
const SITES: [&Site; 3] = [
    &LEAST,
    // What follows: the maximum with the scale, the product with the kind's distance, and the load of the next limit.
    &Site {
        at: 0x326_49C1,
        bytes: &[
            0xC5, 0xF8, 0x28, 0xC3, 0xC5, 0xEA, 0x5F, 0xD3, 0xC5, 0xF2, 0x59, 0xCA, 0xC5, 0xFA,
            0x10, 0x96,
        ],
    },
    &Site {
        at: ONE,
        bytes: &1f32.to_le_bytes(),
    },
];

/// What the switch says: a number above 1, nothing to do, or something that is no such number.
fn asked(value: Option<&str>) -> Result<Option<f32>, String> {
    let value = value.unwrap_or("").trim().to_ascii_lowercase();
    match value.as_str() {
        "" | "0" | "off" | "false" | "no" => Ok(None),
        number => match number.parse::<f32>() {
            Ok(1.0) => Ok(None),
            Ok(n) if n.is_finite() && n > 1.0 => Ok(Some(n.min(MOST))),
            _ => Err(value),
        },
    }
}

/// # Safety
/// `base` is the mapped program of the build, of which nothing runs yet.
unsafe fn place(base: usize, least: f32) -> Result<(), String> {
    // SAFETY: by contract; the instruction still loads one float.
    unsafe {
        title_code::compare(base, &SITES)?;
        finer::read_ours(base + LEAST.at, &LOADS, least).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Call before the game runs.
pub(super) fn install(base: usize) {
    match asked(std::env::var(SWITCH).ok().as_deref()) {
        Ok(None) => {}
        Ok(Some(least)) => title_code::guard(
            SWITCH,
            &format!("trees keep their meshes at least {least} times as far away in what rays see"),
            "they are flat cards there from some tens of metres on",
            // SAFETY: the mapped program of the build, before any thread of the game runs.
            || unsafe { place(base, least) },
        ),
        Err(value) => tracing::warn!(
            "the engine: {SWITCH}={value} is no number from 1 to {MOST}: trees in what rays see are as the game has them"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::title_code::image::Image;

    #[test]
    fn only_a_number_above_one_changes_anything() {
        for value in [
            None,
            Some(""),
            Some("1"),
            Some("1.0"),
            Some("0"),
            Some(" OFF "),
        ] {
            assert_eq!(asked(value), Ok(None), "{value:?}");
        }
        for (value, least) in [("2", 2.0), (" 2.5 ", 2.5), ("4", 4.0), ("100", MOST)] {
            assert_eq!(asked(Some(value)), Ok(Some(least)), "{value}");
        }
        for value in ["far", "NaN", "inf", "-2", "0.5"] {
            assert!(asked(Some(value)).is_err(), "{value}");
        }
    }

    /// Runs the changed instructions for a kind with 40 metres and trees of three scales.
    #[test]
    fn a_tree_keeps_its_mesh_as_much_farther() {
        let image = Image::new(&SITES);
        // SAFETY: the test's own image.
        unsafe { place(image.base, 2.5) }.unwrap();
        assert_eq!(
            image.read(LEAST.at, 4),
            LOADS[..4],
            "only the address changes"
        );
        assert_eq!(image.read(ONE, 4), 1f32.to_le_bytes(), "the engine's 1");
        // vmovaps xmm0, xmm1; ret: the product comes back. (It is made from the second and the fourth argument.)
        image.write(0x326_49CD, &[0xC5, 0xF8, 0x28, 0xC1, 0xC3]);
        // SAFETY: the image has this code, and it only touches registers a function may.
        let far = |distance: f32, scale: f32| unsafe {
            std::mem::transmute::<usize, extern "system" fn(f32, f32, f32, f32) -> f32>(
                image.base + LEAST.at,
            )(0.0, distance, 0.0, scale)
        };
        assert_eq!(
            [far(40.0, 1.0), far(40.0, 1.5), far(40.0, 3.0)],
            [100.0, 100.0, 120.0]
        );
    }

    #[test]
    fn other_code_is_left_as_it_is() {
        // SAFETY: as `place`.
        Image::new(&SITES).refuses_other_code(&SITES, |base| unsafe { place(base, 4.0) });
    }
}
