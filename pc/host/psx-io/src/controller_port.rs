//! SIO0 host model: a DualShock 1 on port 1 and a 128 KiB memory card on
//! slot 1, speaking the same byte protocols `psx-pad` and `psx-mc` drive.

use core::ptr::{addr_of_mut, read_volatile, write_volatile};
use psx_hw::sio::sio0;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Port {
    One,
    Two,
}

impl Port {
    #[inline(always)]
    pub const fn is_two(self) -> bool {
        matches!(self, Port::Two)
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Timing {
    pub setup_spins: u32,
    pub byte_spins: u32,
    pub ack_spins: u32,
}

impl Timing {
    pub const PAD: Timing = Timing {
        setup_spins: 1_024,
        byte_spins: 32_768,
        ack_spins: 2_048,
    };
    pub const CARD: Timing = Timing {
        setup_spins: 1_024,
        byte_spins: 32_768,
        ack_spins: 200_000,
    };
}

pub const PAD_SETUP_CYCLES: u16 = 7_168;
pub const PAD_CS_HIGH_CYCLES: u16 = 60_000;

const ACK_SIGNALS: u32 = sio0::stat::DSR_LEVEL | sio0::stat::IRQ;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ExchangeError {
    TxTimeout,
    RxTimeout,
    AckTimeout { reply: u8 },
    AckStuck { reply: u8 },
}

pub trait Transport {
    fn status(&mut self) -> u32;
    fn receive(&mut self) -> u8;
    fn transmit(&mut self, byte: u8);
    fn set_mode(&mut self, value: u16);
    fn set_baud(&mut self, value: u16);
    fn set_control(&mut self, value: u16);
    fn control(&mut self) -> u16;
    fn clock(&mut self) -> u16;

    #[inline(never)]
    fn cs_high_gap(&mut self) {
        let at = self.clock();
        let mut spins = u32::from(PAD_CS_HIGH_CYCLES);
        while self.clock().wrapping_sub(at) < PAD_CS_HIGH_CYCLES && spins != 0 {
            spins -= 1;
            core::hint::spin_loop();
        }
    }

    #[inline(never)]
    fn open(&mut self, port: Port) -> u16 {
        self.select(port);
        self.clock()
    }

    fn begin_pad(&mut self, port: Port, opened: Option<u16>) -> bool {
        match opened {
            Some(at) if self.control() == sio0::selected_ctrl(port.is_two(), false) => {
                let mut spins = 2 * Timing::PAD.setup_spins;
                while self.clock().wrapping_sub(at) < PAD_SETUP_CYCLES && spins != 0 {
                    spins -= 1;
                }
            }
            _ => {
                let armed = self.pad_ack_irq(port);
                self.select_with(port, armed);
                let at = self.clock();
                let mut spins = 2 * Timing::PAD.setup_spins;
                while self.clock().wrapping_sub(at) < PAD_SETUP_CYCLES && spins != 0 {
                    spins -= 1;
                }
            }
        }
        self.drain_receive();
        self.wait_status_clear(sio0::stat::DSR_LEVEL, Timing::PAD.ack_spins)
    }

    fn select(&mut self, port: Port) {
        self.select_with(port, false);
    }

    fn pad_ack_irq(&mut self, _port: Port) -> bool { false }
    fn set_pad_ack_irq(&mut self, _port: Port, _armed: bool) {}

    fn select_with(&mut self, port: Port, arm_ack_irq: bool) {
        self.set_mode(sio0::MODE_8N1);
        self.set_baud(sio0::BAUD_250KHZ);
        self.set_control(sio0::ctrl::ACK);
        self.set_control(sio0::selected_ctrl(port.is_two(), arm_ack_irq));
    }

    fn ack_irq_armed(&mut self) -> bool {
        self.control() & sio0::ctrl::ACK_IRQ_EN != 0
    }

    fn deselect(&mut self) {
        self.set_control(0);
    }

    fn reset(&mut self) {
        self.set_control(sio0::ctrl::RESET);
    }

    fn drain_receive(&mut self) {
        let mut popped = 0;
        while self.status() & sio0::stat::RX_NOT_EMPTY != 0 && popped < 16 {
            let _ = self.receive();
            popped += 1;
        }
    }

    fn delay(&mut self, _spins: u32) {}

    fn mask_interrupts(&mut self) -> bool { false }
    fn restore_interrupts(&mut self, _were_enabled: bool) {}

    fn wait_status_set(&mut self, mask: u32, spins: u32) -> bool {
        let mut remaining = spins;
        while self.status() & mask == 0 {
            if remaining == 0 {
                return false;
            }
            remaining -= 1;
        }
        true
    }

    fn wait_status_any(&mut self, mask: u32, spins: u32) -> u32 {
        let mut remaining = spins;
        loop {
            let seen = self.status() & mask;
            if seen != 0 {
                return seen;
            }
            if remaining == 0 {
                return 0;
            }
            remaining -= 1;
        }
    }

    fn wait_status_clear(&mut self, mask: u32, spins: u32) -> bool {
        let mut remaining = spins;
        while self.status() & mask != 0 {
            if remaining == 0 {
                return false;
            }
            remaining -= 1;
        }
        true
    }

    fn begin(&mut self, port: Port, timing: Timing) -> bool {
        self.select(port);
        self.finish_begin(timing)
    }

    fn begin_card(&mut self, port: Port, timing: Timing) -> bool {
        self.select_with(port, true);
        let ready = self.finish_begin(timing);
        if ready {
            self.set_control(sio0::selected_ctrl(port.is_two(), true) | sio0::ctrl::ACK);
        }
        ready
    }

    fn finish_begin(&mut self, timing: Timing) -> bool {
        self.delay(timing.setup_spins);
        self.drain_receive();
        self.wait_status_clear(sio0::stat::DSR_LEVEL, timing.ack_spins)
    }

    fn finish(&mut self, succeeded: bool) {
        self.deselect();
        if !succeeded {
            self.reset();
        }
    }

    fn exchange(&mut self, port: Port, byte: u8, is_last: bool, timing: Timing) -> Result<u8, ExchangeError> {
        if !self.wait_status_set(sio0::stat::TX_READY, timing.byte_spins) {
            return Err(ExchangeError::TxTimeout);
        }
        self.transmit(byte);
        let mut ack_seen = 0;
        let mut remaining = timing.byte_spins;
        loop {
            let status = self.status();
            ack_seen |= status & ACK_SIGNALS;
            if status & sio0::stat::RX_NOT_EMPTY != 0 {
                break;
            }
            if remaining == 0 {
                return Err(ExchangeError::RxTimeout);
            }
            remaining -= 1;
        }
        let reply = self.receive();
        if !is_last {
            if ack_seen == 0 {
                ack_seen = self.wait_status_any(ACK_SIGNALS, timing.ack_spins);
                if ack_seen == 0 {
                    return Err(ExchangeError::AckTimeout { reply });
                }
            }
            if !self.wait_status_clear(sio0::stat::DSR_LEVEL, timing.ack_spins) {
                return Err(ExchangeError::AckStuck { reply });
            }
            if ack_seen & sio0::stat::IRQ != 0 {
                self.set_control(sio0::selected_ctrl(port.is_two(), true) | sio0::ctrl::ACK);
            }
        }
        Ok(reply)
    }

    fn exchange_card(&mut self, port: Port, byte: u8, is_last: bool, timing: Timing) -> Result<u8, ExchangeError> {
        if !self.wait_status_set(sio0::stat::TX_READY, timing.byte_spins) {
            return Err(ExchangeError::TxTimeout);
        }
        self.transmit(byte);
        if !self.wait_status_set(sio0::stat::RX_NOT_EMPTY, timing.byte_spins) {
            return Err(ExchangeError::RxTimeout);
        }
        let reply = self.receive();
        if !is_last {
            if !self.wait_status_set(sio0::stat::IRQ, timing.ack_spins) {
                return Err(ExchangeError::AckTimeout { reply });
            }
            if !self.wait_status_clear(sio0::stat::DSR_LEVEL, timing.ack_spins) {
                return Err(ExchangeError::AckStuck { reply });
            }
            self.set_control(sio0::selected_ctrl(port.is_two(), true) | sio0::ctrl::ACK);
        }
        Ok(reply)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Pad,
    Card,
}

struct Sio {
    selected: bool,
    port2: bool,
    ctrl: u16,
    index: usize,
    kind: Kind,
    // pad
    pad_cmd: u8,
    pad_id: u8,
    analog_requested: bool,
    locked: bool,
    // card
    card_cmd: u8,
    card_msb: u8,
    card_lsb: u8,
    card_staged: [u8; 128],
    card_staged_ok: bool,
    card_frame: [u8; 128],
    card_frame_loaded: bool,
    // transport
    rx: Option<u8>,
    dsr: bool,
    irq: bool,
    clock: u16,
}

impl Sio {
    const fn new() -> Self {
        Self {
            selected: false,
            port2: false,
            ctrl: 0,
            index: 0,
            kind: Kind::Pad,
            pad_cmd: 0,
            pad_id: 0x41,
            analog_requested: false,
            locked: false,
            card_cmd: 0,
            card_msb: 0,
            card_lsb: 0,
            card_staged: [0; 128],
            card_staged_ok: false,
            card_frame: [0; 128],
            card_frame_loaded: false,
            rx: None,
            dsr: false,
            irq: false,
            clock: 0,
        }
    }

    fn start_transaction(&mut self) {
        self.index = 0;
        self.kind = Kind::Pad;
        self.pad_cmd = 0;
        self.card_cmd = 0;
        self.card_msb = 0;
        self.card_lsb = 0;
        self.card_staged_ok = false;
        self.card_frame_loaded = false;
        self.rx = None;
        self.dsr = false;
        self.irq = false;
    }

    fn end_transaction(&mut self) {
        if self.kind == Kind::Card && self.card_cmd == 0x57 && self.card_staged_ok {
            let frame = u16::from_be_bytes([self.card_msb, self.card_lsb]);
            if voxide_host::card_write_frame(frame, &self.card_staged) {
                voxide_host::card_commit();
            }
        }
        self.index = 0;
        self.pad_cmd = 0;
        self.card_cmd = 0;
        self.card_staged_ok = false;
        self.card_frame_loaded = false;
        self.rx = None;
        self.dsr = false;
        self.irq = false;
    }

    fn present(&self) -> bool {
        !self.port2
    }

    fn pad_reply(&mut self, index: usize, byte: u8) -> u8 {
        if !self.present() {
            return 0xff;
        }
        if index == 0 {
            return 0xff;
        }
        if index == 1 {
            self.pad_cmd = byte;
            return self.pad_id;
        }
        if index == 2 {
            return 0x5a;
        }
        if self.pad_cmd == 0x42 && index >= 3 && index <= 8 {
            if index == 3 || index == 4 {
                let p = voxide_host::pad_input();
                let bits = p.buttons;
                return if index == 3 {
                    !(bits as u8)
                } else {
                    !((bits >> 8) as u8)
                };
            }
            let p = voxide_host::pad_input();
            let axes = [p.rx, p.ry, p.lx, p.ly];
            return axes[index - 5];
        }
        // DualShock configuration commands (0x43/0x44/0x4d)
        if index == 3 {
            match (self.pad_cmd, byte) {
                (0x43, 1) => self.pad_id = 0xf3,
                (0x43, 0) if self.pad_id == 0xf3 => {
                    self.pad_id = if self.analog_requested { 0x73 } else { 0x41 };
                }
                (0x44, 1) => self.analog_requested = true,
                (0x44, 0) => self.analog_requested = false,
                _ => {}
            }
        } else if index == 4 && self.pad_cmd == 0x44 && byte == 3 {
            self.locked = true;
        }
        0x00
    }

    fn card_reply(&mut self, index: usize, _byte: u8) -> u8 {
        if !self.present() {
            return 0xff;
        }
        if index == 1 {
            self.card_cmd = _byte;
        }
        match index {
            0 => 0xff,
            1 => 0x08,
            2 => 0x5a,
            3 => 0x5d,
            4 => 0x00,
            5 => self.card_msb,
            6..=139 => match self.card_cmd {
                0x52 => {
                    if !self.card_frame_loaded {
                        let frame = u16::from_be_bytes([self.card_msb, self.card_lsb]);
                        let _ = voxide_host::card_read_frame(frame, &mut self.card_frame);
                        self.card_frame_loaded = true;
                    }
                    match index {
                        6 => 0x5c,
                        7 => 0x5d,
                        8 => self.card_msb,
                        9 => self.card_lsb,
                        10..=137 => self.card_frame[index - 10],
                        138 => {
                            let mut sum = self.card_msb ^ self.card_lsb;
                            for &b in &self.card_frame {
                                sum ^= b;
                            }
                            sum
                        }
                        _ => 0x47,
                    }
                }
                0x57 => match index {
                    6..=134 => 0x00,
                    135 => 0x5c,
                    136 => 0x5d,
                    137 => {
                        if self.card_staged_ok { 0x47 } else { 0x4e }
                    }
                    _ => 0x00,
                },
                _ => 0x00,
            },
            _ => 0x00,
        }
    }
}

static mut SIO: Sio = Sio::new();

fn sio() -> &'static mut Sio {
    unsafe { &mut *addr_of_mut!(SIO) }
}

impl Transport for super::periph::ControllerPort {
    fn status(&mut self) -> u32 {
        let s = sio();
        let mut stat = sio0::stat::TX_READY;
        if s.rx.is_some() {
            stat |= sio0::stat::RX_NOT_EMPTY;
        }
        if s.dsr {
            stat |= sio0::stat::DSR_LEVEL;
            s.dsr = false;
        }
        if s.irq {
            stat |= sio0::stat::IRQ;
        }
        stat
    }

    fn receive(&mut self) -> u8 {
        sio().rx.take().unwrap_or(0xff)
    }

    fn transmit(&mut self, byte: u8) {
        let s = sio();
        if !s.selected {
            return;
        }
        let index = s.index;
        if index == 0 {
            s.kind = if byte == 0x81 { Kind::Card } else { Kind::Pad };
            s.pad_cmd = 0;
            s.card_cmd = 0;
            s.card_staged_ok = false;
            s.card_frame_loaded = false;
        }
        let reply = match s.kind {
            Kind::Pad => s.pad_reply(index, byte),
            Kind::Card => {
                // Record the incoming command bytes before forming the reply.
                match index {
                    4 => s.card_msb = byte,
                    5 => s.card_lsb = byte,
                    6..=133 if s.card_cmd == 0x57 => s.card_staged[index - 6] = byte,
                    134 if s.card_cmd == 0x57 => {
                        let mut sum = s.card_msb ^ s.card_lsb;
                        for &b in &s.card_staged {
                            sum ^= b;
                        }
                        s.card_staged_ok = byte == sum;
                    }
                    _ => {}
                }
                s.card_reply(index, byte)
            }
        };
        s.rx = Some(reply);
        let present = s.present();
        if present {
            s.dsr = true;
            s.irq = true;
        }
        s.index += 1;
    }

    fn set_mode(&mut self, _value: u16) {}
    fn set_baud(&mut self, _value: u16) {}

    fn set_control(&mut self, value: u16) {
        let s = sio();
        if value & sio0::ctrl::ACK != 0 {
            s.irq = false;
        }
        if value & sio0::ctrl::RESET != 0 {
            s.rx = None;
            s.dsr = false;
            s.irq = false;
        }
        let selected = value & sio0::ctrl::DTR != 0;
        let port2 = value & sio0::ctrl::SLOT_PORT2 != 0;
        if selected && !s.selected {
            s.port2 = port2;
            s.start_transaction();
        } else if selected {
            s.port2 = port2;
        } else if s.selected {
            s.end_transaction();
        }
        s.ctrl = value & !sio0::ctrl::ACK;
        s.selected = selected;
    }

    fn control(&mut self) -> u16 {
        sio().ctrl
    }

    fn clock(&mut self) -> u16 {
        let s = sio();
        s.clock = s.clock.wrapping_add(64);
        s.clock
    }
}

// `ControllerPort` is zero-sized, so silence dead-code on the token's private field.
impl super::periph::ControllerPort {
    pub(crate) const fn from_steal() -> Self {
        unsafe { Self::steal() }
    }
}
