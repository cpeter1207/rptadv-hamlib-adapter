//! One thread-owned RIG handle, with only frontend lifecycle serialized globally.

use crate::raw;
use std::{
    ffi::{CStr, CString},
    ptr::{self, NonNull},
    sync::{Mutex, Once},
};

include!(concat!(env!("OUT_DIR"), "/models.rs"));

// Hamlib frontend registration and the opened-rig list are process-global.
// Only lifecycle operations use this lock; ordinary per-rig I/O and every
// audio callback remain independent. Lifecycle may include bounded open I/O.
static FRONTEND: Mutex<()> = Mutex::new(());
static INIT: Once = Once::new();

/// Adapter failure without a secret-bearing configuration string.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Model is not one of the installed header's symbolic names.
    UnknownModel,
    /// Name/value cannot be represented by the C configuration contract.
    InvalidOption,
    /// Returned native data cannot be represented accurately.
    InvalidState,
    /// Another thread attempted to use this physical owner's handle.
    WrongThread,
    /// Original Hamlib result, including truncation or unavailable operations.
    Backend(i32),
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{self:?}")
    }
}
impl std::error::Error for Error {}

/// Enumerate installed symbolic names; numeric model values remain private.
pub fn model_names() -> Vec<&'static str> {
    MODELS
        .iter()
        .filter(|(_, value)| *value != 0)
        .map(|(name, _)| *name)
        .collect()
}

// Every caller holds FRONTEND. Preloading once avoids asking a family to
// re-register if a header exposes a model that this build omits.
fn initialize_frontend() {
    // SAFETY: both calls operate only on Hamlib's process-wide state under its owner lock.
    INIT.call_once(|| unsafe {
        raw::rig_set_debug(raw::RIG_DEBUG_NONE);
        raw::rig_load_all_backends();
    });
}

/// Fixed-width serial metadata returned by the optional ABI-1 catalog query.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ModelSerialOptions {
    pub(crate) minimum_baud: u32,
    pub(crate) maximum_baud: u32,
    pub(crate) flags: u32,
    pub(crate) default_baud: u32,
    pub(crate) data_bits: u32,
    pub(crate) stop_bits: u32,
    pub(crate) parity: u32,
    pub(crate) handshake: u32,
}

pub(crate) const SERIAL_EDITABLE_FRAMING: u32 = 1;
pub(crate) const SERIAL_XCAT_OPTIONS: u32 = 2;
pub(crate) const SERIAL_SA818_OPTIONS: u32 = 4;

/// Model controls known before opening a device.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ModelControls {
    pub(crate) modes: u64,
    pub(crate) flags: u64,
}

pub(crate) struct ModelMetadata {
    pub(crate) controls: ModelControls,
    pub(crate) serial_options: Option<ModelSerialOptions>,
    pub(crate) label: String,
}

pub(crate) fn model_metadata(name: &str) -> Result<ModelMetadata, Error> {
    let id = MODELS
        .iter()
        .find(|(model, _)| *model == name)
        .map(|(_, id)| *id)
        .ok_or(Error::UnknownModel)?;
    let _guard = FRONTEND
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    initialize_frontend();
    // SAFETY: the startup registration retains static capabilities under FRONTEND.
    let caps = unsafe { raw::rig_get_caps(id).as_ref() }.ok_or(Error::UnknownModel)?;
    Ok(metadata_from_caps(name, caps))
}

fn metadata_from_caps(name: &str, caps: &raw::rig_caps) -> ModelMetadata {
    let label = [caps.mfg_name, caps.model_name]
        .into_iter()
        .filter_map(|value| {
            // SAFETY: a compiled non-null capability label is a library-owned C string.
            (!value.is_null())
                .then(|| unsafe { CStr::from_ptr(value) }.to_str().ok())
                .flatten()
        })
        .filter(|label| !label.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let native_modes = [
        &caps.rx_range_list1,
        &caps.rx_range_list2,
        &caps.rx_range_list3,
        &caps.rx_range_list4,
        &caps.rx_range_list5,
        &caps.tx_range_list1,
        &caps.tx_range_list2,
        &caps.tx_range_list3,
        &caps.tx_range_list4,
        &caps.tx_range_list5,
    ]
    .into_iter()
    .flat_map(|ranges| ranges.iter())
    .fold(0, |bits, range| bits | range.modes);
    let modes = (1..=12)
        .filter(|mode| {
            crate::catalog::native_mode(*mode).is_ok_and(|mode| native_modes & mode != 0)
        })
        .fold(0, |bits, mode| bits | (1 << mode));
    // SAFETY: parsing these immutable names does not open a physical rig.
    let (power, strength) = unsafe {
        (
            raw::rig_parse_level(c"RFPOWER".as_ptr()),
            raw::rig_parse_level(c"RAWSTR".as_ptr()),
        )
    };
    let flags = [
        caps.set_freq.is_some(),
        caps.set_mode.is_some(),
        caps.set_rptr_offs.is_some() || caps.set_split_freq.is_some(),
        caps.set_ctcss_tone.is_some(),
        caps.set_ctcss_sql.is_some(),
        caps.set_dcs_code.is_some(),
        caps.set_dcs_sql.is_some(),
        caps.set_level.is_some() && caps.has_set_level & power != 0,
        caps.set_channel.is_some() || caps.set_mem.is_some(),
        caps.get_level.is_some() && caps.has_get_level & strength != 0,
        caps.scan.is_some() && caps.scan_ops != 0,
        caps.set_ptt.is_some(),
    ]
    .into_iter()
    .enumerate()
    .fold(0, |bits, (bit, available)| {
        bits | (u64::from(available) << bit)
    });
    ModelMetadata {
        controls: ModelControls { modes, flags },
        serial_options: (caps.port_type == raw::RIG_PORT_SERIAL).then(|| {
            let maximum_baud = u32::try_from(caps.serial_rate_max).unwrap_or(0);
            ModelSerialOptions {
                minimum_baud: u32::try_from(caps.serial_rate_min).unwrap_or(0),
                maximum_baud,
                flags: SERIAL_EDITABLE_FRAMING,
                default_baud: maximum_baud,
                data_bits: u32::try_from(caps.serial_data_bits).unwrap_or(u32::MAX),
                stop_bits: u32::try_from(caps.serial_stop_bits).unwrap_or(u32::MAX),
                parity: match caps.serial_parity {
                    raw::RIG_PARITY_NONE => 0,
                    raw::RIG_PARITY_ODD => 1,
                    raw::RIG_PARITY_EVEN => 2,
                    raw::RIG_PARITY_MARK => 3,
                    raw::RIG_PARITY_SPACE => 4,
                    _ => u32::MAX,
                },
                handshake: match caps.serial_handshake {
                    raw::RIG_HANDSHAKE_NONE => 0,
                    raw::RIG_HANDSHAKE_XONXOFF => 1,
                    raw::RIG_HANDSHAKE_HARDWARE => 2,
                    _ => u32::MAX,
                },
            }
        }),
        label: if label.is_empty() { name.into() } else { label },
    }
}

pub(crate) fn status(result: i32) -> Result<(), Error> {
    if result == 0 {
        Ok(())
    } else {
        Err(Error::Backend(result))
    }
}

/// Reject native readings that cannot be represented as exact positive hertz.
pub(crate) fn integer_frequency(frequency: f64) -> Result<u64, Error> {
    if !frequency.is_finite()
        || frequency <= 0.0
        || frequency > (1_u64 << 53) as f64
        || frequency.fract() != 0.0
    {
        return Err(Error::InvalidState);
    }
    Ok(frequency as u64)
}

/// Only Hamlib's documented PTT observations can confirm the physical state.
fn observed_ptt(value: raw::ptt_t) -> Result<bool, Error> {
    match value {
        raw::RIG_PTT_OFF => Ok(false),
        raw::RIG_PTT_ON | raw::RIG_PTT_ON_MIC | raw::RIG_PTT_ON_DATA => Ok(true),
        _ => Err(Error::InvalidState),
    }
}

/// Owned Hamlib rig, created, used and closed by one non-audio worker.
pub struct Rig {
    handle: Option<NonNull<raw::RIG>>,
    // Hamlib frontend options mutate caps->ptt_type. Own a copy so transport
    // setup cannot change another rig's defaults; retain it through cleanup.
    _capabilities: Box<raw::rig_caps>,
    // Native identity avoids installing a Rust TLS destructor whose code might
    // be unloaded after the final rig closes but before this worker exits.
    owner: libc::pthread_t,
    opened: bool,
    owns_ptt: bool,
    pub(crate) model: u32,
    transport_budget_ms: u64,
}

impl Rig {
    /// Configure a named model using the library's supported transport options.
    pub fn open(model: &str, options: &[(&str, &str)]) -> Result<Self, Error> {
        let mut timeout = 500_u64;
        let mut retries = 2_u64;
        let mut read_retries = 0_u64;
        for (name, value) in options {
            match *name {
                "timeout" => timeout = value.parse().map_err(|_| Error::InvalidOption)?,
                "retry" => retries = value.parse().map_err(|_| Error::InvalidOption)?,
                "timeout_retry" => {
                    read_retries = value.parse().map_err(|_| Error::InvalidOption)?
                }
                _ => (),
            }
        }
        if !(1..=10_000).contains(&timeout) || retries > 10 || read_retries > 100 {
            return Err(Error::InvalidOption);
        }
        let id = MODELS
            .iter()
            .find(|(name, value)| *name == model && *value != 0)
            .map(|(_, value)| *value)
            .ok_or(Error::UnknownModel)?;
        let (handle, capabilities) = {
            let _guard = FRONTEND
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            initialize_frontend();
            // SAFETY: the frontend lock covers registration and initialization.
            if unsafe { raw::rig_get_caps(id) }.is_null() {
                return Err(Error::UnknownModel);
            }
            let handle = NonNull::new(unsafe { raw::rig_init(id) }).ok_or(Error::UnknownModel)?;
            // SAFETY: rig_init succeeded with a registered model and its complete
            // caps. Metadata pointers are library-owned; the copied record lives
            // until after this rig's cleanup. No native handle is shared yet.
            let mut capabilities = Box::new(unsafe { *(*handle.as_ptr()).caps });
            unsafe { (*handle.as_ptr()).caps = ptr::from_mut(&mut *capabilities) };
            (handle, capabilities)
        };
        let mut rig = Self {
            handle: Some(handle),
            _capabilities: capabilities,
            // SAFETY: pthread_self returns this live native owner's identity.
            owner: unsafe { libc::pthread_self() },
            opened: false,
            owns_ptt: false,
            model: id,
            transport_budget_ms: timeout * (retries + 1) * (read_retries + 1),
        };
        let timeout = timeout.to_string();
        let retries = retries.to_string();
        let read_retries = read_retries.to_string();
        let transport = [
            ("timeout", timeout.as_str()),
            ("retry", retries.as_str()),
            ("timeout_retry", read_retries.as_str()),
        ];
        for (name, value) in transport.into_iter().chain(
            options
                .iter()
                .copied()
                .filter(|(name, _)| !matches!(*name, "timeout" | "retry" | "timeout_retry")),
        ) {
            rig.option(name, value)?;
        }
        // This adapter's existing owner performs every poll. Hamlib otherwise
        // starts a background poller at open which also overwrites cache policy.
        // Disable its unsolicited/network workers before any can be started.
        // SAFETY: only this setup owner retains the unopened rig and its cache.
        let cache_timeout =
            unsafe { raw::rig_get_cache_timeout_ms(handle.as_ptr(), raw::HAMLIB_CACHE_ALL) };
        if cache_timeout < 0 {
            return Err(Error::Backend(cache_timeout));
        }
        for (name, value) in [
            ("poll_interval", "0"),
            ("async", "0"),
            ("multicast_data_addr", "0.0.0.0"),
            ("multicast_cmd_addr", "0.0.0.0"),
        ] {
            rig.option(name, value)?;
        }
        // SAFETY: setting poll_interval also changes this live rig's cache;
        // preserve the caller/default policy without creating another owner.
        status(unsafe {
            raw::rig_set_cache_timeout_ms(handle.as_ptr(), raw::HAMLIB_CACHE_ALL, cache_timeout)
        })?;
        // SAFETY: the current owner exclusively retains the configured handle.
        let result = {
            let _guard = FRONTEND
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            unsafe { raw::rig_open(handle.as_ptr()) }
        };
        if result != 0 {
            // SAFETY: close any partially opened transport, retaining the original error.
            let _guard = FRONTEND
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let _ = unsafe { raw::rig_close(handle.as_ptr()) };
            return Err(Error::Backend(result));
        }
        rig.opened = true;
        // Network open may import the server's timeout. Reapply the explicitly
        // configured transport policy to this handle after capability negotiation.
        for (name, value) in transport {
            rig.option(name, value)?;
        }
        Ok(rig)
    }

    /// Apply a frontend option on its sole owner before transport use.
    fn option(&self, name: &str, value: &str) -> Result<(), Error> {
        let handle = self.pointer()?;
        let name = CString::new(name).map_err(|_| Error::InvalidOption)?;
        let value = CString::new(value).map_err(|_| Error::InvalidOption)?;
        // SAFETY: the owner retains its rig and both NUL-terminated strings.
        let token = unsafe { raw::rig_token_lookup(handle, name.as_ptr()) };
        if token == 0 {
            return Err(Error::InvalidOption);
        }
        // SAFETY: the token belongs to this rig and value lives through return.
        status(unsafe { raw::rig_set_conf(handle, token, value.as_ptr()) })
    }

    /// Configured timeout times attempts for one transport exchange. A complete
    /// CAT operation may perform multiple exchanges; this is not a cancellation timer.
    pub fn transport_budget_ms(&self) -> u64 {
        self.transport_budget_ms
    }

    pub(crate) fn pointer(&self) -> Result<*mut raw::RIG, Error> {
        // SAFETY: the recorded owner is the still-retained creating pthread.
        if unsafe { libc::pthread_equal(libc::pthread_self(), self.owner) } == 0 {
            return Err(Error::WrongThread);
        }
        self.handle.map(NonNull::as_ptr).ok_or(Error::InvalidState)
    }

    /// Query the physical backend rather than Hamlib's recent setter cache.
    /// Cache policy belongs to this rig and is restored even on a read error.
    pub(crate) fn fresh_read<T>(
        &mut self,
        read: impl FnOnce(&mut Self) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let handle = self.pointer()?;
        // SAFETY: only this owner accesses the retained rig and its cache policy.
        let previous = unsafe { raw::rig_get_cache_timeout_ms(handle, raw::HAMLIB_CACHE_ALL) };
        if previous < 0 {
            return Err(Error::Backend(previous));
        }
        // SAFETY: zero disables this rig's frontend cache for the following read.
        status(unsafe { raw::rig_set_cache_timeout_ms(handle, raw::HAMLIB_CACHE_ALL, 0) })?;
        let result = read(self);
        // SAFETY: the read does not destroy the rig; restore its original policy.
        let restored = status(unsafe {
            raw::rig_set_cache_timeout_ms(handle, raw::HAMLIB_CACHE_ALL, previous)
        });
        result.and_then(|value| restored.map(|()| value))
    }

    /// Set integer-hertz frequency on the currently selected receive VFO.
    pub fn set_frequency(&mut self, hertz: u64) -> Result<(), Error> {
        if hertz == 0 || hertz > (1_u64 << 53) {
            return Err(Error::InvalidState);
        }
        let handle = self.pointer()?;
        // SAFETY: this worker is the sole API user; hertz is exactly representable.
        status(unsafe { raw::rig_set_freq(handle, raw::RPTADV_VFO_CURRENT, hertz as f64) })
    }

    /// Read integer-hertz receive frequency without silently truncating a native value.
    pub fn frequency(&mut self) -> Result<u64, Error> {
        self.fresh_read(Self::frequency_native)
    }

    fn frequency_native(&mut self) -> Result<u64, Error> {
        let handle = self.pointer()?;
        let mut frequency = 0.0;
        // SAFETY: the owner provides a complete writable frequency result.
        status(unsafe { raw::rig_get_freq(handle, raw::RPTADV_VFO_CURRENT, &mut frequency) })?;
        integer_frequency(frequency)
    }

    /// Apply PTT only when this adapter is its explicitly selected source.
    pub fn set_ptt(&mut self, keyed: bool) -> Result<(), Error> {
        let handle = self.pointer()?;
        self.owns_ptt = true;
        // SAFETY: the unique owner supplies a valid enum and current VFO.
        status(unsafe {
            raw::rig_set_ptt(
                handle,
                raw::RPTADV_VFO_CURRENT,
                if keyed {
                    raw::RIG_PTT_ON
                } else {
                    raw::RIG_PTT_OFF
                },
            )
        })
    }

    /// Return the rig's PTT observation, not a cached key intent.
    pub fn ptt(&mut self) -> Result<bool, Error> {
        if !self.ptt_observable()? {
            return Err(Error::InvalidState);
        }
        self.fresh_read(Self::ptt_native)
    }

    fn ptt_native(&mut self) -> Result<bool, Error> {
        let handle = self.pointer()?;
        let mut keyed = raw::RIG_PTT_OFF;
        // SAFETY: the current owner supplies the writable native enum.
        status(unsafe { raw::rig_get_ptt(handle, raw::RPTADV_VFO_CURRENT, &mut keyed) })?;
        observed_ptt(keyed)
    }

    /// Stop this adapter's PTT, close transport, then release frontend state.
    pub fn close(&mut self) -> Result<(), Error> {
        if self.handle.is_none() {
            return Ok(());
        }
        let handle = self.pointer()?;
        let mut result = Ok(());
        if self.opened {
            if self.owns_ptt {
                result = self.set_ptt(false);
            }
            // SAFETY: this is the sole owner closing its opened transport.
            let closed = {
                let _guard = FRONTEND
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                status(unsafe { raw::rig_close(handle) })
            };
            result = result.and(closed);
        }
        self.opened = false;
        self.handle = None;
        let _guard = FRONTEND
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // SAFETY: transport is closed and the live frontend handle is consumed once.
        result.and(status(unsafe { raw::rig_cleanup(handle) }))
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

#[cfg(test)]
#[cfg_attr(coverage, coverage(off))]
mod tests;
