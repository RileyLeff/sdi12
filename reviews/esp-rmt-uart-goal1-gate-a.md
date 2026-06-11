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

### `sensor-rmt-tx` + `recorder-uart-window-probe`

Recorder probe output:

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

Interpretation: the recorder-side GPIO5 tap did not see the sensor response line at all. This points to the current bench wiring/tap, not the UART FIFO timeout contract.

## Result

Software Goal 1 exit criteria passed:

- Host tests passed for `sdi12-bus`, `sdi12-adapter-serialport`, `sdi12-adapter-esp`, `sdi12-recorder`, `sdi12-bringup`, and `sdi12-sim`.
- ESP firmware binaries built for explicit `xtensa-esp32s3-none-elf`.
- Local ELF guard verified the built ESP artifacts are Xtensa.

ESP Gate A reached a hardware intervention point:

- The recorder can generate commands.
- The sensor can observe recorder commands and run its response path.
- The recorder-side GPIO5 tap did not observe sensor-emitted response edges during passive sampling.

Next physical check:

- Verify the sensor board's `GPIO4` response path is connected through its series resistor to the same shared node as the recorder board's `GPIO5` tap.
- Verify the recorder board's `GPIO5` tap is on the shared node, not only local to the recorder board.
- Re-run `rmt-response-probe` on the sensor and `line-level-probe` on the recorder before returning to UART.
