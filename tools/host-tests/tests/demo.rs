//! Demo format core: header/checksum, event-RLE input codec, audio table,
//! block budget, visited bitset and packed-edit pruning.

#![feature(optimize_attribute)]
#![allow(dead_code)]

#[path = "../../../game/src/demo.rs"]
mod demo;
#[path = "../../../game/src/edits.rs"]
mod edits;

use demo::*;
use edits::{Edits, CARD_MAX};

#[test]
fn neutral_encoder_is_empty_and_decodes_as_held_neutral() {
    let mut out = [0u8; 32];
    let mut enc = Encoder::new();
    for _ in 0..30 {
        assert!(enc.push(&mut out, FrameState::NEUTRAL));
    }
    assert_eq!(enc.len, 0);
    assert!(validate_stream(&out[..0], 30, 30));
    let mut dec = Decoder::new(30, 30);
    let mut n = 0;
    while let DecodeStep::Frame(st) = dec.next_frame(&out[..0]) {
        assert_eq!(st, FrameState::NEUTRAL);
        n += 1;
    }
    assert_eq!(n, 30);
}

#[test]
fn encode_decode_held_changed_and_tail_frames() {
    let states = [
        FrameState::NEUTRAL,
        FrameState::from_raw(0, 0x80, 0x80, 0x80, 0x80, 2),
        FrameState::from_raw(0x0100, 0x20, 0x80, 0x84, 0x80, 2),
        FrameState::from_raw(0x0100, 0x20, 0x80, 0x84, 0x80, 2),
        FrameState::from_raw(0x8100, 0xFC, 0x84, 0x80, 0xFC, 3),
        FrameState::from_raw(0, 0x80, 0x80, 0x80, 0x80, 1),
    ];
    let mut out = [0u8; 128];
    let mut enc = Encoder::new();
    let mut ticks = 0u32;
    for s in states {
        assert!(enc.push(&mut out, s));
        ticks += s.sim_n as u32;
    }
    let stream = &out[..enc.len];
    assert!(validate_stream(stream, states.len() as u32, ticks));
    let mut dec = Decoder::new(states.len() as u32, ticks);
    for expected in states {
        match dec.next_frame(stream) {
            DecodeStep::Frame(s) => assert_eq!(s, expected),
            other => panic!("expected frame, got {other:?}"),
        }
    }
    assert_eq!(dec.next_frame(stream), DecodeStep::End);
}

#[test]
fn encoder_rejects_without_partial_write_when_full() {
    let mut out = [0u8; 3];
    let mut enc = Encoder::new();
    let changed = FrameState::from_raw(0xFFFF, 0, 0, 0, 0, 3);
    assert!(!enc.push(&mut out, changed));
    assert_eq!(enc.len, 0);
    assert_eq!(enc.skip, 0);
    assert_eq!(enc.prev, FrameState::NEUTRAL);
}

#[test]
fn malformed_streams_are_rejected() {
    let mut out = [0u8; 64];
    let mut enc = Encoder::new();
    assert!(enc.push(&mut out, FrameState::from_raw(1, 0x80, 0x80, 0x80, 0x80, 1)));
    let stream = &out[..enc.len];
    // Truncated.
    assert!(!validate_stream(&stream[..stream.len() - 1], 1, 1));
    // Unknown mask bit.
    let mut bad = stream.to_vec();
    bad[1] |= 0x80;
    assert!(!validate_stream(&bad, 1, 1));
    // Wrong tick total.
    assert!(!validate_stream(stream, 1, 2));
    // Too many frames claimed by an event.
    assert!(!validate_stream(stream, 0, 0));
    // Overlong/non-canonical varint.
    let bad_varint = [0x80, 0x80, 0x80, 0x80, 0x80, 0x00, 0x01, 0x80];
    assert!(!validate_stream(&bad_varint, 2, 2));
    let non_canon = [0x80, 0x00, 0x00, 0x01, 0x80];
    assert!(!validate_stream(&non_canon, 1, 1));
    // Extra bytes after frame_count.
    let mut extra = stream.to_vec();
    extra.extend_from_slice(&[0, 0]);
    assert!(!validate_stream(&extra, 1, 1));
}

#[test]
fn sim_zero_modal_frames_round_trip_without_ticks() {
    let states = [
        FrameState::from_raw(0, 0x80, 0x80, 0x80, 0x80, 1),
        FrameState::from_raw(0x0080, 0x80, 0x80, 0x80, 0x80, 0),
        FrameState::from_raw(0x4000, 0x80, 0x80, 0x80, 0x80, 0),
        FrameState::from_raw(0, 0x80, 0x80, 0x80, 0x80, 1),
    ];
    let mut out = [0u8; 64];
    let mut enc = Encoder::new();
    let mut ticks = 0u32;
    for st in states {
        assert!(enc.push(&mut out, st));
        ticks += st.sim_n as u32;
    }
    assert_eq!(ticks, 2);
    let stream = &out[..enc.len];
    assert!(validate_stream(stream, states.len() as u32, ticks));
    let mut dec = Decoder::new(states.len() as u32, ticks);
    for expected in states {
        assert_eq!(dec.next_frame(stream), DecodeStep::Frame(expected));
    }
    assert_eq!(dec.next_frame(stream), DecodeStep::End);
}

#[test]
fn header_checksum_and_slot_patch_round_trip() {
    let body = b"hello demo body";
    let mut file = vec![0u8; HEADER_LEN + body.len()];
    let h = Header {
        flags: 0,
        frame_count: 0,
        sim_ticks: 0,
        input_len: 0,
        audio_len: 0,
        snapshot_len: body.len() as u32,
        checksum: 0,
        world_name: *b"WORLD 01",
        slot: 0,
    };
    let mut hdr = [0u8; HEADER_LEN];
    write_header(&mut hdr, &h);
    file[..HEADER_LEN].copy_from_slice(&hdr);
    file[HEADER_LEN..].copy_from_slice(body);
    let len = file.len();
    assert!(seal(&mut file, len));
    let parsed = parse_file(&file).unwrap();
    assert_eq!(parsed.world_name, *b"WORLD 01");
    assert_eq!(parsed.slot, 0);
    assert!(patch_slot(&mut file, 41));
    let parsed = parse_file(&file).unwrap();
    assert_eq!(parsed.slot, 41);
    // Flip a body byte: checksum must fail.
    let n = file.len();
    file[n - 1] ^= 1;
    assert!(parse_file(&file).is_none());
}

#[test]
fn header_cheat_flags_round_trip_and_unknown_bits_are_rejected() {
    let body = b"body";
    let mut file = vec![0u8; HEADER_LEN + body.len()];
    let h = Header {
        flags: FLAG_CHEAT_GOD | FLAG_CHEAT_HUD | FLAG_CHEAT_FLY,
        frame_count: 0,
        sim_ticks: 0,
        input_len: 0,
        audio_len: 0,
        snapshot_len: body.len() as u32,
        checksum: 0,
        world_name: *b"CHEATS  ",
        slot: 0,
    };
    let mut hdr = [0u8; HEADER_LEN];
    write_header(&mut hdr, &h);
    file[..HEADER_LEN].copy_from_slice(&hdr);
    file[HEADER_LEN..].copy_from_slice(body);
    let len = file.len();
    assert!(seal(&mut file, len));
    let parsed = parse_file(&file).unwrap();
    assert_eq!(parsed.flags, FLAG_CHEAT_GOD | FLAG_CHEAT_HUD | FLAG_CHEAT_FLY);
    // Unknown flag bits stay rejected.
    let mut bad = file.clone();
    bad[6] |= 0x80;
    assert!(parse_file(&bad).is_none());
}

#[test]
fn audio_records_validate_and_reject_bad_modes_frames() {
    let mut table = [0u8; AUDIO_CAP];
    let e0 = AudioEvent { frame: 10, cmd: AUDIO_PLAY, a: 2, b: 1 };
    let e1 = AudioEvent { frame: 20, cmd: AUDIO_STOP, a: 0, b: 0 };
    assert!(encode_audio(&e0, &mut table[..AUDIO_REC]));
    assert!(encode_audio(&e1, &mut table[AUDIO_REC..AUDIO_REC * 2]));
    assert_eq!(decode_audio(&table[..AUDIO_REC]), Some(e0));
    assert!(validate_audio(&table[..AUDIO_REC * 2], 21));
    assert!(!validate_audio(&table[..AUDIO_REC * 2], 10));
    let mut bad = table;
    bad[6] = 3;
    assert!(!validate_audio(&bad[..AUDIO_REC], 21));
    bad[4] = 9;
    assert!(!validate_audio(&bad[..AUDIO_REC], 21));
}

#[test]
fn block_budget_matches_card_geometry_and_four_block_ceiling() {
    assert_eq!(blocks_for_len(0), 1);
    assert_eq!(blocks_for_len(payload_capacity(1)), 1);
    assert_eq!(blocks_for_len(payload_capacity(1) + 1), 2);
    for b in 1..=MAX_BLOCKS {
        assert_eq!(blocks_for_len(payload_capacity(b)), b);
        assert_eq!(blocks_for_len(payload_capacity(b) + 1), b + 1);
    }
    assert_eq!(payload_capacity(1), 62 * 128 - 16);
    assert_eq!(payload_capacity(4), 62 * 128 + 3 * 64 * 128 - 16);
    assert_eq!(min_blocks(700), Some(1));
    assert_eq!(min_blocks(23_031), Some(3));
    assert_eq!(min_blocks(31_000), Some(4));
    assert_eq!(min_blocks(32_200), None);
    assert_eq!(input_cap(4, 700), Some(payload_capacity(4) - 40 - 256 - 700));
}

#[test]
fn visited_bitset_marks_ring_and_collisions_are_conservative() {
    let mut bits = [0u8; VISITED_BYTES];
    assert!(!is_visited(&bits, 0, 0, 0));
    mark_ring(&mut bits, 0, 10, -3);
    for dz in -2..=2 {
        for dx in -2..=2 {
            assert!(is_visited(&bits, 0, 10 + dx, -3 + dz));
        }
    }
    assert!(!is_visited(&bits, 0, 13, -3));
    assert!(!is_visited(&bits, 1, 10, -3));
}

fn packed_of(e: &Edits) -> Vec<u8> {
    let mut buf = vec![0u8; CARD_MAX];
    let n = e.write_packed(&mut buf);
    buf.truncate(n);
    buf
}

#[test]
fn prune_keeps_shapes_touching_visited_chunks_and_drops_others() {
    let mut e = Box::new(Edits::new());
    // Local single-chunk edits.
    assert!(e.record(0, 3, 10, 4, 5));
    assert!(e.record(0, 70, 10, 70, 6)); // chunk (4,4)
    // Cross-chunk box: home chunk (0,0), extends into (1,0).
    assert!(e.record_box(0, 14, 10, 2, 18, 11, 3, 7));
    // Diagonal line crossing from chunk (0,0) into (2,2).
    for i in 0..20 {
        assert!(e.record(0, 12 + i, 20, 12 + i, 8));
    }
    // Thickness-2 diagonal wall spanning chunks (home chunk (0,0)).
    for i in 0..8 {
        for k in 0..2 {
            assert!(e.record(0, 10 + i, 30, 10 + i + k, 9));
        }
    }
    e.compact_blocks();
    let packed = packed_of(&e);
    let records_before = e.len();
    assert!(Edits::validate_packed(&packed).is_some());

    // Visit only chunk (1,0) and (1,1): the single-cell chunk (0,0) and
    // distant (4,4) must go, while shapes that reach the visited chunks stay.
    let mut bits = [0u8; VISITED_BYTES];
    mark_visited(&mut bits, 0, 1, 0);
    mark_visited(&mut bits, 0, 1, 1);
    let mut pruned = packed.clone();
    let pr = Edits::prune_packed_in_place(&mut pruned, |dim, cx, cz| {
        dim == 0 && is_visited(&bits, dim, cx, cz)
    })
    .unwrap();
    pruned.truncate(pr.len);
    assert!(pr.records < records_before, "{} vs {records_before}", pr.records);
    assert!(Edits::validate_packed(&pruned).is_some());
    let mut back = Box::new(Edits::new());
    assert_eq!(back.read_packed_direct(&pruned, |b| b), Some(pruned.len()));
    assert_eq!(back.get(0, 3, 10, 4), None);
    assert_eq!(back.get(0, 70, 10, 70), None);
    assert_eq!(back.get(0, 18, 11, 3), Some(7)); // cross-chunk box kept whole
    assert_eq!(back.get(0, 31, 20, 31), Some(8)); // diagonal tail kept
    assert_eq!(back.get(0, 17, 30, 18), Some(9)); // ribbon/wall tail kept
}

#[test]
fn prune_drops_protected_header_only_chunks_not_visited() {
    // Two protected-only chunk headers (no edit records): valid v24 packed
    // bytes, as a world can leave when all edits in a protected chunk go.
    let mut p = vec![0u8; 2 + edits::CHUNK_REC * 2];
    p[..2].copy_from_slice(&2u16.to_le_bytes());
    let mut at = 2;
    for (cx, cz) in [(0i16, 0i16), (9, -4)] {
        p[at] = 0;
        p[at + 1..at + 3].copy_from_slice(&cx.to_le_bytes());
        p[at + 3..at + 5].copy_from_slice(&cz.to_le_bytes());
        p[at + 5..at + 7].copy_from_slice(&0x8000u16.to_le_bytes());
        at += edits::CHUNK_REC;
    }
    assert!(Edits::validate_packed(&p).is_some());
    let pr = Edits::prune_packed_in_place(&mut p, |_, cx, cz| cx == 9 && cz == -4).unwrap();
    assert_eq!(pr.records, 0);
    p.truncate(pr.len);
    assert!(Edits::validate_packed(&p).is_some());
    let mut back = Box::new(Edits::new());
    assert_eq!(back.read_packed_direct(&p, |b| b), Some(p.len()));
    assert_eq!(back.len(), 0);
    assert!(back.is_protected(0, 9, -4));
    assert!(!back.is_protected(0, 0, 0));
}

#[test]
fn prune_keeps_a_cross_chunk_v24_ribbon_whole() {
    // One v24 world ribbon record, home chunk (0,0), direction (1,1,0),
    // length 6, thickness 2: x 15..20, y 10..15, z 15..16, so it spans
    // chunks (0,0), (1,0) and (1,1).
    let mut p = vec![0u8; 2 + edits::CHUNK_REC + edits::WORLD_BOX_REC];
    p[..2].copy_from_slice(&1u16.to_le_bytes());
    p[2] = 0;
    p[3..5].copy_from_slice(&0i16.to_le_bytes());
    p[5..7].copy_from_slice(&0i16.to_le_bytes());
    p[7..9].copy_from_slice(&1u16.to_le_bytes());
    let lo: u16 = 15 | (15 << 4) | (10 << 8);
    p[9..11].copy_from_slice(&(lo | 0xC000).to_le_bytes());
    p[11] = 3;
    let v: u32 = (1 << 20) | ((2 - 1) << 7) | (2 << 16) | (6 - 2);
    p[12] = v as u8;
    p[13] = (v >> 8) as u8;
    p[14] = (v >> 16) as u8;
    assert_eq!(Edits::validate_packed(&p), Some(p.len()));
    // Keeping only the far chunk keeps the whole ribbon.
    let mut q = p.clone();
    let pr = Edits::prune_packed_in_place(&mut q, |_, cx, cz| cx == 1 && cz == 1).unwrap();
    assert_eq!(pr.records, 1);
    assert_eq!(pr.len, p.len());
    q.truncate(pr.len);
    let mut back = Box::new(Edits::new());
    assert_eq!(back.read_packed_direct(&q, |b| b), Some(q.len()));
    assert_eq!(back.get(0, 20, 15, 16), Some(3));
    assert_eq!(back.get(0, 15, 10, 15), Some(3));
    // Keeping no touched chunk drops it.
    let mut r = p;
    let pr = Edits::prune_packed_in_place(&mut r, |_, cx, cz| cx == 2 && cz == 2).unwrap();
    assert_eq!(pr.records, 0);
    r.truncate(pr.len);
    assert_eq!(Edits::validate_packed(&r), Some(r.len()));
}
