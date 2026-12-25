//! Host XA music player: tracks the logical song timeline on the host VBlank
//! clock. Audio output is provided by the platform audio backend.

use crate::periph::Cd;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DriveSpeed {
    Single,
    Double,
}

impl DriveSpeed {
    pub const fn sectors_per_second(self) -> u32 {
        match self {
            DriveSpeed::Single => 75,
            DriveSpeed::Double => 150,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct File {
    lba: u32,
    sector_count: u32,
    number: u8,
    speed: DriveSpeed,
}

impl File {
    pub const fn new(lba: u32, sector_count: u32, number: u8, speed: DriveSpeed) -> Self {
        Self {
            lba,
            sector_count,
            number,
            speed,
        }
    }
    pub const fn from_directory_entry(lba: u32, size_bytes: u32, number: u8, speed: DriveSpeed) -> Self {
        Self::new(lba, size_bytes / 2048, number, speed)
    }
    pub const fn song(self, channel: u8) -> Song {
        Song {
            file: self,
            channel,
            span: self.span_sector_count(),
        }
    }
    pub const fn song_with_span(self, channel: u8, span_sector_count: u32) -> Song {
        let file_span = self.span_sector_count();
        Song {
            file: self,
            channel,
            span: if span_sector_count < file_span {
                span_sector_count
            } else {
                file_span
            },
        }
    }
    pub const fn span_sector_count(self) -> u32 {
        self.sector_count.saturating_sub(2)
    }
    pub const fn lba(self) -> u32 {
        self.lba
    }
    pub const fn number(self) -> u8 {
        self.number
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Song {
    file: File,
    channel: u8,
    span: u32,
}

impl Song {
    pub const fn file(self) -> File {
        self.file
    }
    pub const fn channel(self) -> u8 {
        self.channel
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Error {
    Unmute,
    SetMode,
    SetFilter,
    Seek,
    Read,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct PauseRefused;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Idle,
    Playing,
    Looped,
    Finished,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct HeadSample {
    pub epoch: u32,
    pub serial: u32,
    pub sector: u32,
    pub sectors_per_second: u32,
}

impl HeadSample {
    pub const fn millis(self) -> u32 {
        let whole = self.sector / self.sectors_per_second;
        let part = self.sector % self.sectors_per_second;
        whole
            .wrapping_mul(1000)
            .wrapping_add(part * 1000 / self.sectors_per_second)
    }
    pub const fn centre_millis(self) -> u32 {
        let whole = self.sector / self.sectors_per_second;
        let part = self.sector % self.sectors_per_second;
        whole
            .wrapping_mul(1000)
            .wrapping_add((part * 1000 + 500) / self.sectors_per_second)
    }
}

pub struct Player {
    cd: Cd,
    song: Option<Song>,
    playing: bool,
    looping: bool,
    start_vbl: u32,
    volume: (u8, u8),
}

impl Player {
    pub const fn new(cd: Cd) -> Self {
        Self {
            cd,
            song: None,
            playing: false,
            looping: false,
            start_vbl: 0,
            volume: (0x80, 0x80),
        }
    }

    pub fn release(mut self) -> Cd {
        self.stop_and_wait();
        self.cd
    }

    pub fn play(&mut self, song: Song, looping: bool) -> Result<(), Error> {
        self.song = Some(song);
        self.looping = looping;
        self.playing = true;
        self.start_vbl = voxide_host::vblank_count();
        if let Some(path) = voxide_host::disc_path_for_lba(song.file.lba()) {
            let pct = (self.volume.0.max(self.volume.1) as i32 * 100 / 0x80).clamp(0, 100);
            let _ = voxide_host::play_xa_music(&path, song.channel, looping, pct);
        }
        Ok(())
    }

    pub fn stop(&mut self) {
        if self.playing {
            voxide_host::stop_music_audio();
        }
        self.playing = false;
    }

    pub fn stop_and_wait(&mut self) {
        self.stop();
    }

    pub fn is_stopping(&self) -> bool {
        false
    }

    pub fn poll_stop(&mut self) -> bool {
        false
    }

    pub fn suspend(&mut self) -> bool {
        true
    }

    pub fn resume(&mut self) -> Result<(), Error> {
        Ok(())
    }

    pub fn with_cd_suspended<R>(
        &mut self,
        f: impl FnOnce(Cd) -> (Cd, R),
    ) -> Result<R, PauseRefused> {
        let cd = unsafe { Cd::steal() };
        let (_, result) = f(cd);
        Ok(result)
    }

    pub fn is_suspended(&self) -> bool {
        false
    }

    pub fn poll(&mut self) -> Event {
        if !self.playing {
            return Event::Idle;
        }
        if let Some(song) = self.song {
            let ms = song.span.saturating_mul(1000) / song.file.speed.sectors_per_second();
            if ms != 0 && self.elapsed_millis() >= ms {
                if self.looping {
                    self.start_vbl = voxide_host::vblank_count();
                    return Event::Looped;
                }
                voxide_host::stop_music_audio();
                self.playing = false;
                return Event::Finished;
            }
        }
        Event::Playing
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    pub fn is_streaming(&self) -> bool {
        self.playing
    }

    pub fn song(&self) -> Option<Song> {
        self.song
    }

    pub fn elapsed_millis(&self) -> u32 {
        if !self.playing {
            return 0;
        }
        let dv = voxide_host::vblank_count().wrapping_sub(self.start_vbl);
        dv.saturating_mul(1000) / 60
    }

    pub fn head_sample(&self) -> Option<HeadSample> {
        if !self.is_streaming() {
            return None;
        }
        Some(HeadSample {
            epoch: 0,
            serial: 0,
            sector: 0,
            sectors_per_second: 75,
        })
    }

    pub fn set_volume(&mut self, left: u8, right: u8) {
        self.volume = (left, right);
        let pct = (left.max(right) as i32 * 100 / 0x80).clamp(0, 100);
        voxide_host::set_music_audio_volume(pct);
    }
}
