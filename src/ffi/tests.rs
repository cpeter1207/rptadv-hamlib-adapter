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
    let mut names = std::collections::BTreeMap::new();
    for at in 0..model_count() {
        let mut model = span("");
        let mut label = span("");
        // Drive inventory for every model as the console does. Extra header aliases
        // without a registered backend can be unknown.
        let serial = rptadv_hamlib_model_uses_serial_v1(at);
        assert!(serial == -1001 || matches!(serial, 0 | 1));
        // SAFETY: supplies storage for the immutable model label.
        let name_status = unsafe { rptadv_hamlib_model_display_name_v1(at, &mut label) };
        assert_eq!(name_status, if serial < 0 { serial } else { 0 });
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
                    assert_eq!(get(context, 20, &mut observed), -4);
                }
                assert_eq!(close(context), 0);
                destroy(context);
            }
            radio.join().unwrap();
        });
    }

    exercise(
        "RIG_MODEL_TM271",
        &[],
        &[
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
            (1, 146_520_000, 0),
            (8, -600_000, 0),
            (8, -5_000_000, -1003),
        ],
    );

    exercise(
        "RIG_MODEL_TMG707",
        &[],
        &[
            (b"VMC 0,0\r", b"VMC\r"),
            (b"VW 6,00445975000,0,0,0,0,0,,09,,09,000000000\r", b"VW\r"),
            (b"RBN 5\r", b"RBN\r"),
            (b"VMC 0,0\r", b"VMC\r"),
            (b"VW 6,00445975000,0,0,0,0,1,,09,,09,000000000\r", b"VW\r"),
            (b"RBN 5\r", b"RBN\r"),
        ],
        &[(1, 445_975_000, 0), (13, 885, 0), (17, 1, 0)],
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
        ],
        &[
            (1, 146_520_000, 0),
            (12, 885, 0),
            (16, 1, 0),
            (13, 999, -1003),
        ],
    );
    exercise(
        "RIG_MODEL_SA818U",
        &[("sa818_filters", "off,on,off"), ("sa818_tail_tone", "off")],
        &[
            (b"AT+DMOCONNECT\r\n", b"+DMOCONNECT:0\r\n"),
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
            (b"AT+DMOSETVOLUME=4\r\n", b"+DMOSETVOLUME:0\r\n"),
            (b"RSSI?\r\n", b"RSSI=128\r\n"),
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
            (100, 500_000, 0),
            (20, 1, -4),
        ],
    );
}
