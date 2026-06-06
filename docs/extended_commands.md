# Extended And Transparent Commands

SDI-12 extended commands are manufacturer-defined commands that are not part of
the reserved basic command grammar. This workspace keeps them explicit so
malformed basic commands are rejected instead of being silently treated as
vendor extensions.

## Command Shape

An extended command is still addressed and terminated like other SDI-12
commands:

```text
a...!
```

The response should begin with the same sensor address and end with CR/LF for a
single-line response:

```text
a...\r\n
```

The standard recommends an uppercase `X` after the address for extended
commands, for example `aXHELP!`. The parser does not require `X`, because the
specification permits manufacturer command sets that use another prefix.

## Core Parser Policy

Use the strict basic parser for reserved SDI-12 commands. It rejects malformed
reserved forms such as padded high-volume indexes and malformed metadata
queries.

Use the explicit extended command path only when the application has decided a
command is manufacturer-defined. In code, this appears as `Command::Extended`.
The core `parse_command` entry point intentionally keeps malformed reserved
basic commands strict; use `parse_extended_command` when an application wants to
treat such bytes as a vendor command.

## Sensor Side

`sdi12-sensor` routes extended commands to the handler after address checking.

- Use `SensorHandler::extended_command` or `AsyncSensorHandler::extended_command`
  for ordinary single-line responses. The handler must write the complete
  address-prefixed CR/LF-terminated response.
- Reserved-letter manufacturer commands are strict by default. Override
  `allow_reserved_extended_command` when a device intentionally supports a
  vendor command such as `aMEASURE!`; otherwise malformed reserved basic
  commands remain invalid.
- Use `extended_text_lines` for multi-line text responses.
- Return `Ok(false)` when the command is not supported by the device.

The responder writer prefixes the configured address for multi-line text
responses and delegates line-length and delimiter checks to `sdi12-core`.

## Multi-Line Text

Multi-line extended text responses use `STX` after the address on the first
line and `ETX` after the final CR/LF. No CRC is appended to multi-line text.
Each text line is limited to 75 characters, excluding address, `STX`, CR/LF,
and `ETX`.

Recorder code should use `transparent_extended_text` when it expects this
shape. The blocking and async recorder paths read until `ETX`, using
`EXTENDED_TEXT_INTERLINE_MAX` as the inter-line timeout.

## Recorder Transparent Mode

Transparent mode lets a downstream application pass an already-formed command
through the recorder:

- `transparent_command` wakes the sensor, sends the command, and returns the
  single-line response bytes.
- `transparent_extended_text` wakes the sensor, sends the command, and parses a
  multi-line extended text response.

The recorder validates only protocol-level mechanics it can observe. The
application owns the vendor command semantics, argument validation, and any
device-specific safety policy.

## Timing And Adapters

The core recorder and sensor paths model the 150 ms inter-line timeout and
normal wake/send/read flow with fake-time tests. Exact break timing, line
release, response-start timing, and inter-line timing under load remain adapter
and hardware validation responsibilities.
