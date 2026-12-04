use super::*;

#[test]
fn both_subaudio_sides_remember_ctcss_and_disable_only_the_selected_encoding() {
    use Setting::*;
    for (ctcss, enabled, dcs, inverted) in [
        (
            TransmitCtcss,
            TransmitToneEnabled,
            TransmitDcs,
            TransmitDcsInverted,
        ),
        (
            ReceiveCtcss,
            ReceiveToneEnabled,
            ReceiveDcs,
            ReceiveDcsInverted,
        ),
    ] {
        let mut tone = Subaudio::default();
        assert_eq!(tone.set(ctcss, 693), Err(Error::InvalidState));
        tone.set(ctcss, 885).unwrap();
        assert_eq!(tone.wire(), "0000");
        tone.set(enabled, 1).unwrap();
        assert_eq!(tone.wire(), "0008");
        tone.set(enabled, 0).unwrap();
        assert_eq!(tone.wire(), "0000");
        assert_eq!(tone.set(enabled, 2), Err(Error::InvalidState));
        tone.set(dcs, 0o23).unwrap();
        tone.set(ctcss, 0).unwrap();
        tone.set(enabled, 0).unwrap();
        assert_eq!(tone.wire(), "023N");
        tone.set(inverted, 1).unwrap();
        assert_eq!(tone.wire(), "023I");
        tone.set(inverted, 0).unwrap();
        assert_eq!(tone.set(inverted, 2), Err(Error::InvalidState));
        assert_eq!(tone.wire(), "023N");
        tone.set(dcs, 0).unwrap();
        tone.set(dcs, 0).unwrap();
        assert_eq!(tone.set(dcs, 999), Err(Error::InvalidState));
        assert_eq!(tone.wire(), "0000");
        tone.set(enabled, 1).unwrap();
        assert_eq!(tone.wire(), "0008");
    }
}
