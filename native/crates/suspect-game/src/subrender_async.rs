// SPDX-License-Identifier: GPL-3.0-or-later
// Ported from Xiaohu Native (larpxiaohu/xiaohu-launcher, GPL-3.0-or-later).
//! What keeps the title's own asynchronous compute on with more recording threads than it was built with (`subrender`), for one exact
//! executable. The mechanism is in the engine's `threads_async.rs`.

use crate::subrender::Site;

/// A static array of the title's by a context's index or by a compute
/// context's id: `built` elements in the build, reached only from the
/// address of its first (`lea`), from `sites` instructions.
#[derive(Debug, Clone, Copy)]
pub struct ByContext {
    pub rva: usize,
    pub stride: usize,
    pub sites: u32,
}

/// The places async compute needs changed to stay on with more recording
/// threads than five (`SMB_SECOND_QUEUE`). Every recording
/// context (the render thread's, each thread's graphics one and, with async
/// compute, each thread's compute one) takes an index of twelve from a
/// 16-bit mask, kept at `ctx+0x12190`, and a compute context also takes an
/// id of six (5 to 10) from a byte mask, kept as the first byte of its
/// queue part at `ctx+0x12300`. Five threads use eleven indices of twelve;
/// eight need seventeen. An empty mask gives index -1, which every table
/// indexed by it then takes. What the layer changes:
///
/// - the arrays by index (`by_index`) and by compute id (`by_compute`) are
///   moved where they have room for eighteen indices and fourteen ids;
/// - the takers and givers of both are the layer's (eighteen indices, nine
///   ids 5 to 13): the index's by a detour each, the compute id's by a port
///   of the maker of compute contexts and a stub on the give in their
///   destructor;
/// - a texture's state record (`*(tracks)[id - 1]`) keeps an epoch per
///   index at +0x50 (twelve) and a body of `{state, epoch}` per index and
///   subresource behind a 0x84-byte head
///   (`head + index * count * 8 + sub * 8`, twelve rows), then a 16-byte
///   trailer: the body gets eighteen
///   rows (`count * 144`), the trailer moves behind them, and the epochs of
///   indices 12 to 17 follow it;
/// - the two tests that tell a compute id (5 to 10) by a fence's top byte
///   take 5 to 13;
/// - the async queue's rows (one per compute id, from `first`) are made
///   nine.
#[derive(Debug, Clone, Copy)]
pub struct AsyncSlots {
    /// Arrays by context index, twelve elements each in the build.
    pub by_index: &'static [ByContext],
    /// The array by compute id (element 0 is id 0; the build sets its
    /// eleven to -1 one by one).
    pub by_compute: ByContext,
    /// `take_index(ctx)`: the lowest free index into `ctx + index_at`
    /// (-1 when none). Its entry, then other places of it checked.
    pub index_take: Site,
    /// `give_index(ctx)`: the index's bit back, `ctx + index_at` set to
    /// 0x80808080.
    pub index_give: Site,
    pub index_at: usize,
    /// `make_compute(owner) -> context`: its entry; `compute_alloc(size,
    /// align)`, `compute_construct(context, *(owner + 8))`,
    /// `compute_init(context + id_at, id) -> byte`; a failed init destroys
    /// the context by its first virtual function (`(context, 1)`).
    pub compute_make: Site,
    pub compute_alloc: usize,
    pub compute_construct: usize,
    pub compute_init: usize,
    pub compute_size: usize,
    pub compute_align: usize,
    pub compute_id_at: usize,
    /// In the compute context's destructor: `add al, -5; shlx eax, edx,
    /// eax; lock or [ids], al` with the id in al; rcx and rsi are read
    /// after it.
    pub compute_give: Site,
    /// Other bytes of these functions the layer's versions rely on: the
    /// field offsets, sizes, calls and the destroy.
    pub checks: &'static [Site],
    /// The record's size: two runs of whole instructions that compute it
    /// into rbx from the subresource count (edi), the first replaced by a
    /// call, the second jumped over.
    pub record_size: [Site; 2],
    /// The record's first fill (`lea rdx, [r8 + r8*2]`, `shl edx, 5`: the
    /// body's bytes from the count).
    pub record_fill: [Site; 2],
    /// `lea reg, [reg + reg*2]; shl reg32, 5`: the trailer's offset from the
    /// count, five times.
    pub record_trailer: [Site; 5],
    /// The epoch by index, in this order: `mov ebx, [r13 + rbp*4 + 0x50]`,
    /// `mov [r13 + rbp*4 + 0x50], esi` (`gctx_record_first_use`), `mov r13d,
    /// [r14 + r15*4 + 0x50]`, `mov [r14 + r15*4 + 0x50], ebp`
    /// (`gctx_worker_xrec_get_or_alloc`).
    pub record_epochs: [Site; 4],
    /// `lea ecx, [rax - 11]; cmp ecx, -7` before `ja` to the async queue.
    pub compute_ranges: [Site; 2],
    /// The async queue: its rows' pointer, first id (a byte) and count (a
    /// dword); a row's size; `xmem_new16(size)` and `xmem_free(address)`,
    /// which frees the rows in its destructor.
    pub queue_rows_at: usize,
    pub queue_first_at: usize,
    pub queue_count_at: usize,
    pub queue_row: usize,
    pub queue_allocate: usize,
    pub queue_free: usize,
}

impl AsyncSlots {
    /// Context indices in the build, and with the layer.
    pub const INDICES_BUILT: usize = 12;
    pub const INDICES: usize = 18;
    /// The first compute id, the ids in the build and with the layer.
    pub const COMPUTE_FIRST: usize = 5;
    pub const COMPUTE_BUILT: usize = 6;
    pub const COMPUTE: usize = 9;
    /// The record's head, its trailer and where its epochs are.
    pub const RECORD_HEAD: usize = 0x84;
    pub const RECORD_TRAILER: usize = 16;
    pub const RECORD_EPOCHS: usize = 0x50;

    /// A record's bytes with eighteen rows of `count` subresources: the
    /// head, the body, the trailer (always: the build's own size formula
    /// rounds an odd count's body wrongly at 144 bytes a subresource) and
    /// the epochs of indices 12 to 17.
    pub const fn record_size(count: usize) -> usize {
        Self::RECORD_HEAD + count * Self::INDICES * 8 + Self::RECORD_TRAILER + (Self::INDICES - Self::INDICES_BUILT) * 4
    }

    /// Where index `index`'s epoch lies in a record of `count`
    /// subresources (from its start).
    pub const fn epoch_at(count: usize, index: usize) -> usize {
        if index < Self::INDICES_BUILT {
            Self::RECORD_EPOCHS + index * 4
        } else {
            Self::RECORD_HEAD + count * Self::INDICES * 8 + Self::RECORD_TRAILER + (index - Self::INDICES_BUILT) * 4
        }
    }

    /// Every place with the bytes it is checked for, named.
    pub fn sites(&self) -> Vec<(String, &Site)> {
        let mut all: Vec<(String, &Site)> = vec![
            ("index_take".into(), &self.index_take),
            ("index_give".into(), &self.index_give),
            ("compute_make".into(), &self.compute_make),
            ("compute_give".into(), &self.compute_give),
        ];
        let groups: [(&str, &[Site]); 6] = [
            ("checks", self.checks),
            ("record_size", &self.record_size),
            ("record_fill", &self.record_fill),
            ("record_trailer", &self.record_trailer),
            ("record_epochs", &self.record_epochs),
            ("compute_ranges", &self.compute_ranges),
        ];
        for (name, sites) in groups {
            all.extend(sites.iter().enumerate().map(|(i, s)| (format!("{name}[{i}]"), s)));
        }
        all
    }

    /// The names of the places whose bytes `read(rva, len)` does not give
    /// as the table has them (`None`: not readable). Reads, writes nothing.
    pub fn mismatched(&self, read: impl Fn(usize, usize) -> Option<Vec<u8>>) -> Vec<String> {
        self.sites().into_iter().filter(|(_, s)| read(s.rva, s.old.len()).as_deref() != Some(s.old)).map(|(name, _)| name).collect()
    }
}

/// The places of the build with this hash.
pub fn async_slots(blake3_hex: &str) -> Option<&'static AsyncSlots> {
    (blake3_hex == "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93").then_some(&ASYNC_SLOTS)
}

/// From a study of the build (2026-12-07): its census of the uses of
/// `ctx+0x12190` and `ctx+0x12300`, of the arrays they index, and of the
/// `count * 96` that size a state record.
const ASYNC_SLOTS: AsyncSlots = AsyncSlots {
    by_index: &[
        ByContext { rva: 0x9AB_3B80, stride: 4, sites: 92 },
        ByContext { rva: 0x9AB_3BB0, stride: 4, sites: 81 },
        ByContext { rva: 0x9AB_3BE0, stride: 4, sites: 80 },
        ByContext { rva: 0x9AB_3C10, stride: 8, sites: 78 },
        ByContext { rva: 0x91A_C980, stride: 8, sites: 8 },
        ByContext { rva: 0x75E_8F34, stride: 4, sites: 5 },
        ByContext { rva: 0x75E_8F80, stride: 0x80, sites: 5 },
        // Ends where `slot_mask_records` begins.
        ByContext { rva: 0x75E_9580, stride: 0x1E0, sites: 5 },
        ByContext { rva: 0x918_8C70, stride: 8, sites: 3 },
        ByContext { rva: 0x75E_7EC0, stride: 8, sites: 2 },
        ByContext { rva: 0x75E_7F20, stride: 8, sites: 2 },
        ByContext { rva: 0x766_3CF0, stride: 0x288, sites: 2 },
    ],
    // Eleven stores of -1 at the async queue's making, two readers.
    by_compute: ByContext { rva: 0x75D_F050, stride: 8, sites: 13 },
    // `mov dx, [mask]`.
    index_take: Site { rva: 0x5EB_21B0, old: &[0x66, 0x8B, 0x15, 0x01, 0x5D, 0x73, 0x01] },
    // `mov al, [rcx + 0x12190]`.
    index_give: Site { rva: 0x247_51C0, old: &[0x8A, 0x81, 0x90, 0x21, 0x01, 0x00] },
    index_at: 0x1_2190,
    // push rsi; push rdi; push rbx; sub rsp, 0x20
    compute_make: Site { rva: 0x1C2_B790, old: &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20] },
    compute_alloc: 0x586_1BA0,
    compute_construct: 0x58B_B1E0,
    compute_init: 0x1F7_5F60,
    compute_size: 0x4_7180,
    compute_align: 0x80,
    compute_id_at: 0x1_2300,
    compute_give: Site { rva: 0x247_53C4, old: &[0x04, 0xFB, 0xC4, 0xE2, 0x79, 0xF7, 0xC2, 0xF0, 0x08, 0x05, 0x43, 0x28, 0x17, 0x05] },
    checks: &[
        // take_index: `mov [rcx + 0x12190], edx; ret`.
        Site { rva: 0x5EB_21E4, old: &[0x89, 0x91, 0x90, 0x21, 0x01, 0x00, 0xC3] },
        // give_index: `mov dword [rcx + 0x12190], 0x80808080; ret`.
        Site { rva: 0x247_51D8, old: &[0xC7, 0x81, 0x90, 0x21, 0x01, 0x00, 0x80, 0x80, 0x80, 0x80, 0xC3] },
        // make_compute: `mov ecx, 0x47180; mov edx, 0x80; call compute_alloc`.
        Site { rva: 0x1C2_B79A, old: &[0xB9, 0x80, 0x71, 0x04, 0x00, 0xBA, 0x80, 0x00, 0x00, 0x00, 0xE8, 0xF7, 0x63, 0xC3, 0x03] },
        // `lea rcx, [rsi + 0x12300]`, then (after the id) `call compute_init`.
        Site { rva: 0x1C2_B7DC, old: &[0x48, 0x8D, 0x8E, 0x00, 0x23, 0x01, 0x00] },
        Site { rva: 0x1C2_B7EF, old: &[0xE8, 0x6C, 0xA7, 0x34, 0x00] },
        // The destroy: `mov rax, [rsi]; mov rcx, rsi; mov edx, 1; call [rax]`.
        Site { rva: 0x1C2_B804, old: &[0x48, 0x8B, 0x06, 0x48, 0x89, 0xF1, 0xBA, 0x01, 0x00, 0x00, 0x00, 0xFF, 0x10] },
        // `mov rdx, [rdi + 8]; mov rcx, rsi; call compute_construct`.
        Site { rva: 0x1C2_B81B, old: &[0x48, 0x8B, 0x57, 0x08, 0x48, 0x89, 0xF1, 0xE8, 0xB9, 0xF9, 0xC8, 0x03] },
        // The destructor's `mov al, [rsi + 0x12300]` before the give.
        Site { rva: 0x247_53BE, old: &[0x8A, 0x86, 0x00, 0x23, 0x01, 0x00] },
        // The record's allocation: `mov ecx, 8` (its alignment) before the
        // size, and the count's store from di after it.
        Site { rva: 0x48_D831, old: &[0xB9, 0x08, 0x00, 0x00, 0x00] },
        Site { rva: 0x48_D86E, old: &[0x48, 0x89, 0xDA] },
        Site { rva: 0x48_D886, old: &[0x66, 0x41, 0x89, 0xBF, 0x80, 0x00, 0x00, 0x00] },
        // The async queue's constructor: `mov ecx, 0xC60` (six rows), then
        // `mov [rsi + 0x18], rax; mov byte [rsi + 0x20], 5; mov dword
        // [rsi + 0x24], 6`.
        Site { rva: 0x247_A6E1, old: &[0xB9, 0x60, 0x0C, 0x00, 0x00] },
        Site { rva: 0x247_AA4F, old: &[0x48, 0x89, 0x46, 0x18, 0xC6, 0x46, 0x20, 0x05, 0xC7, 0x46, 0x24, 0x06, 0x00, 0x00, 0x00] },
        // Its destructor frees the rows: `mov rcx, [rsi + 0x18]; test rcx,
        // rcx; je; call queue_free`.
        Site { rva: 0x248_BE73, old: &[0x48, 0x8B, 0x4E, 0x18, 0x48, 0x85, 0xC9, 0x74, 0x05, 0xE8, 0xAF, 0x02, 0x91, 0x02] },
        // queue_allocate: `mov edx, 0x10; jmp`; queue_free: `jmp`.
        Site { rva: 0x4F9_7130, old: &[0xBA, 0x10, 0x00, 0x00, 0x00] },
        Site { rva: 0x4D9_C130, old: &[0xE9, 0x1B, 0x00, 0x00, 0x00] },
    ],
    record_size: [
        // lea eax, [rdi*4]; lea eax, [rax + rax*2]; lea rdx, [rax*8 + 0x84]
        Site { rva: 0x48_D845, old: &[0x8D, 0x04, 0xBD, 0x00, 0x00, 0x00, 0x00, 0x8D, 0x04, 0x40, 0x48, 0x8D, 0x14, 0xC5, 0x84, 0x00, 0x00, 0x00] },
        // lea rax, [rax*8 + 0x87]; and rbx, rax; or rbx, 0x10;
        // test sil, 0x60; cmove rbx, rdx
        Site {
            rva: 0x48_D857,
            old: &[0x48, 0x8D, 0x04, 0xC5, 0x87, 0x00, 0x00, 0x00, 0x48, 0x21, 0xC3, 0x48, 0x83, 0xCB, 0x10, 0x40, 0xF6, 0xC6, 0x60, 0x48, 0x0F, 0x44, 0xDA],
        },
    ],
    record_fill: [Site { rva: 0x48_D9B4, old: &[0x4B, 0x8D, 0x14, 0x40] }, Site { rva: 0x48_D9BB, old: &[0xC1, 0xE2, 0x05] }],
    record_trailer: [
        Site { rva: 0x16_4EA3, old: &[0x48, 0x8D, 0x14, 0x52, 0xC1, 0xE2, 0x05] },
        Site { rva: 0x193_E0A5, old: &[0x48, 0x8D, 0x0C, 0x49, 0xC1, 0xE1, 0x05] },
        Site { rva: 0x193_E0DA, old: &[0x48, 0x8D, 0x0C, 0x49, 0xC1, 0xE1, 0x05] },
        Site { rva: 0x50A_62BA, old: &[0x48, 0x8D, 0x0C, 0x49, 0xC1, 0xE1, 0x05] },
        Site { rva: 0x50A_6468, old: &[0x48, 0x8D, 0x0C, 0x49, 0xC1, 0xE1, 0x05] },
    ],
    record_epochs: [
        Site { rva: 0x4DB_D748, old: &[0x41, 0x8B, 0x5C, 0xAD, 0x50] },
        Site { rva: 0x4DB_D7F2, old: &[0x41, 0x89, 0x74, 0xAD, 0x50] },
        Site { rva: 0x4DB_E4EA, old: &[0x47, 0x8B, 0x6C, 0xBE, 0x50] },
        Site { rva: 0x4DB_E584, old: &[0x43, 0x89, 0x6C, 0xBE, 0x50] },
    ],
    compute_ranges: [
        Site { rva: 0x4DA_D00A, old: &[0x8D, 0x48, 0xF5, 0x83, 0xF9, 0xF9] },
        Site { rva: 0x4FB_0A5D, old: &[0x8D, 0x48, 0xF5, 0x83, 0xF9, 0xF9] },
    ],
    queue_rows_at: 0x18,
    queue_first_at: 0x20,
    queue_count_at: 0x24,
    queue_row: 0x210,
    queue_allocate: 0x4F9_7130,
    queue_free: 0x4D9_C130,
};

#[cfg(test)]
mod tests {
    use super::{ASYNC_SLOTS, AsyncSlots};

    /// The size the layer gives a record and where it keeps an index's
    /// epoch: eighteen rows of eight bytes per subresource, the trailer
    /// always, the six added epochs behind it; odd counts as even ones.
    #[test]
    fn a_record_has_eighteen_rows_and_six_more_epochs() {
        for count in [0usize, 1, 2, 3, 7, 12, 453] {
            let size = AsyncSlots::record_size(count);
            assert_eq!(size, 0x84 + count * 144 + 16 + 24);
            // The build's epochs where the build has them.
            for index in 0..12 {
                assert_eq!(AsyncSlots::epoch_at(count, index), 0x50 + index * 4);
            }
            // The added ones behind the trailer, the last ending the record.
            assert_eq!(AsyncSlots::epoch_at(count, 12), 0x84 + count * 144 + 16);
            assert_eq!(AsyncSlots::epoch_at(count, 17) + 4, size);
            // Clear of the body (row 17's last subresource) and the trailer.
            assert!(AsyncSlots::epoch_at(count, 12) >= 0x84 + count * 144 + 16);
        }
        // The title keeps the size in 16 bits: 453 subresources fit.
        assert!(AsyncSlots::record_size(453) <= u16::MAX as usize);
        assert!(AsyncSlots::record_size(454) > u16::MAX as usize);
    }

    /// Each relative call the table checks names the function the table
    /// says it does, and no two places overlap.
    #[test]
    fn the_async_places_hang_together() {
        let s = &ASYNC_SLOTS;
        let target = |rva: usize, bytes: &[u8]| {
            assert_eq!(bytes[0], 0xE8);
            (rva + 5).wrapping_add_signed(i32::from_le_bytes(bytes[1..5].try_into().unwrap()) as isize)
        };
        let check = |rva: usize| s.checks.iter().find(|c| c.rva == rva).unwrap();
        assert_eq!(target(0x1C2_B7A4, &check(0x1C2_B79A).old[10..]), s.compute_alloc);
        assert_eq!(target(0x1C2_B7EF, check(0x1C2_B7EF).old), s.compute_init);
        assert_eq!(target(0x1C2_B822, &check(0x1C2_B81B).old[7..]), s.compute_construct);
        assert_eq!(target(0x248_BE7C, &check(0x248_BE73).old[9..]), s.queue_free);
        assert_eq!(check(0x1C2_B79A).old[1..5], (s.compute_size as u32).to_le_bytes());
        // The record's size: one run of instructions, the two parts back
        // to back, then `mov rdx, rbx`.
        assert_eq!(s.record_size[0].rva + s.record_size[0].old.len(), s.record_size[1].rva);
        assert_eq!(s.record_size[1].rva + s.record_size[1].old.len(), 0x48_D86E);
        assert!((5..=19).contains(&s.record_size[0].old.len()));
        assert_eq!(s.compute_give.old.len(), 14);
        let mut places: Vec<(usize, usize)> = s.sites().iter().map(|(_, site)| (site.rva, site.old.len())).collect();
        places.sort_unstable();
        for pair in places.windows(2) {
            assert!(pair[0].0 + pair[0].1 <= pair[1].0, "{:#x} overlaps {:#x}", pair[0].0, pair[1].0);
        }
    }

    /// A synthetic image with every place's bytes matches; one byte changed
    /// or a place out of the image is named.
    #[test]
    fn a_changed_async_place_is_named() {
        let s = &ASYNC_SLOTS;
        let end = s.sites().iter().map(|(_, site)| site.rva + site.old.len()).max().unwrap();
        let mut image = vec![0u8; end];
        for (_, site) in s.sites() {
            image[site.rva..site.rva + site.old.len()].copy_from_slice(site.old);
        }
        let read = |image: &[u8], rva: usize, len: usize| image.get(rva..rva + len).map(<[u8]>::to_vec);
        assert!(s.mismatched(|rva, len| read(&image, rva, len)).is_empty());
        image[s.record_epochs[2].rva + 4] ^= 1;
        assert_eq!(s.mismatched(|rva, len| read(&image, rva, len)), vec!["record_epochs[2]".to_owned()]);
        image.truncate(s.compute_ranges[1].rva + 2);
        assert!(s.mismatched(|rva, len| read(&image, rva, len)).contains(&"compute_ranges[1]".to_owned()));
    }
}
