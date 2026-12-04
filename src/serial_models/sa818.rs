//! NiceRF SA818 group writes and RSSI, using the original module's UART protocol.
use super::{Error, PROTOCOL, REJECTED, Serial, Setting, SettingInfo, UNSUPPORTED};

const FM_WIDTHS: [i64; 2] = [12_500, 25_000];
const LEVEL_STEP: i64 = 125_000;
const DCS: &[i64] = &[
    0, 0o023, 0o025, 0o026, 0o031, 0o032, 0o043, 0o047, 0o051, 0o054, 0o065, 0o071, 0o072, 0o073,
    0o074, 0o114, 0o115, 0o116, 0o125, 0o131, 0o132, 0o134, 0o143, 0o152, 0o155, 0o156, 0o162,
    0o165, 0o172, 0o174, 0o205, 0o223, 0o226, 0o243, 0o244, 0o245, 0o246, 0o251, 0o252, 0o255,
    0o261, 0o263, 0o265, 0o271, 0o306, 0o311, 0o315, 0o331, 0o343, 0o346, 0o351, 0o364, 0o365,
    0o371, 0o411, 0o412, 0o413, 0o423, 0o431, 0o432, 0o445, 0o464, 0o465, 0o466, 0o503, 0o506,
    0o516, 0o532, 0o546, 0o565, 0o606, 0o612, 0o624, 0o627, 0o631, 0o632, 0o654, 0o662, 0o664,
    0o703, 0o712, 0o723, 0o731, 0o732, 0o734, 0o743, 0o754,
];

fn ctcss_tones() -> impl Iterator<Item = i64> {
    super::CTCSS
        .into_iter()
        .filter(|tone| !matches!(tone, 693 | 2065 | 2291 | 2541))
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Tone {
    None,
    Ctcss,
    Dcs(i64),
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct Subaudio {
    active: Tone,
    ctcss: i64,
    inverted: bool,
}

impl Default for Subaudio {
    fn default() -> Self {
        Self {
            active: Tone::None,
            ctcss: 885,
            inverted: false,
        }
    }
}

impl Subaudio {
    fn wire(self) -> String {
        match self.active {
            Tone::None => "0000".into(),
            Tone::Ctcss => {
                let index = ctcss_tones()
                    .position(|tone| tone == self.ctcss)
                    .expect("checked CTCSS");
                format!("{:04}", index + 1)
            }
            Tone::Dcs(code) => format!("{code:03o}{}", if self.inverted { 'I' } else { 'N' }),
        }
    }

    fn set(&mut self, setting: Setting, value: i64) -> Result<(), Error> {
        use Setting::*;
        match setting {
            TransmitCtcss | ReceiveCtcss if value == 0 => self.disable_ctcss(),
            TransmitCtcss | ReceiveCtcss if ctcss_tones().any(|tone| tone == value) => {
                self.ctcss = value;
            }
            TransmitToneEnabled | ReceiveToneEnabled if value == 0 => self.disable_ctcss(),
            TransmitToneEnabled | ReceiveToneEnabled if value == 1 => self.active = Tone::Ctcss,
            TransmitDcs | ReceiveDcs if value == 0 => {
                if matches!(self.active, Tone::Dcs(_)) {
                    self.active = Tone::None;
                }
            }
            TransmitDcs | ReceiveDcs if DCS.contains(&value) => self.active = Tone::Dcs(value),
            TransmitDcsInverted | ReceiveDcsInverted if matches!(value, 0 | 1) => {
                self.inverted = value == 1;
            }
            _ => return Err(Error::InvalidState),
        }
        Ok(())
    }

    fn disable_ctcss(&mut self) {
        if self.active == Tone::Ctcss {
            self.active = Tone::None;
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) struct Radio {
    band: (i64, i64),
    receive: Option<i64>,
    transmit: Option<i64>,
    offset: i64,
    bandwidth: i64,
    squelch: i64,
    tone: [Subaudio; 2],
}

impl Radio {
    pub fn new(band: (i64, i64)) -> Self {
        Self {
            band,
            receive: None,
            transmit: None,
            offset: 0,
            bandwidth: 25_000,
            squelch: 4,
            tone: [Subaudio::default(); 2],
        }
    }

    pub fn setup(
        serial: &mut Serial,
        filters: Option<[bool; 3]>,
        tail: Option<bool>,
    ) -> Result<(), Error> {
        serial.sa818_ack("AT+DMOCONNECT", b"+DMOCONNECT:")?;
        if let Some(filters) = filters {
            let [emphasis, high, low] = filters.map(|enabled| u8::from(!enabled));
            serial.sa818_ack(
                &format!("AT+SETFILTER={emphasis},{high},{low}"),
                b"+DMOSETFILTER:",
            )?;
        }
        if let Some(enabled) = tail {
            serial.sa818_ack(
                &format!("AT+SETTAIL={}", u8::from(enabled)),
                b"+DMOSETTAIL:",
            )?;
        }
        Ok(())
    }

    pub fn catalog(self) -> Vec<SettingInfo> {
        use Setting::*;
        let ctcss = std::iter::once(0).chain(ctcss_tones()).collect::<Vec<_>>();
        let max_offset = self.band.1 - self.band.0;
        let levels = (1..=8).map(|step| step * LEVEL_STEP).collect::<Vec<_>>();
        vec![
            ReceiveFrequency.info(false, true, self.band, vec![]),
            TransmitFrequency.info(false, true, self.band, vec![]),
            Mode.info(true, false, (1, 1), vec![1]),
            Bandwidth.info(false, true, (12_500, 25_000), FM_WIDTHS.to_vec()),
            Offset.info(false, true, (-max_offset, max_offset), vec![]),
            TransmitCtcss.info(false, true, (0, 2503), ctcss.clone()),
            ReceiveCtcss.info(false, true, (0, 2503), ctcss),
            TransmitDcs.info(false, true, (0, 0o754), DCS.to_vec()),
            ReceiveDcs.info(false, true, (0, 0o754), DCS.to_vec()),
            TransmitToneEnabled.info(false, true, (0, 1), vec![]),
            ReceiveToneEnabled.info(false, true, (0, 1), vec![]),
            TransmitDcsInverted.info(false, true, (0, 1), vec![]),
            ReceiveDcsInverted.info(false, true, (0, 1), vec![]),
            AfGain.info(false, true, (LEVEL_STEP, 1_000_000), levels.clone()),
            Squelch.info(
                false,
                true,
                (0, 1_000_000),
                std::iter::once(0).chain(levels).collect(),
            ),
            SignalStrength.info(true, false, (0, 255), vec![]),
        ]
    }

    pub fn get(serial: &mut Serial, setting: Setting) -> Result<i64, Error> {
        match setting {
            Setting::Mode => Ok(1), // Fixed FM property, not an EEPROM read.
            Setting::SignalStrength => {
                let mut reading = None;
                serial.exchange(b"RSSI?\r\n", b'\n', &mut |line| {
                    let line = line.strip_suffix(b"\r\n").ok_or(PROTOCOL)?;
                    let Some(value) = line
                        .strip_prefix(b"RSSI=")
                        .or_else(|| line.strip_prefix(b"RSSI:"))
                    else {
                        return Ok(false);
                    };
                    reading = Some(
                        std::str::from_utf8(value.trim_ascii())
                            .map_err(|_| PROTOCOL)?
                            .parse::<u8>()
                            .map_err(|_| PROTOCOL)?,
                    );
                    Ok(true)
                })?;
                reading.map(i64::from).ok_or(PROTOCOL)
            }
            _ => Err(UNSUPPORTED),
        }
    }

    pub fn set(&mut self, serial: &mut Serial, setting: Setting, value: i64) -> Result<(), Error> {
        use Setting::*;
        let mut next = *self;
        match setting {
            ReceiveFrequency => next.receive = Some(self.frequency(value)?),
            TransmitFrequency => next.transmit = Some(self.frequency(value)?),
            Offset
                if value >= self.band.0 - self.band.1
                    && value <= self.band.1 - self.band.0
                    && value % 100 == 0 =>
            {
                next.offset = value;
                next.transmit = None;
            }
            Bandwidth if FM_WIDTHS.contains(&value) => next.bandwidth = value,
            Squelch if (0..=1_000_000).contains(&value) && value % LEVEL_STEP == 0 => {
                next.squelch = value / LEVEL_STEP;
            }
            AfGain if (LEVEL_STEP..=1_000_000).contains(&value) && value % LEVEL_STEP == 0 => {
                return serial.sa818_ack(
                    &format!("AT+DMOSETVOLUME={}", value / LEVEL_STEP),
                    b"+DMOSETVOLUME:",
                );
            }
            TransmitCtcss | TransmitDcs | TransmitToneEnabled | TransmitDcsInverted => {
                next.tone[0].set(setting, value)?;
            }
            ReceiveCtcss | ReceiveDcs | ReceiveToneEnabled | ReceiveDcsInverted => {
                next.tone[1].set(setting, value)?;
            }
            Offset | Bandwidth | Squelch | AfGain => return Err(Error::InvalidState),
            _ => return Err(UNSUPPORTED),
        }
        // Retain the requested state only after its complete group is accepted.
        // Until a frequency is selected, no write guesses the previous EEPROM contents.
        let previous = self.group()?;
        let group = next.group()?;
        if let Some(command) = group.filter(|command| previous.as_ref() != Some(command)) {
            serial.sa818_ack(&command, b"+DMOSETGROUP:")?;
        }
        *self = next;
        Ok(())
    }

    fn frequency(self, value: i64) -> Result<i64, Error> {
        if (self.band.0..=self.band.1).contains(&value) && value % 100 == 0 {
            Ok(value)
        } else {
            Err(Error::InvalidState)
        }
    }

    fn group(self) -> Result<Option<String>, Error> {
        let Some(receive) = self.receive else {
            return Ok(None);
        };
        let transmit = self.frequency(self.transmit.unwrap_or(receive + self.offset))?;
        let mhz = |hz: i64| format!("{}.{:04}", hz / 1_000_000, hz % 1_000_000 / 100);
        let wide = u8::from(self.bandwidth == 25_000);
        let [tx_tone, rx_tone] = self.tone.map(Subaudio::wire);
        Ok(Some(format!(
            "AT+DMOSETGROUP={wide},{},{},{tx_tone},{},{rx_tone}",
            mhz(transmit),
            mhz(receive),
            self.squelch
        )))
    }
}

impl Serial {
    fn sa818_ack(&mut self, command: &str, prefix: &[u8]) -> Result<(), Error> {
        self.exchange(format!("{command}\r\n").as_bytes(), b'\n', &mut |line| {
            let line = line.strip_suffix(b"\r\n").ok_or(PROTOCOL)?;
            let Some(status) = line.strip_prefix(prefix) else {
                return Ok(false);
            };
            match status.trim_ascii() {
                b"0" => Ok(true),
                b"1" => Err(REJECTED),
                _ => Err(PROTOCOL),
            }
        })
    }
}

#[cfg(test)]
#[cfg_attr(coverage, coverage(off))]
mod tests;
