//! Exercise the public C boundary with the installed library's dummy radio.

use super::*;

fn span(value: &str) -> StringSpan {
    StringSpan {
        data: value.as_ptr(),
        size: value.len(),
    }
}

fn config() -> Config {
    Config {
        struct_size: mem::size_of::<Config>(),
        abi_version: 1,
        reserved: 0,
        model: span("RIG_MODEL_DUMMY"),
        options: ptr::null(),
        option_count: 0,
        timeout_ms: 100,
        retries: 1,
        timeout_retries: 0,
        reserved2: 0,
    }
}

fn bad<T>() -> *mut T {
    ptr::without_provenance_mut(1)
}

#[test]
fn c_admission_rejects_invalid_records_before_reading_them() {
    // SAFETY: rejected pointers are null/misaligned; other records live through each call.
    unsafe {
        let api = &*rptadv_hamlib_api_v1();
        assert_eq!(api.struct_size, mem::size_of::<Api>());
        assert_eq!((api.abi_version, api.reserved), (1, 0));
        let mut output = ptr::null_mut();
        for pointer in [ptr::null(), bad::<Config>().cast_const()] {
            assert_eq!((api.open)(pointer, &mut output), -1003);
        }
        for pointer in [ptr::null_mut(), bad::<*mut c_void>()] {
            assert_eq!((api.open)(&config(), pointer), -1003);
        }
        for field in 0..4 {
            let mut value = config();
            match field {
                0 => value.struct_size -= 1,
                1 => value.abi_version = 2,
                2 => value.reserved = 1,
                _ => value.reserved2 = 1,
            }
            assert_eq!((api.open)(&value, &mut output), -1003);
            assert!(output.is_null());
        }
        for (pointer, count) in [
            (ptr::null(), 1),
            (bad::<OptionRecord>().cast_const(), 1),
            (ptr::null(), usize::MAX),
        ] {
            let mut value = config();
            value.options = pointer;
            value.option_count = count;
            assert_eq!((api.open)(&value, &mut output), -1003);
        }
        for name in ["timeout", "retry", "timeout_retry"] {
            let record = OptionRecord {
                name: span(name),
                value: span("1"),
            };
            let mut value = config();
            value.options = &record;
            value.option_count = 1;
            assert_eq!((api.open)(&value, &mut output), -1002);
        }
        let invalid_utf8 = [255];
        for (input, expected) in [
            (span(""), -1001),
            (span("RIG_MODEL_MISSING"), -1001),
            (
                StringSpan {
                    data: ptr::null(),
                    size: 1,
                },
                -1003,
            ),
            (
                StringSpan {
                    data: ptr::null(),
                    size: usize::MAX,
                },
                -1003,
            ),
            (
                StringSpan {
                    data: invalid_utf8.as_ptr(),
                    size: 1,
                },
                -1002,
            ),
        ] {
            let mut value = config();
            value.model = input;
            assert_eq!((api.open)(&value, &mut output), expected);
        }
        assert_eq!(code(Err(Error::Backend(-91))), -91);
        let mut model = span("");
        assert!((api.model_count)() > 100);
        assert_eq!((api.model_name)(0, &mut model), 0);
        assert!(!model.input().unwrap().is_empty());
        assert_eq!((api.model_name)((api.model_count)(), &mut model), 1);
        assert_eq!((api.model_name)(0, ptr::null_mut()), -1003);
        assert_eq!((api.model_name)(0, bad()), -1003);
        for context in [ptr::null_mut(), bad::<Rig>().cast()] {
            let mut value = 0;
            let mut budget = 0;
            let mut power = 0;
            let mut entry: SettingRecord = mem::zeroed();
            entry.struct_size = mem::size_of::<SettingRecord>();
            let mut range: RangeRecord = mem::zeroed();
            range.struct_size = mem::size_of::<RangeRecord>();
            assert_eq!((api.close)(context), -1003);
            assert_eq!((api.setting)(context, 0, &mut entry), -1003);
            assert_eq!((api.choice)(context, 3, 0, &mut value), -1003);
            assert_eq!((api.get)(context, 1, &mut value), -1003);
            assert_eq!((api.set)(context, 1, 146_520_000), -1003);
            assert_eq!((api.transport_budget_ms)(context, &mut budget), -1003);
            assert_eq!((api.range)(context, 0, 0, &mut range), -1003);
            assert_eq!((api.set_mode_width)(context, 3, 2400), -1003);
            assert_eq!((api.set_split_vfos)(context, 1, 1, 2), -1003);
            assert_eq!((api.set_power_mw)(context, 1000, 146_520_000, 1), -1003);
            assert_eq!((api.set_split_mode_width)(context, 3, 2400), -1003);
            assert_eq!(
                (api.get_power_mw)(context, 146_520_000, 1, &mut power),
                -1003
            );
            (api.destroy)(context);
        }
    }
}

#[test]
fn c_dummy_owner_copies_capabilities_and_operates_through_every_entry() {
    // SAFETY: the creating thread owns the handle; all spans and outputs are live.
    unsafe {
        let api = &*rptadv_hamlib_api_v1();
        let record = OptionRecord {
            name: span("ptt_type"),
            value: span("RIG"),
        };
        let mut cfg = config();
        cfg.options = &record;
        cfg.option_count = 1;
        let mut context = ptr::null_mut();
        assert_eq!((api.open)(&cfg, &mut context), 0);
        assert!(!context.is_null());
        let mut value = 0;
        let mut budget = 0;
        let mut power = 0;
        assert_eq!((api.transport_budget_ms)(context, &mut budget), 0);
        assert_eq!(budget, 200);
        assert_eq!((api.set)(context, 1, 146_520_000), 0);
        assert_eq!((api.get)(context, 1, &mut value), 0);
        assert_eq!(value, 146_520_000);
        assert_eq!((api.set)(context, u32::MAX, 1), -1003);
        assert_eq!((api.get)(context, u32::MAX, &mut value), -1003);
        assert_eq!((api.set_mode_width)(context, 3, 2400), 0);
        assert_eq!((api.set_split_vfos)(context, 1, 1, 2), 0);
        assert_eq!((api.set_split_vfos)(context, 1, 2, 2), -1003);
        assert_eq!((api.set_power_mw)(context, 5000, 146_520_000, 1), 0);
        assert_eq!((api.set_split_mode_width)(context, 3, 2400), 0);
        assert_eq!((api.get_power_mw)(context, 146_520_000, 3, &mut power), 0);
        assert!(power > 0);
        let mut entry: SettingRecord = mem::zeroed();
        assert_eq!((api.setting)(context, 0, &mut entry), -1003);
        entry.struct_size = mem::size_of::<SettingRecord>();
        assert_eq!((api.setting)(context, usize::MAX, &mut entry), 1);
        let mut found_choices = false;
        for index in 0..100 {
            let status = (api.setting)(context, index, &mut entry);
            if status == 1 {
                break;
            }
            assert_eq!(status, 0);
            assert!(!entry.name.input().unwrap().is_empty());
            assert_eq!(entry.reserved, 0);
            assert_eq!(
                (api.choice)(context, entry.selector, entry.choice_count, &mut value),
                1
            );
            if entry.choice_count > 0 {
                assert_eq!((api.choice)(context, entry.selector, 0, &mut value), 0);
                found_choices = true;
            }
        }
        assert!(found_choices);
        assert_eq!((api.choice)(context, u32::MAX, 0, &mut value), -1003);
        // A radio may omit optional controls. Such selectors must not acquire
        // fabricated choices merely because the selector itself is recognized.
        let handle = owner(context).unwrap().stock().unwrap().pointer().unwrap();
        let state = &mut *crate::raw::rig_data_pointer(handle, crate::raw::RIG_PTRX_STATE)
            .cast::<crate::raw::rig_state>();
        state.has_get_func = 0;
        state.has_set_func = 0;
        assert_eq!(
            (api.choice)(context, Setting::Tuner as u32, 0, &mut value),
            -1003
        );
        let mut range: RangeRecord = mem::zeroed();
        assert_eq!((api.range)(context, 0, 0, &mut range), -1003);
        range.struct_size = mem::size_of::<RangeRecord>();
        for transmit in [0, 1] {
            assert_eq!((api.range)(context, transmit, 0, &mut range), 0);
            assert!(range.maximum_hz > range.minimum_hz);
            assert_eq!((api.range)(context, transmit, usize::MAX, &mut range), 1);
        }
        assert_eq!((api.range)(context, 2, 0, &mut range), -1003);
        assert_eq!((api.setting)(context, 0, ptr::null_mut()), -1003);
        assert_eq!((api.choice)(context, 3, 0, ptr::null_mut()), -1003);
        assert_eq!((api.get)(context, 1, ptr::null_mut()), -1003);
        assert_eq!((api.transport_budget_ms)(context, ptr::null_mut()), -1003);
        assert_eq!((api.get_power_mw)(context, 1, 1, ptr::null_mut()), -1003);
        assert_eq!((api.range)(context, 0, 0, ptr::null_mut()), -1003);
        let address = context as usize;
        assert_eq!(
            std::thread::spawn(move || (api.close)(address as *mut c_void))
                .join()
                .unwrap(),
            -1004
        );
        assert_eq!((api.close)(context), 0);
        assert_eq!((api.get)(context, 1, &mut value), -1003);
        (api.destroy)(context);
    }
}

#[test]
fn supplemental_models_are_visible_through_the_versioned_catalog() {
    let mut registered = vec!["RIG_MODEL_DUMMY", "RIG_MODEL_XCAT"];
    registered.extend(
        serial_models::NAMES
            .iter()
            .copied()
            .filter(|name| *name != "RIG_MODEL_XCAT"),
    );
    assert_eq!(
        with_supplemental_models(vec!["RIG_MODEL_DUMMY", "RIG_MODEL_XCAT"]),
        registered
    );
    let mut names = std::collections::BTreeMap::new();
    for at in 0..model_count() {
        let mut model = span("");
        let mut label = span("");
        let mut options = mem::MaybeUninit::<ModelSerialOptions>::uninit();
        let mut controls = ModelControls { modes: 0, flags: 0 };
        // Drive inventory for every model as the console does. Extra header aliases
        // without a registered backend can be unknown.
        let serial = rptadv_hamlib_model_uses_serial_v1(at);
        assert!(serial == -1001 || matches!(serial, 0 | 1));
        // SAFETY: supplies storage for the immutable model label.
        let name_status = unsafe { rptadv_hamlib_model_display_name_v1(at, &mut label) };
        assert_eq!(name_status, if serial < 0 { serial } else { 0 });
        // SAFETY: both output pointers are complete and correctly aligned.
        unsafe {
            assert_eq!(
                rptadv_hamlib_model_serial_options_v1(at, options.as_mut_ptr()),
                if serial < 0 { serial } else { 1 - serial }
            );
            assert_eq!(
                rptadv_hamlib_model_controls_v1(at, &mut controls),
                name_status
            );
        }
        // SAFETY: supplies storage for the immutable catalog name.
        assert_eq!(unsafe { model_name(at, &mut model) }, 0);
        assert!(
            names
                .insert(unsafe { model.input() }.unwrap(), at)
                .is_none()
        );
    }
    for (expected, serial, label) in [
        ("RIG_MODEL_DUMMY", 0, "Dummy"),
        ("RIG_MODEL_NETRIGCTL", 0, "NET rigctl"),
        ("RIG_MODEL_SA818U", 1, "NiceRF SA818-U (UHF)"),
        ("RIG_MODEL_SA818V", 1, "NiceRF SA818-V (VHF)"),
        ("RIG_MODEL_TMV71", 1, "Kenwood TM-V71"),
        ("RIG_MODEL_TM271", 1, "Kenwood TM-271"),
        ("RIG_MODEL_TMG707", 1, "Kenwood TM-G707"),
        ("RIG_MODEL_XCAT", 1, "Motorola Syntor X (Xcat)"),
    ] {
        let at = *names
            .get(expected)
            .unwrap_or_else(|| panic!("{expected} missing from model catalog"));
        assert_eq!(rptadv_hamlib_model_uses_serial_v1(at), serial, "{expected}");
        let mut output = span("");
        // SAFETY: output is a complete writable span.
        assert_eq!(
            unsafe { rptadv_hamlib_model_display_name_v1(at, &mut output) },
            0
        );
        assert!(
            unsafe { output.input() }.unwrap().contains(label),
            "{expected}"
        );
    }
    let mut controls = ModelControls { modes: 0, flags: 0 };
    // SAFETY: output is a complete writable controls record.
    assert_eq!(
        unsafe { rptadv_hamlib_model_controls_v1(names["RIG_MODEL_SA818U"], &mut controls) },
        0
    );
    assert_eq!(controls.modes, 1 << 1);
    assert_eq!(
        controls.flags,
        (1 << 0) | (1 << 2) | (1 << 3) | (1 << 4) | (1 << 5) | (1 << 6) | (1 << 9)
    );
    assert_eq!(rptadv_hamlib_model_uses_serial_v1(model_count()), -1003);
    // SAFETY: null output is rejected, while other pointers supply complete records.
    unsafe {
        let mut name = span("");
        let mut options = mem::MaybeUninit::<ModelSerialOptions>::uninit();
        let end = model_count();
        assert_eq!(
            rptadv_hamlib_model_display_name_v1(0, ptr::null_mut()),
            -1003
        );
        assert_eq!(rptadv_hamlib_model_display_name_v1(end, &mut name), 1);
        assert_eq!(
            rptadv_hamlib_model_serial_options_v1(0, ptr::null_mut()),
            -1003
        );
        assert_eq!(
            rptadv_hamlib_model_serial_options_v1(end, options.as_mut_ptr()),
            1
        );
        assert_eq!(rptadv_hamlib_model_controls_v1(0, ptr::null_mut()), -1003);
        assert_eq!(rptadv_hamlib_model_controls_v1(end, &mut controls), 1);
        for (model, bounds, baud, flags) in [
            ("RIG_MODEL_TM271", (2400, 115200), 9600, 0),
            (
                "RIG_MODEL_XCAT",
                (2400, 115200),
                19200,
                crate::rig::SERIAL_XCAT_OPTIONS,
            ),
            (
                "RIG_MODEL_SA818V",
                (9600, 9600),
                9600,
                crate::rig::SERIAL_SA818_OPTIONS,
            ),
        ] {
            assert_eq!(
                rptadv_hamlib_model_serial_options_v1(names[model], options.as_mut_ptr()),
                0
            );
            let options = options.assume_init_read();
            assert_eq!((options.minimum_baud, options.maximum_baud), bounds);
            assert_eq!((options.default_baud, options.flags), (baud, flags));
            assert_eq!(
                (
                    options.data_bits,
                    options.stop_bits,
                    options.parity,
                    options.handshake
                ),
                (8, 1, 0, 0)
            );
        }
    }
}

#[test]
fn supplemental_serial_settings_reject_invalid_options_before_opening_a_device() {
    type Case = (&'static str, &'static [(&'static str, &'static str)], i32);
    let non_terminal = "/dev/null";
    let cases: &[Case] = &[
        ("RIG_MODEL_TM271", &[], -6),
        ("RIG_MODEL_TM271", &[("serial_speed", "2400")], -6),
        ("RIG_MODEL_TM271", &[("serial_speed", "4800")], -6),
        ("RIG_MODEL_TM271", &[("serial_speed", "38400")], -6),
        ("RIG_MODEL_TM271", &[("serial_speed", "57600")], -6),
        ("RIG_MODEL_TM271", &[("serial_speed", "115200")], -6),
        ("RIG_MODEL_TM271", &[("serial_speed", "12345")], -1002),
        ("RIG_MODEL_TM271", &[("xcat_band", "2m")], -1002),
        ("RIG_MODEL_TM271", &[("sa818_filters", "off,on,off")], -1002),
        ("RIG_MODEL_TM271", &[("sa818_tail_tone", "off")], -1002),
        ("RIG_MODEL_TM271", &[("civaddr", "0x20")], -1002),
        ("RIG_MODEL_TM271", &[("data_bits", "7")], -1002),
        ("RIG_MODEL_TM271", &[("ptt_type", "RTS")], -1002),
        ("RIG_MODEL_XCAT", &[], -1002),
        (
            "RIG_MODEL_XCAT",
            &[("xcat_band", "10m"), ("civaddr", "42")],
            -6,
        ),
        (
            "RIG_MODEL_XCAT",
            &[("xcat_band", "6m"), ("civaddr", "0x2a")],
            -6,
        ),
        (
            "RIG_MODEL_XCAT",
            &[("xcat_band", "70cm"), ("civaddr", "0x20")],
            -6,
        ),
        ("RIG_MODEL_XCAT", &[("xcat_band", "15m")], -1002),
        ("RIG_MODEL_XCAT", &[("civaddr", "octal")], -1002),
        ("RIG_MODEL_XCAT", &[("civaddr", "0xzz")], -1002),
        ("RIG_MODEL_XCAT", &[("civaddr", "0x00")], -1002),
        ("RIG_MODEL_XCAT", &[("civaddr", "0xe0")], -1002),
        ("RIG_MODEL_XCAT", &[("civaddr", "250")], -1002),
        ("RIG_MODEL_SA818V", &[], -6),
        ("RIG_MODEL_SA818V", &[("serial_speed", "19200")], -1002),
        ("RIG_MODEL_SA818V", &[("sa818_filters", "off,on")], -1002),
        (
            "RIG_MODEL_SA818V",
            &[("sa818_filters", "off,on,on,on")],
            -1002,
        ),
        ("RIG_MODEL_SA818V", &[("sa818_tail_tone", "enabled")], -1002),
    ];
    for &(model, options, expected) in cases {
        let records = std::iter::once(("rig_pathname", non_terminal))
            .chain(options.iter().copied())
            .map(|(name, value)| OptionRecord {
                name: span(name),
                value: span(value),
            })
            .collect::<Vec<_>>();
        let mut request = config();
        request.model = span(model);
        request.options = records.as_ptr();
        request.option_count = records.len();
        let mut output = ptr::null_mut();
        // SAFETY: the option records and output live through the call.
        assert_eq!(
            unsafe { open(&request, &mut output) },
            expected,
            "{model} {options:?}"
        );
        assert!(output.is_null());
    }
    for (timeout, retries, reads) in [(0, 0, 0), (10001, 0, 0), (100, 11, 0), (100, 0, 101)] {
        let mut request = config();
        request.model = span("RIG_MODEL_TM271");
        request.timeout_ms = timeout;
        request.retries = retries;
        request.timeout_retries = reads;
        let mut output = ptr::null_mut();
        // SAFETY: the request and output are complete, and no device is supplied.
        assert_eq!(
            unsafe { open(&request, &mut output) },
            -1002,
            "{timeout}/{retries}/{reads}"
        );
        assert!(output.is_null());
    }
}

#[test]
fn supplemental_fm_controls_follow_model_wire_transcripts() {
    use std::{
        fs::File,
        io::{Read, Write},
        os::fd::{AsRawFd, FromRawFd},
    };

    fn exercise(
        model: &str,
        options: &[(&str, &str)],
        transcript: &[(&[u8], &[u8])],
        operations: &[(u32, i64, i32)],
    ) {
        let mut master = -1;
        let mut slave = -1;
        let mut name = [0; 128];
        // SAFETY: openpty receives writable descriptors and a sufficiently large device-name array.
        assert_eq!(
            unsafe {
                libc::openpty(
                    &mut master,
                    &mut slave,
                    name.as_mut_ptr(),
                    ptr::null(),
                    ptr::null(),
                )
            },
            0
        );
        // SAFETY: openpty returned two owned descriptors and a terminated name.
        let (mut master, _slave, path) = unsafe {
            (
                File::from_raw_fd(master),
                File::from_raw_fd(slave),
                std::ffi::CStr::from_ptr(name.as_ptr()),
            )
        };
        let records = std::iter::once(("rig_pathname", path.to_str().unwrap()))
            .chain(options.iter().copied())
            .map(|(name, value)| OptionRecord {
                name: span(name),
                value: span(value),
            })
            .collect::<Vec<_>>();
        let mut init = config();
        init.model = span(model);
        init.options = records.as_ptr();
        init.option_count = records.len();

        std::thread::scope(|scope| {
            let radio = scope.spawn(move || {
                for &(expected, reply) in transcript {
                    let mut bytes = vec![0; expected.len()];
                    let mut poll = libc::pollfd {
                        fd: master.as_raw_fd(),
                        events: libc::POLLIN,
                        revents: 0,
                    };
                    // SAFETY: poll receives one valid PTY record and bounded wait.
                    assert_eq!(unsafe { libc::poll(&mut poll, 1, 2000) }, 1);
                    master.read_exact(&mut bytes).unwrap();
                    assert_eq!(bytes, expected, "{model} command");
                    master.write_all(reply).unwrap();
                }
                master
            });
            let mut context = ptr::null_mut();
            // SAFETY: config is live and all calls use this owner thread.
            unsafe {
                let opened = open(&init, &mut context);
                assert_eq!(opened, 0, "{model} open");
                assert_eq!(set_mode_width(context, 1, 0), 0);
                if model == "RIG_MODEL_SA818U" {
                    assert_eq!(set_mode_width(context, 1, 25_000), 0);
                } else if model != "RIG_MODEL_SA818V" {
                    assert_eq!(set(context, 3, 1), 0);
                }
                assert_eq!(set_mode_width(context, 0, 0), -1003);
                let mut limits: RangeRecord = mem::zeroed();
                limits.struct_size = mem::size_of::<RangeRecord>();
                assert_eq!(range(context, 0, 0, &mut limits), 0);
                assert!(limits.maximum_hz > limits.minimum_hz);
                assert_eq!(
                    (
                        limits.modes,
                        limits.minimum_power_mw,
                        limits.maximum_power_mw
                    ),
                    (2, -1, -1)
                );
                let mut info: SettingRecord = mem::zeroed();
                info.struct_size = mem::size_of::<SettingRecord>();
                assert_eq!(setting(context, 0, &mut info), 0);
                assert_eq!((info.selector, info.access), (1, 2));
                assert_eq!(set_split_mode_width(context, 1, 0), -4);
                let mut budget = 0;
                assert_eq!(transport_budget_ms(context, &mut budget), 0);
                assert_eq!(budget, 200);
                let address = context as usize;
                assert_eq!(
                    std::thread::spawn(move || close(address as *mut c_void))
                        .join()
                        .unwrap(),
                    -1004
                );
                for &(selector, value, expected) in operations {
                    assert_eq!(
                        set(context, selector, value),
                        expected,
                        "{model} setting {selector}"
                    );
                }
                let mut observed = 0;
                assert_eq!(get(context, 3, &mut observed), 0);
                assert_eq!(observed, 1);
                assert_ne!(get(context, 1, &mut observed), 0);
                if model == "RIG_MODEL_SA818U" {
                    assert_eq!(get(context, 112, &mut observed), 0);
                    assert_eq!(observed, 128);
                    assert_eq!(get(context, 112, &mut observed), 0);
                    assert_eq!(observed, 255);
                    for _ in 0..3 {
                        assert_eq!(get(context, 112, &mut observed), -8);
                    }
                    assert_eq!(get(context, 20, &mut observed), -4);
                }
                assert_eq!(close(context), 0);
                assert_eq!(transport_budget_ms(context, &mut budget), -1003);
                assert_eq!(get(context, 3, &mut observed), -1003);
                destroy(context);
            }
            radio.join().unwrap();
        });
    }

    exercise(
        "RIG_MODEL_TM271",
        &[],
        &[
            (b"VM 0\r", b""),
            (b"VM 0\r", b""),
            (b"VM 0\r", b"VM\r"),
            (
                b"VF 0146520000,0,0,0,0,0,0,08,00,000,00000000,0,0\r",
                b"VF\r",
            ),
            (b"VM 0\r", b"VM\r"),
            (
                b"VF 0146520000,0,2,0,0,0,0,08,00,000,00600000,0,0\r",
                b"VF\r",
            ),
        ],
        &[
            (1, 445_950_000, -1003),
            (1, 146_520_000, -5),
            (1, 146_520_000, 0),
            (8, -600_000, 0),
            (8, -5_000_000, -1003),
            (13, 885, -4),
            (17, 1, -4),
            (20, 1, -4),
        ],
    );

    exercise(
        "RIG_MODEL_TMG707",
        &[],
        &[
            (b"VMC 0,0\r", b"VMCgarbage\rVMC 0,0\r"),
            (b"VW 6,00445975000,0,0,0,0,0,,09,,09,000000000\r", b"VW\r"),
            (b"RBN 5\r", b"RBN\r"),
            (b"VMC 0,0\r", b"VMC\r"),
            (b"VW 6,00445975000,0,0,0,0,1,,09,,09,000000000\r", b"VW\r"),
            (b"RBN 5\r", b"RBN\r"),
            (b"VMC 0,0\r", b"?\r"),
            (b"VMC 0,0\r", b"VMC\r"),
            (b"VW 2,00146506250,1,0,0,0,1,,09,,09,000000000\r", b"VW\r"),
            (b"RBN 2\r", b"RBN\r"),
            (b"VMC 0,0\r", b"VMC\r"),
            (b"VW 2,00146506250,1,1,0,0,1,,09,,09,000600000\r", b"VW\r"),
            (b"RBN 2\r", b"RBN\r"),
            (b"VMC 0,0\r", b"VMC\r"),
            (b"VW 2,00146506250,1,1,0,0,1,,09,,09,000600000\r", b"VW\r"),
            (b"RBN 2\r", b"RBN\r"),
            (b"VMC 0,0\r", b"VMC\r"),
            (b"VW 2,00146506250,1,1,0,0,0,,09,,09,000600000\r", b"VW\r"),
            (b"RBN 2\r", b"RBN\r"),
        ],
        &[
            (1, 445_975_000, 0),
            (13, 885, 0),
            (17, 1, 0),
            (1, 146_506_250, -9),
            (1, 146_506_250, 0),
            (8, 600_000, 0),
            (8, 30_000_000, -1003),
            (1, 146_506_251, -1003),
            (4, -1, -1003),
            (4, 12_500, -1003),
            (17, 2, -1003),
            (13, 885, 0),
            (17, 0, 0),
        ],
    );

    exercise(
        "RIG_MODEL_XCAT",
        &[("xcat_band", "2m")],
        &[
            (
                b"\xfe\xfe\x20\xe0\x08\x01\xfd",
                b"\xfe\xfe\x20\xe0\x08\x01\xfd\xfe\xfe\xe0\x21\xfb\xfd\xfe\xfe\xe0\x20\xfb\xfd",
            ),
            (
                b"\xfe\xfe\x20\xe0\xaa\x06\x00\x00\x00\x00\xfd",
                b"\xfe\xfe\xe0\x20\xfb\xfd",
            ),
            (b"\xfe\xfe\x20\xe0\x0f\x10\xfd", b"\xfe\xfe\xe0\x20\xfb\xfd"),
            (
                b"\xfe\xfe\x20\xe0\x05\x00\x00\x52\x46\x01\xfd",
                b"\xfe\xfe\xe0\x20\xfb\xfd",
            ),
            (
                b"\xfe\xfe\x20\xe0\x1b\x00\x08\x85\xfd",
                b"\xfe\xfe\xe0\x20\xfb\xfd",
            ),
            (
                b"\xfe\xfe\x20\xe0\x08\x01\xfd",
                b"\xfe\xfe\xe0\x21\xfa\xfd\xfe\xfe\xe0\x20\xfa\xfd",
            ),
            (b"\xfe\xfe\x20\xe0\x08\x01\xfd", b"\xfe\xfe\xe0\x20\xfb\xfd"),
            (
                b"\xfe\xfe\x20\xe0\xaa\x06\xc0\x27\x09\x00\xfd",
                b"\xfe\xfe\xe0\x20\xfb\xfd",
            ),
            (b"\xfe\xfe\x20\xe0\x0f\x12\xfd", b"\xfe\xfe\xe0\x20\xfb\xfd"),
            (
                b"\xfe\xfe\x20\xe0\x05\x00\x00\x52\x46\x01\xfd",
                b"\xfe\xfe\xe0\x20\xfb\xfd",
            ),
            (
                b"\xfe\xfe\x20\xe0\x1b\x01\x06\x70\xfd",
                b"\xfe\xfe\xe0\x20\xfb\xfd",
            ),
            (
                b"\xfe\xfe\x20\xe0\x1b\x01\x00\x00\xfd",
                b"\xfe\xfe\xe0\x20\xfb\xfd",
            ),
            (b"\xfe\xfe\x20\xe0\x08\x01\xfd", b"\xfe\xfe\xe0\x20\xfb\xfd"),
            (
                b"\xfe\xfe\x20\xe0\xaa\x06\xc0\x27\x09\x00\xfd",
                b"\xfe\xfe\xe0\x20\xfb\xfd",
            ),
            (b"\xfe\xfe\x20\xe0\x0f\x11\xfd", b"\xfe\xfe\xe0\x20\xfb\xfd"),
            (
                b"\xfe\xfe\x20\xe0\x05\x00\x00\x52\x46\x01\xfd",
                b"\xfe\xfe\xe0\x20\xfb\xfd",
            ),
        ],
        &[
            (1, 146_520_000, 0),
            (12, 885, 0),
            (16, 1, 0),
            (13, 999, -1003),
            (8, 600_000, -9),
            (8, 600_000, 0),
            (13, 670, 0),
            (17, 1, 0),
            (13, 0, 0),
            (8, -600_000, 0),
        ],
    );
    exercise(
        "RIG_MODEL_SA818U",
        &[("sa818_filters", "off,on,off"), ("sa818_tail_tone", "off")],
        &[
            (b"AT+DMOCONNECT\r\n", b"startup\r\n+DMOCONNECT:0\r\n"),
            (b"AT+SETFILTER=1,0,1\r\n", b"+DMOSETFILTER:0\r\n"),
            (b"AT+SETTAIL=0\r\n", b"+DMOSETTAIL:0\r\n"),
            (
                b"AT+DMOSETGROUP=1,445.9750,445.9750,0000,4,0000\r\n",
                b"+DMOSETGROUP:0\r\n",
            ),
            (
                b"AT+DMOSETGROUP=1,440.9750,445.9750,0000,4,0000\r\n",
                b"+DMOSETGROUP: 0\r\n",
            ),
            (
                b"AT+DMOSETGROUP=1,440.9750,445.9750,0008,4,0000\r\n",
                b"+DMOSETGROUP:0\r\n",
            ),
            (
                b"AT+DMOSETGROUP=1,440.9750,445.9750,0008,4,023N\r\n",
                b"+DMOSETGROUP:0\r\n",
            ),
            (
                b"AT+DMOSETGROUP=1,440.9750,445.9750,0008,4,023I\r\n",
                b"+DMOSETGROUP:0\r\n",
            ),
            (
                b"AT+DMOSETGROUP=0,440.9750,445.9750,0008,4,023I\r\n",
                b"+DMOSETGROUP:1\r\n",
            ),
            (
                b"AT+DMOSETGROUP=1,440.9750,445.9750,0008,5,023I\r\n",
                b"+DMOSETGROUP:0\r\n",
            ),
            (
                b"AT+DMOSETGROUP=0,440.9750,445.9750,0008,5,023I\r\n",
                b"+DMOSETGROUP:0\r\n",
            ),
            (
                b"AT+DMOSETGROUP=0,440.9750,445.9750,0000,5,023I\r\n",
                b"+DMOSETGROUP:0\r\n",
            ),
            (
                b"AT+DMOSETGROUP=0,440.9750,445.9750,025N,5,023I\r\n",
                b"+DMOSETGROUP:0\r\n",
            ),
            (
                b"AT+DMOSETGROUP=0,440.9750,445.9750,0000,5,023I\r\n",
                b"+DMOSETGROUP:0\r\n",
            ),
            (b"AT+DMOSETVOLUME=4\r\n", b"+DMOSETVOLUME:0\r\n"),
            (b"AT+DMOSETVOLUME=6\r\n", b"+DMOSETVOLUME:2\r\n"),
            (b"RSSI?\r\n", b"RSSI=128\r\n"),
            (b"RSSI?\r\n", b"OK\r\nRSSI: 255\r\n"),
            (b"RSSI?\r\n", b"RSSI=256\r\n"),
            (b"RSSI?\r\n", b"RSSI=\xff\r\n"),
            (b"RSSI?\r\n", b"RSSI=1\n"),
        ],
        &[
            (1, 146_520_000, -1003),
            (1, 445_975_001, -1003),
            (1, 445_975_000, 0),
            (8, -5_000_000, 0),
            (12, 885, 0),
            (16, 1, 0),
            (15, 0o23, 0),
            (114, 1, 0),
            (17, 0, 0),
            (14, 0, 0),
            (4, 12_500, -9),
            (103, 625_000, 0),
            (4, 12_500, 0),
            (2, 440_975_000, 0),
            (8, -5_000_000, 0),
            (8, -81_000_000, -1003),
            (8, 81_000_000, -1003),
            (8, 1, -1003),
            (8, 40_000_000, -1003),
            (4, 10_000, -1003),
            (103, 2_000_000, -1003),
            (103, 625_001, -1003),
            (100, 0, -1003),
            (100, 500_001, -1003),
            (12, 693, -1003),
            (16, 2, -1003),
            (15, 999, -1003),
            (114, 2, -1003),
            (12, 0, 0),
            (14, 0o25, 0),
            (14, 0, 0),
            (100, 500_000, 0),
            (100, 750_000, -8),
            (20, 1, -4),
        ],
    );

    exercise(
        "RIG_MODEL_SA818V",
        &[],
        &[
            (b"AT+DMOCONNECT\r\n", b"+DMOCONNECT:0\r\n"),
            (
                b"AT+DMOSETGROUP=1,146.1250,146.5200,0000,0,0000\r\n",
                b"+DMOSETGROUP:0\r\n",
            ),
            (b"AT+DMOSETVOLUME=1\r\n", b"+DMOSETVOLUME:0\n"),
            (b"AT+DMOSETVOLUME=1\r\n", &[b'x'; 257]),
        ],
        &[
            (103, 0, 0),
            (2, 146_125_000, 0),
            (1, 146_520_000, 0),
            (100, 125_000, -8),
            (100, 125_000, -8),
        ],
    );
}
