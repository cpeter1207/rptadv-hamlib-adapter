//! Model-specific CAT operations verified against AllStarLink's rig handlers.
//! The adapter owns the serial device. Station hardware still owns PTT and COS.

use crate::{
    Coverage, Error, ModelSerialOptions, Setting, SettingInfo,
    rig::{ModelControls, ModelMetadata, SERIAL_SA818_OPTIONS, SERIAL_XCAT_OPTIONS},
};
use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
    time::{Duration, Instant},
};

mod sa818;

pub(crate) const NAMES: &[&str] = &[
    "RIG_MODEL_SA818U",
    "RIG_MODEL_SA818V",
    "RIG_MODEL_TM271",
    "RIG_MODEL_TMG707",
    "RIG_MODEL_XCAT",
];
pub(crate) const UNSUPPORTED: Error = Error::Backend(-4);
const TIMEOUT: Error = Error::Backend(-5);
const IO: Error = Error::Backend(-6);
const PROTOCOL: Error = Error::Backend(-8);
const REJECTED: Error = Error::Backend(-9);

const VHF: (i64, i64) = (144_000_000, 147_999_999);
const UHF: (i64, i64) = (430_000_000, 449_999_999);
const CTCSS: [i64; 42] = [
    670, 693, 719, 744, 770, 797, 825, 854, 885, 915, 948, 974, 1000, 1035, 1072, 1109, 1148, 1188,
    1230, 1273, 1318, 1365, 1413, 1462, 1514, 1567, 1622, 1679, 1738, 1799, 1862, 1928, 2035, 2065,
    2107, 2181, 2257, 2291, 2336, 2418, 2503, 2541,
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Model {
    Tm271,
    TmG707,
    Xcat,
    Sa818U,
    Sa818V,
}

impl Model {
    fn parse(name: &str) -> Option<Self> {
        match name {
            "RIG_MODEL_TM271" => Some(Self::Tm271),
            "RIG_MODEL_TMG707" => Some(Self::TmG707),
            "RIG_MODEL_XCAT" => Some(Self::Xcat),
            "RIG_MODEL_SA818U" => Some(Self::Sa818U),
            "RIG_MODEL_SA818V" => Some(Self::Sa818V),
            _ => None,
        }
    }

    fn default_baud(self) -> u32 {
        match self {
            Self::Tm271 | Self::TmG707 | Self::Sa818U | Self::Sa818V => 9600,
            Self::Xcat => 19200,
        }
    }

    fn sa818(self) -> bool {
        matches!(self, Self::Sa818U | Self::Sa818V)
    }

    fn tones(self) -> impl Iterator<Item = (usize, i64)> {
        CTCSS
            .into_iter()
            .enumerate()
            .filter(move |&(_, tone)| match self {
                Self::Tm271 => tone != 2541,
                Self::TmG707 => !matches!(tone, 693 | 2065 | 2291 | 2541),
                Self::Xcat => true,
                Self::Sa818U | Self::Sa818V => false,
            })
            .enumerate()
            .map(move |(index, (original, tone))| {
                (
                    if self == Self::TmG707 {
                        index + if original == 0 { 1 } else { 2 }
                    } else {
                        index
                    },
                    tone,
                )
            })
    }
}

pub(crate) fn model_metadata(name: &str) -> Option<ModelMetadata> {
    let model = Model::parse(name)?;
    let (label, flags) = match model {
        Model::Tm271 => ("Kenwood TM-271", 0),
        Model::TmG707 => ("Kenwood TM-G707", 0),
        Model::Xcat => ("Motorola Syntor X (Xcat)", SERIAL_XCAT_OPTIONS),
        Model::Sa818U => ("NiceRF SA818-U (UHF)", SERIAL_SA818_OPTIONS),
        Model::Sa818V => ("NiceRF SA818-V (VHF)", SERIAL_SA818_OPTIONS),
    };
    Some(ModelMetadata {
        label: label.into(),
        controls: ModelControls {
            modes: 1 << 1,
            flags: match model {
                Model::Tm271 => (1 << 0) | (1 << 2) | (1 << 3),
                Model::TmG707 | Model::Xcat => (1 << 0) | (1 << 2) | (1 << 3) | (1 << 4),
                Model::Sa818U | Model::Sa818V => {
                    (1 << 0) | (1 << 2) | (1 << 3) | (1 << 4) | (1 << 5) | (1 << 6) | (1 << 9)
                }
            },
        },
        serial_options: Some(ModelSerialOptions {
            minimum_baud: if model.sa818() { 9600 } else { 2400 },
            maximum_baud: if model.sa818() { 9600 } else { 115200 },
            flags,
            default_baud: model.default_baud(),
            data_bits: 8,
            stop_bits: 1,
            parity: 0,
            handshake: 0,
        }),
    })
}

struct Serial {
    file: File,
    timeout: Duration,
    retries: u32,
    read_retries: u32,
}

impl Serial {
    fn open(
        path: &str,
        speed: libc::speed_t,
        timeout: u32,
        retries: u32,
        read_retries: u32,
    ) -> Result<Self, Error> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY)
            .open(path)
            .map_err(|_| IO)?;
        let fd = file.as_raw_fd();
        // SAFETY: tcgetattr initializes the live TTY's termios record before use.
        let mut settings = unsafe { std::mem::zeroed::<libc::termios>() };
        if unsafe { libc::tcgetattr(fd, &mut settings) } != 0 {
            return Err(IO);
        }
        // SAFETY: settings and the live descriptor remain valid throughout configuration.
        unsafe {
            libc::cfmakeraw(&mut settings);
            settings.c_iflag &= !(libc::IXON | libc::IXOFF | libc::IXANY);
            settings.c_cflag &= !(libc::CRTSCTS | libc::CSTOPB);
            settings.c_cflag |= libc::CLOCAL | libc::CREAD;
            if libc::cfsetispeed(&mut settings, speed) != 0
                || libc::cfsetospeed(&mut settings, speed) != 0
                || libc::tcsetattr(fd, libc::TCSANOW, &settings) != 0
            {
                return Err(IO);
            }
        }
        Ok(Self {
            file,
            timeout: Duration::from_millis(timeout.into()),
            retries,
            read_retries,
        })
    }

    fn wait(&self, events: i16, deadline: Instant) -> Result<(), Error> {
        let mut poll = libc::pollfd {
            fd: self.file.as_raw_fd(),
            events,
            revents: 0,
        };
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(TIMEOUT);
            }
            // SAFETY: poll receives one initialized file-descriptor record.
            let ready = unsafe { libc::poll(&mut poll, 1, remaining.as_millis().max(1) as i32) };
            if ready > 0 {
                return if poll.revents & events != 0 {
                    Ok(())
                } else {
                    Err(IO)
                };
            }
            if ready == 0 {
                return Err(TIMEOUT);
            }
            if io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
                return Err(IO);
            }
        }
    }

    fn exchange(
        &mut self,
        bytes: &[u8],
        delimiter: u8,
        mut accept: impl FnMut(&[u8]) -> Result<bool, Error>,
    ) -> Result<(), Error> {
        for sent in 0..=self.retries {
            // SAFETY: the file is an open TTY and only this owner accesses it.
            if unsafe { libc::tcflush(self.file.as_raw_fd(), libc::TCIFLUSH) } != 0 {
                return Err(IO);
            }
            let mut remaining = bytes;
            let deadline = Instant::now() + self.timeout * (1 + self.read_retries);
            while !remaining.is_empty() {
                self.wait(libc::POLLOUT, deadline)?;
                match self.file.write(remaining) {
                    Ok(0) => return Err(IO),
                    Ok(count) => remaining = &remaining[count..],
                    Err(error) if temporary(&error) => {}
                    Err(_) => return Err(IO),
                }
            }
            match self.reply(delimiter, deadline, &mut accept) {
                Err(error) if error == TIMEOUT && sent < self.retries => {}
                result => return result,
            }
        }
        Err(TIMEOUT)
    }

    fn reply(
        &mut self,
        delimiter: u8,
        deadline: Instant,
        accept: &mut impl FnMut(&[u8]) -> Result<bool, Error>,
    ) -> Result<(), Error> {
        let mut frame = Vec::with_capacity(64);
        let mut input = [0u8; 64];
        loop {
            self.wait(libc::POLLIN, deadline)?;
            let count = match self.file.read(&mut input) {
                Ok(0) => return Err(IO),
                Ok(count) => count,
                Err(error) if temporary(&error) => continue,
                Err(_) => return Err(IO),
            };
            for &byte in &input[..count] {
                if frame.len() == 256 {
                    return Err(PROTOCOL);
                }
                frame.push(byte);
                if byte == delimiter {
                    if accept(&frame)? {
                        return Ok(());
                    }
                    frame.clear();
                }
            }
        }
    }

    fn kenwood(&mut self, command: &str) -> Result<(), Error> {
        let prefix = command.split_once(' ').ok_or(PROTOCOL)?.0.as_bytes();
        self.exchange(command.as_bytes(), b'\r', |frame| {
            let frame = frame.strip_suffix(b"\r").ok_or(PROTOCOL)?;
            if matches!(frame, b"?" | b"N") {
                return Err(REJECTED);
            }
            Ok(frame
                .strip_prefix(prefix)
                .is_some_and(|rest| rest.is_empty() || rest[0] == b' '))
        })
    }

    fn civ(&mut self, address: u8, command: &[u8]) -> Result<(), Error> {
        let mut request = vec![0xfe, 0xfe, address, 0xe0];
        request.extend_from_slice(command);
        request.push(0xfd);
        self.exchange(&request, 0xfd, |frame| match frame {
            [0xfe, 0xfe, 0xe0, from, code @ (0xfb | 0xfa), 0xfd] if *from == address => {
                if *code == 0xfb {
                    Ok(true)
                } else {
                    Err(REJECTED)
                }
            }
            _ => Ok(false),
        })
    }
}

fn temporary(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
    )
}

#[derive(Clone, Copy)]
struct Tuning {
    receive: i64,
    offset: i64,
    tone: [i64; 2],
    enabled: [bool; 2],
}

pub(crate) struct SerialRig {
    model: Model,
    serial: Option<Serial>,
    owner: libc::pthread_t,
    address: u8,
    bands: Vec<(i64, i64)>,
    tuning: Tuning,
    sa818: Option<sa818::Radio>,
}

impl SerialRig {
    pub(crate) fn open(name: &str, options: &[(&str, &str)]) -> Result<Self, Error> {
        let model = Model::parse(name).ok_or(Error::UnknownModel)?;
        let default_baud = model.default_baud().to_string();
        let mut rate = default_baud.as_str();
        let mut path = None;
        let mut band = None;
        let mut address = 0x20;
        let mut filters = None;
        let mut tail = None;
        let mut timeout = 500;
        let mut retries = 2;
        let mut read_retries = 0;
        let invalid = |_| Error::InvalidOption;
        for &(key, value) in options {
            match (key, value) {
                ("rig_pathname", value) => path = Some(value),
                ("serial_speed", value) => rate = value,
                ("xcat_band", value) if model == Model::Xcat => band = Some(value),
                ("sa818_filters", value) if model.sa818() => filters = Some(sa818_filters(value)?),
                ("sa818_tail_tone", value) if model.sa818() => tail = Some(sa818_toggle(value)?),
                ("civaddr", value) if model == Model::Xcat => {
                    address = if let Some(hex) = value.strip_prefix("0x") {
                        u8::from_str_radix(hex, 16).map_err(invalid)?
                    } else {
                        value.parse().map_err(invalid)?
                    };
                }
                ("timeout", value) => timeout = value.parse().map_err(invalid)?,
                ("retry", value) => retries = value.parse().map_err(invalid)?,
                ("timeout_retry", value) => read_retries = value.parse().map_err(invalid)?,
                ("data_bits", "8")
                | ("stop_bits", "1")
                | ("serial_parity", "None")
                | ("serial_handshake", "None")
                | ("ptt_type", "None" | "NONE") => (),
                _ => return Err(Error::InvalidOption),
            }
        }
        if !(1..=10_000).contains(&timeout)
            || retries > 10
            || read_retries > 100
            || matches!(address, 0 | 0xe0 | 0xfa..=0xff)
        {
            return Err(Error::InvalidOption);
        }
        if model.sa818() && rate != "9600" {
            return Err(Error::InvalidOption);
        }
        let speed = match rate {
            "2400" => libc::B2400,
            "4800" => libc::B4800,
            "9600" => libc::B9600,
            "19200" => libc::B19200,
            "38400" => libc::B38400,
            "57600" => libc::B57600,
            "115200" => libc::B115200,
            _ => return Err(Error::InvalidOption),
        };
        let bands = match (model, band) {
            (Model::Tm271, None) => vec![VHF],
            (Model::TmG707, None) => vec![VHF, UHF],
            (Model::Sa818U, None) => vec![(400_000_000, 480_000_000)],
            (Model::Sa818V, None) => vec![(134_000_000, 174_000_000)],
            (Model::Xcat, Some("10m")) => vec![(28_000_000, 29_699_999)],
            (Model::Xcat, Some("6m")) => vec![(50_000_000, 53_999_999)],
            (Model::Xcat, Some("2m")) => vec![VHF],
            (Model::Xcat, Some("70cm")) => vec![(420_000_000, 449_999_999)],
            _ => return Err(Error::InvalidOption),
        };
        let mut serial = Serial::open(
            path.ok_or(Error::InvalidOption)?,
            speed,
            timeout,
            retries,
            read_retries,
        )?;
        let sa818 = if model.sa818() {
            sa818::Radio::setup(&mut serial, filters, tail)?;
            Some(sa818::Radio::new(bands[0]))
        } else {
            None
        };
        Ok(Self {
            model,
            serial: Some(serial),
            sa818,
            // SAFETY: pthread_self identifies this live physical owner.
            owner: unsafe { libc::pthread_self() },
            address,
            bands,
            tuning: Tuning {
                receive: 0,
                offset: 0,
                tone: [885; 2],
                enabled: [false; 2],
            },
        })
    }

    pub(crate) fn check_owner(&self) -> Result<(), Error> {
        // SAFETY: the opaque contract requires the original live owner.
        if unsafe { libc::pthread_equal(libc::pthread_self(), self.owner) } == 0 {
            return Err(Error::WrongThread);
        }
        Ok(())
    }

    pub(crate) fn close(&mut self) -> Result<(), Error> {
        self.serial.take();
        Ok(())
    }

    pub(crate) fn budget(&self) -> Result<u64, Error> {
        let serial = self.serial.as_ref().ok_or(Error::InvalidState)?;
        Ok(serial.timeout.as_millis() as u64
            * u64::from(1 + serial.retries)
            * u64::from(1 + serial.read_retries))
    }

    pub(crate) fn coverage(&self) -> Vec<Coverage> {
        self.bands
            .iter()
            .map(|&(min, max)| Coverage {
                minimum_hz: min as u64,
                maximum_hz: max as u64,
                modes: 1 << 1,
                minimum_power_mw: -1,
                maximum_power_mw: -1,
            })
            .collect()
    }

    pub(crate) fn catalog(&self) -> Vec<SettingInfo> {
        if let Some(radio) = self.sa818 {
            return radio.catalog();
        }
        use Setting::*;
        let tones: Vec<_> = std::iter::once(0)
            .chain(self.model.tones().map(|(_, tone)| tone))
            .collect();
        let receive = (
            self.bands.first().expect("model has bands").0,
            self.bands.last().expect("model has bands").1,
        );
        let mut settings = vec![
            ReceiveFrequency.info(false, true, receive, Vec::new()),
            Mode.info(true, true, (1, 1), vec![1]),
            Bandwidth.info(false, true, (0, 0), Vec::new()),
            Offset.info(false, true, (-29_950_000, 29_950_000), Vec::new()),
            TransmitCtcss.info(false, true, (0, 2541), tones.clone()),
            TransmitToneEnabled.info(false, true, (0, 1), Vec::new()),
        ];
        if self.model != Model::Tm271 {
            settings.extend([
                ReceiveCtcss.info(false, true, (0, 2541), tones),
                ReceiveToneEnabled.info(false, true, (0, 1), Vec::new()),
            ]);
        }
        settings
    }

    pub(crate) fn get(&mut self, setting: Setting) -> Result<i64, Error> {
        let serial = self.serial.as_mut().ok_or(Error::InvalidState)?;
        if self.sa818.is_some() {
            return sa818::Radio::get(serial, setting);
        }
        match setting {
            Setting::Mode => Ok(1),
            _ => Err(UNSUPPORTED),
        }
    }

    pub(crate) fn set_mode_width(&mut self, mode: i64, width: u32) -> Result<(), Error> {
        if mode == 1 && width != 0 {
            if let Some(radio) = &mut self.sa818 {
                let serial = self.serial.as_mut().ok_or(Error::InvalidState)?;
                return radio.set(serial, Setting::Bandwidth, width.into());
            }
        }
        self.serial.as_ref().ok_or(Error::InvalidState)?;
        if mode == 1 && width == 0 {
            Ok(())
        } else {
            Err(Error::InvalidState)
        }
    }

    pub(crate) fn set(&mut self, setting: Setting, value: i64) -> Result<(), Error> {
        if let Some(radio) = &mut self.sa818 {
            let serial = self.serial.as_mut().ok_or(Error::InvalidState)?;
            return radio.set(serial, setting, value);
        }
        use Setting::*;
        let mut next = self.tuning;
        let previous = self.tuning;
        match setting {
            Mode => return self.set_mode_width(value, 0),
            Bandwidth => {
                return self
                    .set_mode_width(1, u32::try_from(value).map_err(|_| Error::InvalidState)?);
            }
            ReceiveFrequency => next.receive = value,
            Offset if (-29_950_000..=29_950_000).contains(&value) => next.offset = value,
            Offset => return Err(Error::InvalidState),
            TransmitCtcss | ReceiveCtcss
                if self.model != Model::Tm271 || setting == TransmitCtcss =>
            {
                let side = usize::from(setting == ReceiveCtcss);
                if value == 0 {
                    next.enabled[side] = false;
                } else if self.model.tones().any(|(_, tone)| tone == value) {
                    next.tone[side] = value;
                } else {
                    return Err(Error::InvalidState);
                }
            }
            TransmitToneEnabled | ReceiveToneEnabled
                if self.model != Model::Tm271 || setting == TransmitToneEnabled =>
            {
                let side = usize::from(setting == ReceiveToneEnabled);
                next.enabled[side] = match value {
                    0 => false,
                    1 => true,
                    _ => return Err(Error::InvalidState),
                };
            }
            _ => return Err(UNSUPPORTED),
        }
        let serial = self.serial.as_mut().ok_or(Error::InvalidState)?;
        let valid = self.bands.iter().any(|&(min, max)| {
            let range = min..=max;
            range.contains(&next.receive) && range.contains(&(next.receive + next.offset))
        });
        if !valid || (next.receive % 5_000 != 0 && next.receive % 6_250 != 0) {
            return Err(Error::InvalidState);
        }
        let tuning = matches!(setting, ReceiveFrequency | Offset);
        let tones = [0, 1].map(|side| {
            if next.enabled[side] {
                next.tone[side]
            } else {
                0
            }
        });
        let prior_tones = [0, 1].map(|side| {
            if previous.enabled[side] {
                previous.tone[side]
            } else {
                0
            }
        });
        if self.model == Model::Xcat {
            let addr = self.address;
            if tuning {
                serial.civ(addr, &[0x08, 1])?;
                let magnitude = (next.offset.unsigned_abs() as u32).to_le_bytes();
                let [a, b, c, d] = magnitude;
                serial.civ(addr, &[0xaa, 0x06, a, b, c, d])?;
                let side = match next.offset.signum() {
                    -1 => 0x11,
                    0 => 0x10,
                    _ => 0x12,
                };
                serial.civ(addr, &[0x0f, side])?;
                let mut frequency = [0x05, 0, 0, 0, 0, 0];
                for (place, byte) in frequency[1..].iter_mut().enumerate() {
                    *byte = decimal_byte(next.receive / 100_i64.pow(place as u32));
                }
                serial.civ(addr, &frequency)?;
            }
            for (side, tone) in tones.into_iter().enumerate() {
                if tone != prior_tones[side]
                    || matches!(
                        (setting, side),
                        (TransmitToneEnabled, 0) | (ReceiveToneEnabled, 1)
                    )
                    || matches!((setting, side), (TransmitCtcss, 0) | (ReceiveCtcss, 1))
                        && (tone != 0 || value == 0)
                {
                    serial.civ(
                        addr,
                        &[
                            0x1b,
                            side as u8,
                            decimal_byte(tone / 100),
                            decimal_byte(tone),
                        ],
                    )?;
                }
            }
        } else if tuning
            || tones != prior_tones
            || matches!(setting, TransmitToneEnabled | ReceiveToneEnabled)
            || matches!(setting, TransmitCtcss) && (tones[0] != 0 || value == 0)
            || matches!(setting, ReceiveCtcss) && (tones[1] != 0 || value == 0)
        {
            let codes = next.tone.map(|tone| {
                self.model
                    .tones()
                    .find(|(_, value)| *value == tone)
                    .expect("validated model tone")
                    .0
            });
            let direction = match next.offset.signum() {
                -1 => 2,
                0 => 0,
                _ => 1,
            };
            let magnitude = next.offset.unsigned_abs();
            let transmit = u8::from(next.enabled[0]);
            let receive = u8::from(next.enabled[1]);
            let step = u8::from(next.receive % 5000 != 0);
            let hz = next.receive;
            if self.model == Model::Tm271 {
                serial.kenwood("VM 0\r")?;
                serial.kenwood(&format!(
                    "VF {hz:010},{step},{direction},0,{transmit},0,0,{:02},00,000,{magnitude:08},0,0\r", codes[0]
                ))?;
            } else {
                let (vfo, band) = if hz >= UHF.0 { (6, 5) } else { (2, 2) };
                serial.kenwood("VMC 0,0\r")?;
                serial.kenwood(&format!(
                    "VW {vfo},{hz:011},{step},{direction},0,{transmit},{receive},,{:02},,{:02},{magnitude:09}\r",
                    codes[0], codes[1]
                ))?;
                serial.kenwood(&format!("RBN {band}\r"))?;
            }
        }
        self.tuning = next;
        Ok(())
    }
}

fn decimal_byte(value: i64) -> u8 {
    let tens = ((value / 10) % 10) as u8;
    let ones = (value % 10) as u8;
    (tens << 4) | ones
}

fn sa818_toggle(value: &str) -> Result<bool, Error> {
    match value {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => Err(Error::InvalidOption),
    }
}

fn sa818_filters(value: &str) -> Result<[bool; 3], Error> {
    let mut parts = value.split(',');
    let options = std::array::from_fn(|_| {
        parts
            .next()
            .ok_or(Error::InvalidOption)
            .and_then(sa818_toggle)
    });
    if parts.next().is_some() {
        return Err(Error::InvalidOption);
    }
    let [emphasis, high_pass, low_pass] = options;
    Ok([emphasis?, high_pass?, low_pass?])
}
