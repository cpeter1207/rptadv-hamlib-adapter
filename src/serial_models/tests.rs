//! Exercise serial admission and failure reporting without opening a radio.
use super::*;
use std::{os::fd::OwnedFd, os::unix::net::UnixStream};

#[test]
fn wait_distinguishes_deadlines_from_a_retired_descriptor() {
    let (reader, writer) = UnixStream::pair().unwrap();
    let descriptor: OwnedFd = reader.into();
    let timeout = Duration::from_millis(10);
    let mut serial = Serial {
        file: descriptor.into(),
        timeout,
        retries: 0,
        read_retries: 0,
    };
    let next = || Instant::now() + timeout;
    assert_eq!(serial.wait(libc::POLLIN, Instant::now()), Err(TIMEOUT));
    assert_eq!(serial.wait(libc::POLLIN, next()), Err(TIMEOUT));
    drop(writer);
    assert_eq!(serial.wait(libc::POLLPRI, next()), Err(IO));
    assert_eq!(serial.reply(b'\n', next(), &mut |_| Ok(true)), Err(IO));
    assert_eq!(
        serial.exchange(b"query\n", b'\n', &mut |_| Ok(true)),
        Err(IO)
    );

    let mut turns = 0;
    wait_for_ready(Instant::now() + Duration::from_secs(1), &mut |_| {
        turns += 1;
        poll_ready(
            if turns == 1 { -1 } else { 1 },
            libc::POLLIN,
            libc::POLLIN,
            || io::ErrorKind::Interrupted.into(),
        )
    })
    .unwrap();
    assert_eq!(turns, 2);
    assert_eq!(
        poll_ready(-1, 0, libc::POLLIN, || io::ErrorKind::OutOfMemory.into()),
        Err(IO)
    );
    assert_eq!(transfer(Ok(3)), Ok(3));
    assert_eq!(transfer(Ok(0)), Err(IO));
    assert_eq!(transfer(Err(io::ErrorKind::WouldBlock.into())), Ok(0));
    assert_eq!(transfer(Err(io::ErrorKind::Interrupted.into())), Ok(0));
    assert_eq!(transfer(Err(io::ErrorKind::BrokenPipe.into())), Err(IO));
}

#[test]
fn malformed_serial_options_do_not_reach_the_device() {
    for (option, value) in [
        ("timeout", "1ms"),
        ("retry", "-1"),
        ("timeout_retry", "soon"),
    ] {
        assert!(matches!(
            SerialRig::open("RIG_MODEL_TM271", &[(option, value)]),
            Err(Error::InvalidOption)
        ));
    }
    assert!(matches!(
        SerialRig::open("RIG_MODEL_MISSING", &[]),
        Err(Error::UnknownModel)
    ));
    assert!(matches!(
        Serial::open("/proc/self/no-hamlib-test-device", libc::B9600, 100, 0, 0),
        Err(IO)
    ));
    assert_eq!(Model::Sa818U.tones().next(), None);
    assert_eq!(Model::Sa818V.tones().next(), None);
}
