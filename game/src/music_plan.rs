//! What plays when: Java's music rules as plain functions, so a host test can
//! pin them (tools/host-tests/tests/music_plan.rs). The drive, the scheduler
//! state and the state block are in music.rs; the pieces are musicdata.rs.
//!
//! Java Edition's music manager (minecraft.wiki/w/Music, "Background music"):
//! in a world, "a random general track" plays "10 to 20 minutes" after the
//! last one finished, and the menu music stops when the loading screen for a
//! world appears. Music is not looped: a song plays through once and a delay
//! follows (a song that is a loop has its repeats written into the file).
//! Game music keeps playing while the game is paused. VoXide deviates on the
//! title screen: a menu track starts immediately instead of after Java's 1 to
//! 30 seconds, since the title is the one place music should always be heard.
//! The game's 12,000 to 24,000 tick range (10 to 20 minutes) is the same span
//! the wiki gives. The first piece after joining a world uses the same game
//! delay as every later gap; the client's 100 tick starting delay is not used.
//! See AUDIT.md for which of these the wiki confirms.

use crate::musicdata::TRACKS;

/// Java game ticks (20 a second) in an (inclusive) range.
pub type JavaRange = (u32, u32);

/// "10 to 20 minutes" after the previous track finishes, and before the first
/// piece after joining a world.
pub const GAME_DELAY: JavaRange = (12_000, 24_000);

/// Sim ticks (vblanks) in a Java game tick.
const VBLANKS_PER_JAVA_TICK: u32 = 3;

/// A delay in vblanks, uniform over a Java tick range from the random value `r`.
pub const fn delay_vblanks(range: JavaRange, r: u32) -> u32 {
    (range.0 + r % (range.1 - range.0 + 1)) * VBLANKS_PER_JAVA_TICK
}

/// A piece (an index into `TRACKS`) from the random value `r`. Java's overworld
/// music is one pool for the whole world, and so is this: the pieces are not
/// tagged by time of day or depth (AUDIT.md).
pub const fn pick(r: u32) -> usize {
    r as usize % TRACKS.len()
}

/// The drive mixer level at the top of the slider. 0x80 is the pieces at the
/// level they were cooked (-16 LUFS); 0x40 is 6 dB under that. Measured on the
/// SPU output (headless capture of the title screen, 2026-10-15): at 0x40 the
/// music alone runs -32.5 dBFS RMS with seconds peaking at 0.11 of full scale
/// (0.19 at most), so at 0x80 its peaks (0.23 typical) would sit level with the
/// sound effects' own (0.1 to 0.25 in a walking capture) and footsteps and
/// digging would be buried in it. At 0x40 the effects stand clear of it, closer
/// to Java's quiet music.
pub const MIXER_FULL: u32 = 0x40;

/// The drive mixer level for a MUSIC slider percentage.
pub const fn mixer_level(percent: u8) -> u8 {
    let p = if percent > 100 { 100 } else { percent } as u32;
    (p * MIXER_FULL / 100) as u8
}
