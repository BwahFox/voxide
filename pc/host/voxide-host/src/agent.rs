//! Minimal non-blocking TCP agent I/O for structured game observation and
//! deterministic frame stepping without screenshots.
//!
//! Protocol: one flat JSON object per line. `{"op":"state"}` replies with the
//! current snapshot JSON; `{"op":"step","frames":N,"buttons":B,"lx":..,"ly":..,
//! "rx":..,"ry":..}` advances N vblank frames with that pad input and then
//! sends the resulting state; `{"op":"mouse",...}` drives the PC UI cursor;
//! `{"op":"quit"}` exits cleanly.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

use voxide_agent::Snapshot;

#[derive(Debug)]
pub enum AgentCommand {
    State,
    Step {
        frames: u32,
        buttons: u16,
        lx: u8,
        ly: u8,
        rx: u8,
        ry: u8,
    },
    Mouse {
        x: Option<i16>,
        y: Option<i16>,
        buttons: Option<u8>,
        click_left: bool,
        click_right: bool,
        wheel: i32,
    },
    Quit,
}

pub struct AgentServer {
    listener: TcpListener,
    client: Option<TcpStream>,
    rx: Vec<u8>,
    pub last_sent_seq: u32,
}

impl AgentServer {
    pub fn bind(addr: &str) -> Result<Self, String> {
        let listener = TcpListener::bind(addr).map_err(|e| format!("bind {addr}: {e}"))?;
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("listener nonblocking: {e}"))?;
        Ok(Self {
            listener,
            client: None,
            rx: Vec::new(),
            last_sent_seq: 0,
        })
    }

    pub fn local_addr(&self) -> String {
        self.listener
            .local_addr()
            .map(|a| a.to_string())
            .unwrap_or_else(|_| "?".into())
    }

    pub fn has_client(&self) -> bool {
        self.client.is_some()
    }

    /// Accept/read bytes and decode complete command lines. Returns true when
    /// a fresh client connection replaced/was accepted (so the caller should
    /// send the current state).
    pub fn poll(&mut self, out: &mut Vec<AgentCommand>) -> bool {
        let mut new_client = false;
        loop {
            match self.listener.accept() {
                Ok((stream, _)) => {
                    let _ = stream.set_nodelay(true);
                    let _ = stream.set_nonblocking(true);
                    self.client = Some(stream);
                    self.rx.clear();
                    new_client = true;
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(_) => break,
            }
        }
        let Some(stream) = self.client.as_mut() else {
            return new_client;
        };
        let mut buf = [0u8; 2048];
        let mut closed = false;
        loop {
            match stream.read(&mut buf) {
                Ok(0) => {
                    closed = true;
                    break;
                }
                Ok(n) => {
                    self.rx.extend_from_slice(&buf[..n]);
                    if self.rx.len() > 64 * 1024 {
                        self.rx.clear();
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(_) => {
                    closed = true;
                    break;
                }
            }
        }
        if closed {
            self.client = None;
            return new_client;
        }
        while let Some(pos) = self.rx.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = self.rx.drain(..=pos).collect();
            let text = String::from_utf8_lossy(&line[..line.len().saturating_sub(1)]);
            let text = text.trim();
            if text.is_empty() {
                continue;
            }
            if let Some(cmd) = parse_command(text) {
                out.push(cmd);
            }
        }
        new_client
    }

    pub fn send(&mut self, line: &str) {
        let Some(stream) = self.client.as_mut() else {
            return;
        };
        let mut bytes = Vec::with_capacity(line.len() + 1);
        bytes.extend_from_slice(line.as_bytes());
        bytes.push(b'\n');
        if stream.write_all(&bytes).is_err() {
            self.client = None;
        }
    }
}

fn parse_flat_json(line: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let bytes = line.as_bytes();
    let mut i = 0usize;
    let skip_ws = |i: &mut usize| {
        while *i < bytes.len() && (bytes[*i] as char).is_ascii_whitespace() {
            *i += 1;
        }
    };
    skip_ws(&mut i);
    if i >= bytes.len() || bytes[i] != b'{' {
        return map;
    }
    i += 1;
    loop {
        skip_ws(&mut i);
        if i >= bytes.len() {
            break;
        }
        if bytes[i] == b'}' {
            break;
        }
        if bytes[i] == b',' {
            i += 1;
            continue;
        }
        if bytes[i] != b'"' {
            break;
        }
        // key
        i += 1;
        let start = i;
        while i < bytes.len() && bytes[i] != b'"' {
            i += 1;
        }
        let key = String::from_utf8_lossy(&bytes[start..i.min(bytes.len())]).into_owned();
        if i < bytes.len() {
            i += 1;
        }
        skip_ws(&mut i);
        if i < bytes.len() && bytes[i] == b':' {
            i += 1;
        }
        skip_ws(&mut i);
        if i >= bytes.len() {
            break;
        }
        let value = if bytes[i] == b'"' {
            i += 1;
            let vs = i;
            while i < bytes.len() && bytes[i] != b'"' {
                i += 1;
            }
            let v = String::from_utf8_lossy(&bytes[vs..i.min(bytes.len())]).into_owned();
            if i < bytes.len() {
                i += 1;
            }
            v
        } else {
            let vs = i;
            while i < bytes.len() && bytes[i] != b',' && bytes[i] != b'}' {
                i += 1;
            }
            String::from_utf8_lossy(&bytes[vs..i]).trim().to_string()
        };
        map.insert(key, value);
    }
    map
}

fn parse_command(line: &str) -> Option<AgentCommand> {
    let m = parse_flat_json(line);
    let op = m.get("op").map(|s| s.as_str()).unwrap_or("");
    let num = |k: &str, default: i64| -> i64 {
        m.get(k)
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(default)
    };
    match op {
        "state" => Some(AgentCommand::State),
        "step" => Some(AgentCommand::Step {
            frames: num("frames", 1).clamp(1, 100_000) as u32,
            buttons: num("buttons", 0).clamp(0, 0xffff) as u16,
            lx: num("lx", 128).clamp(0, 255) as u8,
            ly: num("ly", 128).clamp(0, 255) as u8,
            rx: num("rx", 128).clamp(0, 255) as u8,
            ry: num("ry", 128).clamp(0, 255) as u8,
        }),
        "mouse" => Some(AgentCommand::Mouse {
            x: m.get("x").and_then(|v| v.parse::<i16>().ok()),
            y: m.get("y").and_then(|v| v.parse::<i16>().ok()),
            buttons: m.get("buttons").and_then(|v| v.parse::<u8>().ok()),
            click_left: m.get("click").map(|v| v == "left").unwrap_or(false),
            click_right: m.get("click").map(|v| v == "right").unwrap_or(false),
            wheel: num("wheel", 0) as i32,
        }),
        "quit" => Some(AgentCommand::Quit),
        _ => None,
    }
}

fn escape_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(" "),
            c => out.push(c),
        }
    }
    out
}

fn item_json(item: voxide_agent::Item, names: &[String]) -> String {
    let name = if item.item == 0 {
        "air"
    } else {
        names
            .get(item.item as usize)
            .map(|s| s.as_str())
            .unwrap_or("")
    };
    format!(
        "{{\"id\":{},\"name\":\"{}\",\"count\":{},\"durability\":{}}}",
        item.item,
        escape_json(name),
        item.count,
        item.durability
    )
}

fn menu_name(menu: u8) -> &'static str {
    match menu {
        0 => "world",
        1 => "crafting",
        2 => "chest",
        3 => "furnace",
        4 => "options",
        5 => "inventory",
        6 => "dead",
        7 => "cheats",
        8 => "controls",
        _ => "other",
    }
}

pub fn state_json(
    snap: &Snapshot,
    names: &[String],
    mouse_pos: Option<(i16, i16)>,
    mouse_buttons: u8,
) -> String {
    let flags = snap.flags;
    let hotbar: Vec<String> = (0..9)
        .map(|i| item_json(snap.slots[i], names))
        .collect();
    let inv: Vec<String> = (0..voxide_agent::INV_SLOTS)
        .map(|i| item_json(snap.slots[i], names))
        .collect();
    let mouse = match mouse_pos {
        Some((x, y)) => format!(
            "{{\"x\":{},\"y\":{},\"buttons\":{}}}",
            x, y, mouse_buttons
        ),
        None => "null".to_string(),
    };
    format!(
        concat!(
            "{{\"type\":\"state\",\"frame\":{},\"in_world\":{},\"menu\":{},",
            "\"menu_name\":\"{}\",\"menu_sel\":{},",
            "\"player\":{{\"x\":{},\"y\":{},\"z\":{},\"bx\":{},\"by\":{},\"bz\":{},",
            "\"yaw\":{},\"pitch\":{},\"health\":{},\"food\":{},\"air\":{},",
            "\"on_ground\":{},\"fly\":{},\"sneaking\":{},\"sprinting\":{},",
            "\"creative\":{},\"peaceful\":{},\"selected\":{},\"xp\":{}}},",
            "\"world\":{{\"day\":{},\"dimension\":{}}},",
            "\"hotbar\":[{}],\"inventory\":[{}],",
            "\"ui\":{{\"page\":{},\"cur_x\":{},\"cur_y\":{},\"carry\":{},",
            "\"craft_col\":{},\"craft_tier\":{},\"opt_page\":{},\"opt_cursor\":{}}},",
            "\"mouse\":{}}}"
        ),
        snap.frame,
        snap.in_world,
        snap.menu,
        menu_name(snap.menu),
        snap.menu_sel,
        snap.px,
        snap.py,
        snap.pz,
        snap.bx,
        snap.by,
        snap.bz,
        snap.yaw,
        snap.pitch,
        snap.health,
        snap.food,
        snap.air,
        flags & 1 != 0,
        flags & 2 != 0,
        flags & 4 != 0,
        flags & 8 != 0,
        flags & 16 != 0,
        flags & 32 != 0,
        snap.selected,
        snap.xp,
        snap.day,
        snap.dimension,
        hotbar.join(","),
        inv.join(","),
        snap.page,
        snap.cur_x,
        snap.cur_y,
        item_json(snap.carry, names),
        snap.craft_col,
        snap.craft_tier,
        snap.opt_page,
        snap.opt_cursor,
        mouse
    )
}
