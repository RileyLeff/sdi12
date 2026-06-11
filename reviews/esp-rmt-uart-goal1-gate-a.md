# ESP RMT/UART Goal 1 Gate A

Date: 2026-06-11

## Software Built

- Target: `xtensa-esp32s3-none-elf`
- Package: `sdi12-firmware-esp32-s3`
- Binaries:
  - `sensor-rmt-tx`
  - `recorder-rmt-uart-rx`
  - `recorder-uart-window-probe`
  - `rmt-response-probe`
  - `uart-listen-probe`
  - `line-level-probe`
  - supporting ESP probes from the current bring-up slice
- Local artifact guard:
  - `scripts/check-esp32s3-elf.sh` reported every built firmware artifact as Xtensa.

## Board Mapping

- Sensor/probe board: `/dev/cu.usbmodem2101`
  - MAC: `64:e8:33:54:41:bc`
- Recorder/probe board: `/dev/cu.usbmodem201101`
  - MAC: `64:e8:33:54:4b:c0`

## Gate A Attempts

### Bench wiring diagnosis rerun

After the initial Gate A attempt stopped at a hardware intervention point, the
bench harness was rechecked with the shared node biased to 3V3 through 4.7k,
each board's GPIO4 connected through 1k to the shared node, each board's GPIO5
connected as a high-impedance tap to the shared node, and common ground.

Local self-loop checks passed on both boards:

- `/dev/cu.usbmodem2101` running `rmt-tx-line-probe` observed its own GPIO4
  waveform on GPIO5, with 11-12 level transitions per probe window and final
  state returning to marking.
- `/dev/cu.usbmodem201101` running `rmt-tx-line-probe` observed its own GPIO4
  waveform on GPIO5, with 11-12 level transitions per probe window and final
  state returning to marking.

Cross-board passive line checks then passed in both directions:

- `/dev/cu.usbmodem2101` transmitting with `rmt-tx-line-probe` was visible on
  `/dev/cu.usbmodem201101` running `line-level-probe`.
- `/dev/cu.usbmodem201101` transmitting with `rmt-tx-line-probe` was visible on
  `/dev/cu.usbmodem2101` running `line-level-probe`.

Representative reverse-direction passive GPIO output:

```text
ESP32-S3 line-level probe: rx_tap=GPIO5 mapping=high/marking low/spacing
GPIO4 is unused by this firmware; expected idle with pull-up is marking
sample window start: state=marking
edge 1: t=4430297 us state=spacing
edge 2: t=4442828 us state=marking
edge 3: t=4454806 us state=spacing
edge 4: t=4455523 us state=marking
edge 5: t=4460652 us state=spacing
edge 6: t=4462352 us state=marking
edge 7: t=4463042 us state=spacing
edge 8: t=4463932 us state=marking
edge 9: t=4464820 us state=spacing
edge 10: t=4468146 us state=marking
edge 11: t=4469037 us state=spacing
edge 12: t=4470538 us state=marking
sample window done: changes=12 final_state=marking
```

### `sensor-rmt-tx` + `recorder-uart-window-probe`

Initial recorder probe output, before the bench wiring diagnosis rerun:

```text
ESP32-S3 recorder UART window probe: tx=GPIO4 uart_rx=GPIO5 command=?!
uses real EspRmtTxBus<EspUartRxBus>: break + mark + ?! + release, then silent UART event capture
probe round 1: command_stop=5263897us captured=0 timeouts=17
probe round 2: command_stop=10464600us captured=0 timeouts=17
probe round 3: command_stop=15665181us captured=0 timeouts=17
probe round 4: command_stop=20865851us captured=0 timeouts=17
probe round 5: command_stop=26066558us captured=0 timeouts=17
```

Sensor monitor during the same class of run:

```text
ESP32-S3 RMT-TX demo sensor command sequence: ?!, 0!, 0I!, 0M!, 0D0!, 0MC!, 0D0!, 0R0!, 0IM_001!, 0HA!, 0D0!, 0HB!, 0DB0!
starting ESP32-S3 RMT-TX demo sensor: tx=GPIO4 rx_tap=GPIO5 channel=RMT0 timer=esp-hal Delay
rmt-tx sensor: responded
rmt-tx sensor: responded
rmt-tx sensor: responded
rmt-tx sensor: responded
rmt-tx sensor: responded
```

Interpretation: the sensor was seeing recorder commands and taking the response path, but the recorder UART tap observed no complete bytes, parity errors, or framing errors.

After the wiring diagnosis rerun, the same composed probe captured the complete
SDI-12 response on every observed round:

```text
ESP32-S3 recorder UART window probe: tx=GPIO4 uart_rx=GPIO5 command=?!
uses real EspRmtTxBus<EspUartRxBus>: break + mark + ?! + release, then silent UART event capture
probe round 1: command_stop=5263910us captured=3 timeouts=14
event 0 at +16459us: byte 0x30 '0'
event 1 at +24801us: byte 0x0d '.'
event 2 at +33121us: byte 0x0a '.'
probe round 2: command_stop=10461845us captured=3 timeouts=14
event 0 at +16523us: byte 0x30 '0'
event 1 at +24844us: byte 0x0d '.'
event 2 at +33164us: byte 0x0a '.'
probe round 3: command_stop=15659742us captured=3 timeouts=14
event 0 at +16577us: byte 0x30 '0'
event 1 at +24897us: byte 0x0d '.'
event 2 at +33217us: byte 0x0a '.'
```

The probe timestamps are byte-completion timestamps. At 1200 baud, one complete
8N1 frame is about 8.33 ms, so the first response start bit is about 8.1-8.3 ms
after the command stop bit in these captures.

### Sensor response probe + recorder UART listener

Sensor response probe output:

```text
ESP32-S3 RMT response probe: tx=GPIO4 rx_tap=GPIO5 response=0CRLF
uses real EspRmtTxBus sensor response path: mark_before_response + write_all + release_line
RMT response probe sent 0CRLF
RMT response probe sent 0CRLF
RMT response probe sent 0CRLF
```

Recorder UART listener output:

```text
ESP32-S3 UART listen probe: uart_rx=GPIO5 frame=1200 7E1
UART listen window start
uart listen event 0: timeout
UART listen window start
uart listen event 0: timeout
```

Interpretation: UART RX still observed no bytes from a simple periodic RMT response emitter.

### Sensor response probe + recorder passive GPIO line probe

Sensor response probe emitted `0\r\n` while the recorder passive GPIO5 line probe sampled overlapping 5-second windows.

Recorder passive GPIO5 probe output:

```text
ESP32-S3 line-level probe: rx_tap=GPIO5 mapping=high/marking low/spacing
GPIO4 is unused by this firmware; expected idle with pull-up is marking
sample window start: state=marking
sample window done: changes=0 final_state=marking
sample window start: state=marking
sample window done: changes=0 final_state=marking
sample window start: state=marking
sample window done: changes=0 final_state=marking
```

Interpretation at the time: the recorder-side GPIO5 tap did not see the sensor
response line at all. The later line-level rerun proved both cross-board
directions, so this failure was treated as bench wiring/state evidence rather
than a final software result.

### `sensor-rmt-tx` + `recorder-rmt-uart-rx`

After the bench wiring diagnosis rerun and UART-window capture passed,
`/dev/cu.usbmodem2101` ran `sensor-rmt-tx` and `/dev/cu.usbmodem201101` ran
`recorder-rmt-uart-rx`.

Representative recorder output:

```text
ESP32-S3 RMT-TX/UART-RX recorder command sequence: ?!, 0!, 0I!, 0M!, 0D0!, 0MC!, 0D0!, 0R0!, 0IM_001!, 0HA!, 0D0!, 0HB!, 0DB0!
esp32-s3 rmt-tx uart-rx recorder revB target smoke 2026-06-10
starting ESP32-S3 RMT-TX/UART-RX recorder: tx=GPIO4 uart_rx=GPIO5 channel=RMT0 uart=UART1 timer=esp-hal Delay attempted_steps=9
wire GPIO4 through 1k to the shared node; wire GPIO5 as a receive tap to the same node; bias shared node to 3V3 with 4.7k; common ground; bench interface rev B, open-drain RMT TX plus UART RX tap
ESP32-S3 RMT-TX/UART-RX recorder smoke round 1
smoke step started: address query
address query response: 48
smoke step started: acknowledge active
acknowledged address: 48
smoke step started: identify
identification: address=48 version=1.4
smoke step started: measurement
measurement status: measurement index=0 crc=false
status: address=48 seconds=0 count=3
ASCII collection: measurement index=0 crc=false
ASCII values=3 fragments=1
smoke step started: CRC measurement
measurement status: measurement index=0 crc=true
status: address=48 seconds=0 count=3
ASCII collection: measurement index=0 crc=true
ASCII values=3 fragments=1
smoke step started: continuous data
continuous data: crc=false address=48 values=3
smoke step started: metadata
metadata: measurement index=0 crc=false
metadata: parameter=1 address=48 fields=3
smoke step started: high-volume ASCII
ASCII collection: high-volume ASCII
ASCII values=4 fragments=1
smoke step started: high-volume binary
binary values=4 packets=1 data_type_present=true
ESP32-S3 RMT-TX/UART-RX recorder smoke passed: attempted=9 succeeded=9 skipped=0
```

Four consecutive full smoke rounds passed with `attempted=9 succeeded=9
skipped=0`.

## Result

Software Goal 1 exit criteria passed:

- Host tests passed for `sdi12-bus`, `sdi12-adapter-serialport`, `sdi12-adapter-esp`, `sdi12-recorder`, `sdi12-bringup`, and `sdi12-sim`.
- ESP firmware binaries built for explicit `xtensa-esp32s3-none-elf`.
- Local ELF guard verified the built ESP artifacts are Xtensa.

ESP Gate A hardware criteria passed after the bench wiring diagnosis rerun:

- Both boards locally observed their GPIO4 RMT waveform on their GPIO5 tap.
- Both boards observed the other board's GPIO4 RMT waveform through the shared
  node.
- The composed `recorder-uart-window-probe` captured `0\r\n` from
  `sensor-rmt-tx`.
- The full `recorder-rmt-uart-rx` smoke passed four consecutive rounds against
  `sensor-rmt-tx`.
