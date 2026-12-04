//! Owner admission, exact readings and cleanup retain their public failures.

use super::*;

#[test]
fn metadata_uses_a_model_key_when_the_native_library_supplies_no_label() {
    let rig = Rig::open("RIG_MODEL_DUMMY", &[]).unwrap();
    // SAFETY: this rig owns the non-null capability table; changes affect its stack copy.
    let mut caps = unsafe { *(*rig.pointer().unwrap()).caps };
    caps.mfg_name = ptr::null();
    caps.model_name = c"".as_ptr();
    caps.port_type = raw::RIG_PORT_SERIAL;
    caps.serial_handshake = u32::MAX;
    for (native, reported) in [
        (raw::RIG_PARITY_MARK, 3),
        (raw::RIG_PARITY_SPACE, 4),
        (u32::MAX, u32::MAX),
    ] {
        caps.serial_parity = native;
        let metadata = metadata_from_caps("RIG_MODEL_DUMMY", &caps);
        assert_eq!(metadata.label, "RIG_MODEL_DUMMY");
        let options = metadata.serial_options.unwrap();
        assert_eq!(options.parity, reported);
        assert_eq!(options.handshake, u32::MAX);
    }
    if let Some(unavailable) = model_names()
        .into_iter()
        .find(|name| model_metadata(name).is_err())
    {
        assert!(matches!(
            Rig::open(unavailable, &[]),
            Err(Error::UnknownModel)
        ));
    }
}

#[test]
fn frequency_and_transport_boundaries_reject_inexact_or_unbounded_values() {
    for value in [
        f64::NAN,
        f64::INFINITY,
        0.0,
        -1.0,
        (1_u64 << 53) as f64 + 2.0,
        1.5,
    ] {
        assert_eq!(integer_frequency(value), Err(Error::InvalidState));
    }
    for value in [1, 146_520_000, 1_u64 << 53] {
        assert_eq!(integer_frequency(value as f64), Ok(value));
    }
    for (name, value) in [
        ("timeout", "10001"),
        ("retry", "11"),
        ("timeout_retry", "101"),
        ("timeout_retry", "invalid"),
    ] {
        assert!(matches!(
            Rig::open("RIG_MODEL_DUMMY", &[(name, value)]),
            Err(Error::InvalidOption)
        ));
    }
    let mut rig = Rig::open("RIG_MODEL_DUMMY", &[]).unwrap();
    for value in [0, (1_u64 << 53) + 1] {
        assert_eq!(rig.set_frequency(value), Err(Error::InvalidState));
    }
    for (name, value) in [
        ("unknown-option", "1"),
        ("bad\0name", "1"),
        ("ptt_type", "bad\0value"),
    ] {
        assert_eq!(rig.option(name, value), Err(Error::InvalidOption));
    }
    assert_eq!(Error::Backend(-7).to_string(), "Backend(-7)");
    assert_eq!(status(-7), Err(Error::Backend(-7)));
    rig.close().unwrap();
    rig.close().unwrap();
}

#[test]
fn negative_native_cache_settings_preserve_the_original_failure() {
    assert!(matches!(
        Rig::open("RIG_MODEL_DUMMY", &[("cache_timeout", "-7")]),
        Err(Error::Backend(-7))
    ));
    let mut rig = Rig::open("RIG_MODEL_DUMMY", &[]).unwrap();
    rig.option("cache_timeout", "-9").unwrap();
    assert_eq!(rig.frequency(), Err(Error::Backend(-9)));
    rig.option("cache_timeout", "173").unwrap();
    assert_eq!(rig.fresh_read(|_| Ok(42)), Ok(42));
}

#[test]
fn physical_ptt_observations_reject_unknown_native_values() {
    assert_eq!(observed_ptt(raw::RIG_PTT_OFF), Ok(false));
    for value in [raw::RIG_PTT_ON, raw::RIG_PTT_ON_MIC, raw::RIG_PTT_ON_DATA] {
        assert_eq!(observed_ptt(value), Ok(true));
    }
    assert_eq!(observed_ptt(u32::MAX), Err(Error::InvalidState));
}

#[test]
fn transport_ptt_override_does_not_change_another_rigs_model_default() {
    fn selected(rig: &Rig) -> u32 {
        // SAFETY: this test only observes its own retained initialized port.
        unsafe {
            (*raw::rig_data_pointer(rig.pointer().unwrap(), raw::RIG_PTRX_PTTPORT)
                .cast::<raw::hamlib_port_t>())
            .type_
            .ptt
        }
    }
    let first = Rig::open("RIG_MODEL_DUMMY", &[]).unwrap();
    let baseline = selected(&first);
    let changed = if baseline == raw::RIG_PTT_NONE {
        "RIG"
    } else {
        "None"
    };
    let override_rig = Rig::open("RIG_MODEL_DUMMY", &[("ptt_type", changed)]).unwrap();
    assert_ne!(selected(&override_rig), baseline);
    let later = Rig::open("RIG_MODEL_DUMMY", &[]).unwrap();
    assert_eq!(selected(&later), baseline);
    assert_eq!(selected(&first), baseline);
}
