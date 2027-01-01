//! The picture as the library gets it while the engine's reflection filters are off: without values no light has, and with a mask of the points whose
//! earlier frames it should not trust (`shaders/rr_light.hlsl`) — both single-ray sparks and coherent moving-shadow disocclusions on static ground.
//! From larp-more-better v0.8.1 and VODKA, whose raw reflections are by Beer (GPL-3.0-or-later).
use windows::core::Interface;

use super::*;

const PROGRAM: &[u8] = include_bytes!("../../../shaders/rr_light.dxil");
pub(super) const FORMATS: [DXGI_FORMAT; 2] = [DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R8_UNORM];
const WORDS: usize = 7;
const HAS_MOTION: u32 = 1;
const VALID_HIST: u32 = 2;
const INVERTED: u32 = 4;
const GAP: Duration = Duration::from_millis(250);

/// Optional depth + motion-vector context so moving shadows on static surfaces (`MV = 0`) mark `DLSS.Input.Bias.Current.Color.Mask`.
pub(super) struct Motion<'a> {
    pub(super) depth: Seen<'a>,
    pub(super) vectors: Seen<'a>,
    pub(super) scale: [f32; 2],
    pub(super) inverted: bool,
    pub(super) reset: bool,
    pub(super) exposure: f32,
}

struct Buffers {
    size: [u32; 2],
    out: [ID3D12Resource; 2],
    history: [ID3D12Resource; 2],
    now: usize,
    used: Option<Instant>,
}

#[derive(Default)]
struct Kept {
    pass: Option<Pass>,
    made: Option<Buffers>,
    /// Those that lists on their way may still use.
    left: Vec<(Instant, [ID3D12Resource; 4])>,
}

// SAFETY: D3D12's objects are free-threaded.
unsafe impl Send for Kept {}

static KEPT: Mutex<Option<Kept>> = Mutex::new(None);

/// Records what makes the two of the engine's picture, and of its mask if it has one, all of which are at home, before and after.
pub(super) fn record(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList7,
    color: Seen,
    mask: Option<Seen>,
    motion: Option<Motion>,
    size: [u32; 2],
) -> Result<[ID3D12Resource; 2], String> {
    let mut kept = held(&KEPT);
    let kept = kept.get_or_insert_default();
    kept.left.retain(|(since, _)| since.elapsed() < Duration::from_secs(5));
    if kept.made.as_ref().is_some_and(|m| m.size != size)
        && let Some(old) = kept.made.take()
    {
        let [o0, o1] = old.out;
        let [h0, h1] = old.history;
        kept.left.push((Instant::now(), [o0, o1, h0, h1]));
    }
    if kept.made.is_none() {
        let [picture, trust] = FORMATS.map(|f| texture(device, size, f));
        let history = [texture(device, size, DXGI_FORMAT_R32_UINT)?, texture(device, size, DXGI_FORMAT_R32_UINT)?];
        history.iter().for_each(|h| turn(list, h, Is::Home, Is::Written));
        kept.made = Some(Buffers { size, out: [picture?, trust?], history, now: 0, used: None });
    }
    if kept.pass.is_none() {
        kept.pass = Some(Pass::new(device, PROGRAM, WORDS as u32, 4, 4)?);
    }
    let (Some(pass), Some(made)) = (&mut kept.pass, &mut kept.made) else { return Err("no picture for it".into()) };
    clock::part("the picture without sparks");

    let (marks, scale, inv_exp, depth_seen, vec_seen) = match motion {
        Some(m) => {
            let prev_used = made.used.replace(Instant::now());
            let valid = !m.reset && prev_used.is_some_and(|u| u.elapsed() <= GAP);
            let flags = HAS_MOTION | if valid { VALID_HIST } else { 0 } | if m.inverted { INVERTED } else { 0 };
            let scale = m.scale.map(|s| if s == 0.0 { 1.0 } else { s });
            let exp = if m.exposure.is_finite() && m.exposure > 0.0 { m.exposure } else { 1.0 };
            (flags, scale, 1.0 / exp, Some(m.depth), Some(m.vectors))
        }
        None => {
            made.used = None;
            (0, [1.0, 1.0], 1.0, None, None)
        }
    };

    let words: [u32; WORDS] = [
        size[0],
        size[1],
        u32::from(mask.is_some()),
        marks,
        scale[0].to_bits(),
        scale[1].to_bits(),
        inv_exp.to_bits(),
    ];

    let reads = [Some(color), mask, depth_seen, vec_seen];
    let mut unique_reads: Vec<&ID3D12Resource> = reads.iter().flatten().map(|t| t.0).collect();
    unique_reads.sort_by_key(|r| r.as_raw() as usize);
    unique_reads.dedup_by_key(|r| r.as_raw() as usize);
    unique_reads.iter().for_each(|r| turn(list, r, Is::Home, Is::Read));

    made.out.iter().for_each(|t| turn(list, t, Is::Home, Is::Written));
    made.history.iter().for_each(|h| turn(list, h, Is::Written, Is::Written));
    let [before, after] = [made.now, 1 - made.now].map(|n| (&made.history[n], DXGI_FORMAT_R32_UINT));
    let writes = [(&made.out[0], FORMATS[0]), (&made.out[1], FORMATS[1]), before, after];

    pass.run(device, list, &words, &reads, &writes, size.map(|s| s.div_ceil(8)));

    made.out.iter().for_each(|t| turn(list, t, Is::Written, Is::Home));
    unique_reads.iter().for_each(|r| turn(list, r, Is::Read, Is::Home));
    if marks & HAS_MOTION != 0 {
        made.now = 1 - made.now;
    }
    Ok(made.out.clone())
}
