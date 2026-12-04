# RPT Advanced Hamlib adapter

This shared object provides typed radio control through Hamlib 4.6.2 or later.
Its public C contract is in
`include/rptadv_hamlib_adapter/rptadv_hamlib_adapter.h`. The ABI and SONAME major
are 1. Consumers use the descriptor returned by `rptadv_hamlib_api_v1()`.

One non-audio owner opens, operates, closes, and destroys each rig. Calls on
different opened rigs run independently. Process-wide Hamlib lifecycle work is
serialized. Every transport uses explicit finite timeout and retry settings;
the reported exchange budget does not promise whole-operation cancellation.

The catalog reports per-connection modes, coverage, read/write access, units,
and discrete constraints. Numeric model configuration, raw CAT commands, and
native Hamlib handles are not exposed. Readback returns actual values, and
failed operations preserve their numeric cause. The shared remote-base engine
and physical owner enforce node RF limits and choose PTT/signaling providers.

The adapter dynamically links the released LGPL-2.1-or-later Hamlib library.
No Hamlib implementation is bundled. Private bindings are generated from its
installed headers. The adapter is GPL-2.0-or-later.

The ABI catalog also includes these adapter-owned serial profiles:

- Kenwood TM-271 and TM-G707 use the default 9600 baud. TM-G707 controls
  receive CTCSS as well as transmit CTCSS.
- Motorola Syntor X requires an Xcat board in CI-V mode. Select the radio's
  band with the `xcat_band` option (`10m`, `6m`, `2m`, or `70cm`). The
  default transport is 19200 baud and CI-V address 0x20. Use `civaddr` if the
  board firmware has a different address.
- NiceRF SA818 modules use the VHF or UHF profile for their band.
  The transport defaults to 9600 baud. The module supports FM channel width,
  CTCSS or DCS, audio filters, and RSSI reporting.

Use the station's physical PTT and carrier interface with these serial
profiles. Serial acknowledgments confirm writes. The adapter does not
advertise unsupported frequency or tone readback.

The Kenwood command sequences follow AllStarLink's `rpt_rig.c`. The Xcat
commands follow AllStarLink's `rpt_xcat.c` and KB8ZQZ's `xcatctl` reference.
The optional C inventory symbols give clients a serial-port flag and a
display label for the original ABI model indices.

Focused tests use Dummy rigs, pseudo-terminal transcripts and loopback
transports. They do not qualify a physical radio. `QUALITY.md` lists build,
developer-documentation, package, and installed-ABI checks.
