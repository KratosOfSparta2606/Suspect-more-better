//! The power cables' shadows by the sun: what goes into their three programs is the instruction
//! that was there with another operation and another number, once in each, and nothing goes into
//! the programs of the cables one sees.
//!
//! The title's code is not here: a rule holds only for code of its length and hash.

use suspect_shader::gfx10;

#[allow(dead_code)]
struct Code {
    len: usize,
    fnv: u64,
    from: usize,
    to: usize,
    words: &'static [u32],
    every_host: bool,
}

const DEFRAG_SCAN: &[u32] = include!("../src/emit/by_hash/defrag_scan.rs");
const EVERY: &[Code] = include!("../src/emit/by_hash/code.rs");
const RADEON: &[Code] = include!("../src/emit/by_hash/code_radeon.rs");

/// Every rule there is for a program.
fn rules(len: usize, fnv: u64) -> Vec<&'static Code> {
    [EVERY, RADEON]
        .into_iter()
        .flatten()
        .filter(|r| (r.len, r.fnv) == (len, fnv))
        .collect()
}

fn text(words: &[u32]) -> Vec<String> {
    const END: u32 = 0xBF81_0000;
    let code: Vec<u8> = words
        .iter()
        .chain([&END])
        .flat_map(|w| w.to_le_bytes())
        .collect();
    gfx10::decode(&code)
        .unwrap()
        .iter()
        .map(|i| i.text(false))
        .collect()
}

#[test]
fn a_cables_shadow_has_a_least_radius_where_it_had_a_greatest() {
    for (len, fnv, from, was, to, of) in [
        (
            1856,
            0xb123_78ff_e9f0_4728,
            0x460,
            0x1E0A_0AFF_u32,
            "v5",
            "v5",
        ),
        (3648, 0x3387_be80_88dd_650d, 0x464, 0x1E1E_08FF, "v15", "v4"),
        (3648, 0x29ee_ed3d_a617_c470, 0x464, 0x1E1E_08FF, "v15", "v4"),
    ] {
        let [rule] = rules(len, fnv)[..] else {
            panic!("{fnv:x}: not one rule")
        };
        assert_eq!(
            (rule.from, rule.to, rule.words.len(), rule.every_host),
            (from, from + 8, 2, true),
            "{fnv:x}"
        );
        assert!(rule.to <= len);
        // The operation alone is another; the registers are the same.
        assert_eq!(rule.words[0] ^ was, 0x3E00_0000, "{fnv:x}");
        assert_eq!(f32::from_bits(rule.words[1]), 0.03);
        assert_eq!(
            text(rule.words),
            [
                format!("v_max_f32 {to}, lit(0x3cf5c28f), {of}"),
                "s_endpgm".to_owned()
            ]
        );
        assert_eq!(
            text(&[was, 0.02f32.to_bits()])[0],
            format!("v_min_f32 {to}, lit(0x3ca3d70a), {of}")
        );
    }
}

#[test]
fn the_cables_one_sees_are_the_titles_own() {
    for fnv in [0x9843_5f7c_a605_b139, 0x3391_05b6_bb65_7ffe] {
        assert!(rules(2240, fnv).is_empty(), "{fnv:x}");
    }
}
