# Publication Plan

## Purpose

This document defines the work required to turn the SDI-12 Rust workspace and
open hardware into a defensible, reproducible, publishable research output. It
is a release and evidence plan, not a promise that every conceivable platform
or application must ship before publication.

The project has two linked purposes:

1. Provide a complete, portable, open-source implementation of SDI-12 for both
   recorder/logger and sensor/responder roles.
2. Make existing SDI-12 instruments easier to retain, replace, study, and
   integrate while giving researchers a principled reason to choose better
   interfaces for wholly new systems.

The SDI-12 specification is already in the public domain. The contribution is
therefore not "open-sourcing SDI-12," but delivering and validating an open
implementation ecosystem: protocol crates, execution models, simulation,
hardware adapters, reference firmware, physical interface hardware, tests,
and reproducible evidence.

## Central Publication Claim

The proposed central claim is:

> SDI-12 remains an important interoperability boundary for environmental
> instrumentation already in service, but it need not require proprietary,
> expensive, or hardware-specific implementations. A capability-oriented Rust
> stack can implement both sides of the complete protocol across multiple
> execution models and MCU families, and can provide a practical bridge from
> legacy instruments to modern open hardware.

The paper should answer "Should you use SDI-12?" with a decision framework:

- Existing sensors, loggers, and deployments: use SDI-12 when compatibility
  requires it.
- Replacement loggers and retrofit interfaces: SDI-12 is an appropriate
  boundary, and this project should make that boundary inexpensive and open.
- New sensors that must enter installed SDI-12 networks: SDI-12 may remain the
  correct compatibility choice.
- Entirely new systems with control over both endpoints: generally prefer a
  differential physical layer, a defined connector and power arrangement,
  explicit versioning and introspection, and a typed protocol.

The manuscript may discuss a future four-conductor 24 V, ground, and
differential-data system as one concrete successor direction. That system is
future work and is not required to validate or publish the SDI-12 project.

## Claims And Boundaries

### Claims the evidence should support

- The protocol implementation covers SDI-12 Version 1.4 recorder and sensor
  behavior, including timing-sensitive workflows, retries, metadata,
  transparent text, CRC, and high-volume ASCII and binary modes.
- The protocol core is independent of a particular MCU, HAL, executor, and
  physical implementation.
- Blocking and async applications can use the same protocol model; polling is
  supported only to the level actually completed and documented at release.
- The generic software GPIO implementation is a viable portability baseline.
- Hardware peripherals can implement the same capability contracts without
  reducing their timing precision to software bit banging.
- The stack interoperates in both directions with commercial SDI-12 equipment.
- The open PHY translates between MCU logic and the SDI-12 data line and has
  measured electrical behavior within the claims made for the released board.
- The simulator and hardware-in-loop harness expose reproducible protocol and
  adapter evidence rather than relying on demonstration-only firmware.

### Claims that require qualification

- "Complete" means complete software coverage of the public specification,
  with hardware-dependent requirements explicitly separated and measured. It
  does not mean every installation or third-party sensor is electrically
  compliant.
- Platform support must distinguish compile-checked, bench-tested,
  waveform-validated, and externally interoperable states.
- A successful logic-level exchange is protocol evidence, not electrical
  compliance evidence.
- Rust and Embassy can improve portability, composition, and application power
  management, but they do not automatically reduce device power consumption.
  Any power claim requires measurements.
- LLM assistance can lower implementation and documentation friction, but
  claims about speed, correctness, or accessibility require evidence. The
  manuscript must disclose how models were used and make clear that humans
  reviewed and validated the resulting artifacts.

### Out of scope for the first publication

- A general datalogging framework, storage engine, telemetry service, or fleet
  manager.
- First-class accommodation of vendor protocols that are not SDI-12.
- A finished replacement standard for new instruments.
- Exhaustive support for every MCU family.
- A GUI as a condition of protocol or hardware publication.
- Certification of arbitrary cables, power systems, protection circuits, or
  field installations.

## Publication-Ready Software Gate

The software gate is complete only when all of the following are true.

### Protocol conformance

- Audit `SPEC_COMPLIANCE.md` line by line against the current public SDI-12
  Version 1.4 specification.
- Resolve every software-owned `Partial` or `Planned` row to `Implemented`, or
  narrow the release claim and document the remaining limitation explicitly.
- Keep electrical and target-timing rows classified as hardware evidence
  instead of marking them complete through simulation.
- Retain exact spec-derived vectors for parsing, serialization, CRC, framing,
  status fields, metadata, transparent text, and high-volume transfers.
- Add a machine-readable conformance report that identifies the library
  version, specification version, software scope, and excluded hardware scope.

### API and execution models

- Stabilize the capability-trait boundary used by recorders, responders,
  software GPIO, PIO, RMT, USART/UART, host, and simulator implementations.
- Complete and document blocking and async recorder and responder workflows.
- Decide the polling contract before `1.0`: either implement high-level
  polling state machines to parity, or publish polling as a clearly scoped
  lower-level adapter API without implying workflow parity.
- Verify that `no_std` remains the default and that `std`, async, HAL, Embassy,
  host, and platform dependencies remain opt-in.
- Review public APIs for cancellation behavior, timeout ownership, buffer
  sizing, error provenance, panic freedom, and forward-compatible extension.
- Establish and test the MSRV, supported Rust editions, feature combinations,
  and semver policy.

### Quality and maintainability

- Run formatting, clippy with warnings denied, documentation tests, all unit
  and integration tests, feature-power-set checks, and `no_std` checks in CI.
- Run Miri, sanitizers, fuzzing, or equivalent dynamic checks where the target
  and dependencies permit them; record exclusions instead of silently
  skipping them.
- Maintain parser and state-machine property tests, no-panic tests, compile-fail
  capability tests, and deterministic simulator fault tests.
- Audit `unsafe` code and forked dependencies. Every remaining local HAL patch
  must have an upstream issue or pull request, a documented reason, and a plan
  for release packaging.
- Perform a dependency, license, and source-provenance audit.
- Complete a human-led pre-release review covering correctness, conformance,
  API design, embedded Rust conventions, maintenance, and user experience.

### Documentation and examples

- Publish rustdoc for every public crate and deny broken intra-doc links.
- Provide one minimal recorder and one minimal sensor example that use the
  facade crate and do not require readers to understand workspace internals.
- Provide blocking and async examples with equivalent observable behavior.
- Document feature selection, adapter capabilities, electrical boundaries,
  cancellation, retries, buffer sizing, and error interpretation.
- Provide a sensor-authoring guide that demonstrates identification,
  measurement planning, delayed readiness, service requests, retained data,
  metadata, CRC, and safe device-specific command handling.
- Add macros or builders only after examples reveal stable repetitive patterns.
  A derive macro must remove boilerplate without hiding protocol state or
  application-owned safety policy.
- Provide tested host examples for Linux, macOS, and Windows where the selected
  transport is actually portable.

### Release artifacts

- Select final crate names and publish a release candidate to crates.io.
- Release all public crates from one versioned workspace commit with an
  annotated tag, changelog, generated documentation, and archived source DOI.
- Use an OSI-approved software license and include third-party notices.
- Publish a compatibility table that distinguishes software support,
  target-build support, bench evidence, waveform evidence, and commercial
  interoperability.
- Provide a small command-line application for discovery, raw safe command
  exchange, identification, and common measurements. The CLI is a publication
  deliverable because it makes the library and hardware independently usable.
- Treat the GUI as a later usability and outreach deliverable unless a chosen
  journal or user study makes it necessary.

## Publication-Ready Hardware Gate

The hardware gate applies independently to each board revision. A board may be
released as an experimental interface without claiming full electrical
validation, but the publication must label it accordingly.

### Open design package

- Keep editable Atopile and KiCad sources, locked part selections, generated
  fabrication outputs, BOM, placement files, schematics, and board renders.
- Use a recognized open hardware license, preferably CERN-OHL-S or another
  license selected deliberately for the desired reciprocal terms.
- Document connector pinouts, voltage domains, grounding, direction control,
  release behavior, safe power sequencing, and application limits.
- Publish assembly, inspection, bring-up, and fault-diagnosis procedures.
- Archive the exact fabrication package associated with the paper release.

### Rev A DATA+DIR PHY

- Validate both recorder and sensor operation through the board.
- Measure direction handoff, release behavior, idle voltage, logic thresholds,
  source resistance, off resistance, slew rate, and response timing.
- Verify startup, reset, unpowered-MCU, disconnected-sensor, and stuck-line
  behavior.
- State that the host cannot observe the bus while actively transmitting if
  that remains a structural property of the translator.
- Decide whether Rev A is a supported minimal product, an experimental board,
  or superseded by a later revision. Do not leave its status implicit.

### Diagnostic split-sense PHY

- Produce and validate a TX/RX/OE design if continuous bus observation,
  transmit verification, UART composition, or stronger diagnostics are part
  of the publication claim.
- Include safe OE biasing, 3.3 V-compatible TX thresholds, Schmitt or otherwise
  justified RX conditioning, appropriate source/off resistance, controlled
  slew, transient protection, and useful test points.
- Expose bus voltage or edge evidence to firmware without making analog
  measurement a requirement of the core protocol traits.
- Compare its capabilities and cost against Rev A rather than presenting it as
  an unexplained replacement.

### Reference firmware and reproducibility

- Publish ready-to-flash recorder and sensor images for the validated
  Pico-family target and at least one documented flashing path.
- Publish source-built ESP32 and STM32 examples when their hardware gates are
  complete; prebuilt images are optional if board variants make them unsafe or
  misleading.
- Embed firmware version, git revision, board profile, adapter provenance, and
  test-case identity in machine-readable output.
- Provide fixture wiring diagrams and a deterministic HIL runner that records
  results without relying on manually transcribed terminal output.
- Consider OSHWA certification once the board design and documentation are
  stable.

## Validation Campaign

Passing tests is necessary but not enough. Publication requires a frozen,
repeatable validation campaign with raw data and explicit acceptance criteria.

### Software and simulator evidence

- Run the complete unit, property, compile-fail, integration, and simulator
  suites from a clean checkout on pinned toolchains.
- Exercise every command family through real recorder and responder state
  machines connected by `sdi12-sim`, not parser-only shortcuts.
- Cover multiple addressed sensors, duplicate-address contention, concurrent
  measurements, service requests, retained data, retries, malformed frames,
  parity/framing/CRC faults, inter-character timeouts, and frame-mode changes.
- Preserve semantic golden traces and version their schema.
- Produce a coverage map from specification clause to tests, simulator traces,
  and required hardware evidence.
- Demonstrate deterministic runs on macOS, Linux, and Windows CI where feasible;
  OS-specific transports may use target-specific jobs.

### Owned-board HIL matrix

At minimum, validate the following roles and combinations:

| Family | Generic GPIO | Precision peripheral | Recorder | Sensor | Required evidence |
| --- | --- | --- | --- | --- | --- |
| RP2040/RP235x | Bitbang | PIO | Yes | Yes | GPIO-GPIO, GPIO-PIO, PIO-GPIO, PIO-PIO |
| ESP32 | Bitbang | RMT | Yes | Yes | GPIO-GPIO and full RMT RX/TX paths claimed by release |
| STM32 | Bitbang | USART/timer/DMA path selected by implementation | Yes | Yes | Generic GPIO plus the completed peripheral path |

For each claimed cell:

- Run the shared full recorder smoke repeatedly, not a one-command demo.
- Record board identity, chip revision, firmware hash, pinout, PHY revision,
  timing configuration, success count, and failure details.
- Include address query, identification, immediate and delayed measurement,
  no-break `D0`, CRC, continuous data, metadata, high-volume ASCII, and
  high-volume binary when the backend claims frame switching.
- Run both same-family and at least one cross-family exchange.
- Record cancellation/restart, reset recovery, and line-release behavior.

Additional MCU families such as Teensy/FlexIO, ATSAMD/SERCOM+DMAC, and nRF
timer/PPI are valuable follow-on adapters, but are not required to establish
portability after generic GPIO and three materially different MCU families are
validated.

### Commercial interoperability

- Test the library as a recorder against at least three commercial SDI-12
  sensor models from at least two manufacturers.
- Test the library as a sensor against at least one commercial recorder/logger,
  including a Campbell Scientific logger if available.
- For every device, record model, firmware, documented commands, address,
  wiring, power arrangement, warm-up requirements, and command-safety limits.
- Use allowlisted device-specific test plans for instruments with hazardous,
  destructive, or stateful commands.
- Validate basic identification and safe data acquisition first; expand to
  delayed measurements, service requests, metadata, CRC, and other supported
  modes only when the instrument documentation permits them.
- Preserve raw wire/log evidence and distinguish compliant behavior, vendor
  extensions, and observed noncompliance.
- Do not add vendor-specific noncompliance to the strict core. Put optional
  diagnostics or compatibility policy at the adapter/application boundary.

### Multi-drop, cable, and fault evidence

- Demonstrate multiple sensors with distinct addresses sharing one physical
  bus.
- Test duplicate addresses and a device that holds the line in spacing or
  marking, and document what can and cannot be diagnosed through each PHY.
- Test representative short bench wiring and at least one long-cable topology.
- Where practical, test ten-sensor or equivalent electrical loading separately
  from protocol scheduling.
- Exercise sensor power cycling, recorder reset, sensor reset, disconnected
  data, disconnected ground, invalid idle voltage, malformed responses, and
  delayed responses.
- Record whether recovery is automatic, requires a fresh break, requires a
  power cycle, or is impossible on a shared one-wire bus.

### Independent electrical and timing measurements

- Acquire oscilloscope or logic-analyzer captures independent of firmware
  timestamps.
- Measure break duration and recognition, mark-before-command,
  mark-before-response, first-response-byte latency, character timing,
  inter-character gaps, stop bits, parity, line release, and retry spacing.
- Measure voltage levels, source resistance, off resistance, and slew rate at
  the SDI-12 connector for each released PHY revision.
- Capture representative GPIO, PIO, RMT, and STM32 peripheral traces under
  realistic executor/interrupt load.
- Store raw captures in an open format together with scripts that derive tables
  and plots used by the paper.
- Define tolerances before collecting the final data. Do not tune acceptance
  boundaries after seeing failures without documenting the revision.

### Comparative evaluation

- Compare feature coverage with the major open implementations identified in
  the literature and ecosystem review, including EnviroDIY/Arduino and the C11
  implementation already investigated.
- Compare both recorder and sensor support, specification coverage, supported
  framing modes, timing model, async behavior, portability boundaries,
  simulation, test depth, and hardware deliverables.
- Report code size, RAM use, CPU occupancy, latency distribution, and energy
  only where measurements are repeatable and meaningful.
- Avoid presenting language preference as a benchmark result. Explain the
  concrete engineering advantages of Rust through capability checking,
  ownership, package composition, `no_std`, feature selection, documentation,
  and reusable HAL boundaries.

## Evidence Archive

Create a versioned `evidence/` tree or separate archival repository containing:

- Machine-readable run manifests and summaries.
- Raw serial/USB/RTT logs.
- Simulator seeds and semantic traces.
- Logic-analyzer and oscilloscope captures.
- Measurement scripts and generated tables/figures.
- Firmware binaries, hashes, and build metadata.
- Board fabrication archives, BOMs, and assembly revisions.
- Photographs and wiring diagrams for each HIL and commercial test setup.
- Device documentation references and command-safety notes.
- A README that maps every manuscript result to its raw inputs and regeneration
  command.

Large captures should live outside the git history and be archived with a DOI.
The repository should retain manifests, small canonical fixtures, and retrieval
instructions.

## Manuscript Plan

### Recommended primary manuscript

Working title:

> Should You Use SDI-12? An Open, Portable Rust Implementation for
> Environmental Sensors and Data Loggers

Alternative title:

> SDI-12 in the Age of Instant Hardware: Open Infrastructure for Legacy
> Environmental Sensors

Recommended primary venue: *Methods in Ecology and Evolution*. Its scope
explicitly includes practical and conceptual methods, hardware and tools,
software applications, and perspectives intended for uptake by ecologists and
evolutionary biologists.

### Manuscript argument

1. **Historical need.** SDI-12 Version 1.0 appeared in 1988, when remote
   environmental sensing needed a shared low-power bus, simple field wiring,
   human-readable messages, and multi-vendor interoperability.
2. **The abstraction it imposed.** The standard defines not only framing but a
   model of recorder-controlled sensors, addressed commands, delayed
   measurements, service requests, retained values, and constrained metadata.
3. **Where the model now strains.** Introspection, version negotiation, typed
   values, stateful operations, command safety, fault isolation, and shared-line
   recovery are awkward or application-specific. A missing connector standard
   also leaves substantial integration policy outside the protocol.
4. **The contribution.** Present the Rust architecture, both protocol roles,
   execution models, capability traits, simulator, physical adapters,
   reference firmware, and open PHY.
5. **Evaluation.** Present specification coverage, simulator fault testing,
   cross-platform HIL results, commercial interoperability, electrical timing,
   and comparison with existing implementations.
6. **Decision framework.** Recommend SDI-12 for brownfield interoperability and
   constrained compatibility, while recommending better-defined physical and
   typed protocol layers for new systems.
7. **Broader implication.** Modern package ecosystems, portable embedded Rust,
   machine-verifiable hardware descriptions, inexpensive fabrication, and
   assisted development shorten the path from scientific requirement to
   custom instrument. Open compatibility layers let that experimentation
   coexist with installed equipment instead of discarding it.

### Language discipline

- Describe SDI-12 as asynchronous serial, not as "post-serial." A precise
  framing is that it arose after conventional serial links were mature but
  before USB, ubiquitous low-cost networked MCUs, and modern typed package
  ecosystems.
- Do not imply that the unspecified connector was necessarily an oversight;
  discuss the resulting field integration tradeoff.
- Do not claim that Rust, Embassy, AI assistance, or cheaper MCUs automatically
  produce lower power. Measure power or limit the claim to engineering
  affordances.
- Do not claim a modern successor protocol is standardized or superior until it
  has its own specification and evaluation.
- Prefer "existing instruments" or "installed infrastructure" over
  "legacy" when addressing users whose working equipment remains scientifically
  valuable.

### Companion publications

- Submit a distinct software paper to the *Journal of Open Source Software*
  after the project satisfies its public-development-history, feature
  completeness, documentation, research-impact, and AI-disclosure
  requirements. The JOSS paper should describe the reusable software artifact,
  not duplicate the full historical and methodological argument.
- Submit a hardware metapaper to the *Journal of Open Hardware* when the PHY or
  gateway is a stable, independently reproducible instrument with complete open
  documentation. Avoid splitting a trivial board revision into a publication
  solely to increase publication count.
- Use an archival DOI service for every paper-associated software, hardware,
  firmware, and evidence release.

## Open Development And Research Integrity

- Make the repository public early enough to establish genuine open
  development history before a software-journal submission.
- Use public issues and pull requests for major design decisions, hardware
  findings, and external contributions after release.
- Add contribution, governance, security, support, and citation files.
- Clearly distinguish automated model reviews from human peer review.
- Preserve important architecture and conformance decisions in repository
  documents rather than relying on private chat history.
- Disclose the models and tools used for code, tests, hardware review,
  documentation, and manuscript assistance; describe the scope of assistance
  and human validation.
- Ensure every author and acknowledged contributor receives appropriate credit.
- Review the final manuscript for unsupported novelty, priority, completeness,
  safety, power, cost, and environmental claims.

## Ordered Work Plan

### Phase 1: Freeze the claims

1. Select the precise `1.0` feature and platform claims.
2. Reconcile `SPEC_COMPLIANCE.md`, adapter capability docs, and platform
   validation status with the current implementation.
3. Decide polling scope and the diagnostic split-sense PHY's role in the first
   publication.
4. Publish the repository and open-development policies if it is not already
   public.

Exit gate: every proposed manuscript claim maps to a named software, hardware,
or evidence requirement in this plan.

### Phase 2: Complete and stabilize software

1. Finish remaining software-owned conformance rows.
2. Stabilize blocking, async, and declared polling APIs.
3. Finish the selected ESP RMT and STM32 peripheral paths.
4. Remove temporary dependency forks or prepare them for upstream review and
   reproducible release use.
5. Finish documentation, examples, CLI, and release engineering.

Exit gate: release-candidate crates pass the software gate from a clean checkout
without unpublished local dependencies.

### Phase 3: Validate owned hardware

1. Complete the RP two-by-two GPIO/PIO matrix.
2. Complete ESP GPIO and RMT role matrices.
3. Complete STM32 GPIO and selected peripheral role matrices.
4. Validate Rev A and, if required by the claims, the diagnostic split-sense
   PHY.
5. Freeze the HIL fixture and automated evidence format.

Exit gate: every platform claim has repeated HIL evidence and independent
timing captures.

### Phase 4: Validate commercial interoperability

1. Run the approved sensor test matrix against at least three commercial sensor
   models from at least two manufacturers.
2. Run the responder against at least one commercial logger.
3. Run multi-drop, long-cable, and fault tests.
4. Investigate failures without silently adding noncompliant behavior to the
   core.

Exit gate: both protocol roles have external interoperability evidence, and all
reported anomalies are classified and reproducible.

### Phase 5: Release and archive

1. Run final human-led code, API, hardware, and evidence reviews.
2. Publish release candidates and invite external reproduction.
3. Resolve release-blocking feedback and publish `1.0` artifacts.
4. Archive software, hardware, firmware, raw evidence, and regeneration tools
   under versioned DOIs.

Exit gate: a third party can reproduce the core simulator results, build the
firmware, fabricate or obtain the PHY, and follow the hardware test procedures.

### Phase 6: Write and submit

1. Generate all manuscript tables and figures from archived evidence.
2. Draft the methods and results before the historical discussion so the
   argument remains grounded in demonstrated work.
3. Add the historical analysis, decision framework, limitations, future work,
   and AI-use disclosure.
4. Conduct an internal scientific review and a technical artifact audit.
5. Send a pre-submission enquiry to the preferred journal if scope remains
   uncertain, then submit the manuscript and archived artifacts.

Exit gate: every quantitative result is reproducible, every qualitative claim
is cited or labeled as interpretation, and the paper accurately describes the
released artifacts.

## Practical Definition Of Done

The project is ready for the primary publication when:

- The software-owned SDI-12 1.4 matrix is complete or any exceptions are
  explicit and narrow.
- Recorder and sensor APIs are stable across the execution models claimed.
- The simulator provides comprehensive integration and fault evidence.
- RP, ESP, and STM32 each have real hardware evidence for the adapters claimed.
- Both roles interoperate with commercial equipment.
- Multi-drop and representative fault behavior have been exercised.
- Independent captures substantiate electrical and timing claims.
- The open PHY has reproducible design and validation artifacts.
- The repository is documented, licensed, released, archived, and usable by a
  researcher who was not involved in its development.
- The manuscript presents SDI-12 as a pragmatic compatibility layer and offers
  a measured, evidence-backed argument against choosing it by default for new
  systems.

## References For Planning

- SDI-12 Support Group, current public-domain specification:
  <https://www.sdi-12.org/specification>
- *Methods in Ecology and Evolution*, aims and scope:
  <https://besjournals.onlinelibrary.wiley.com/hub/journal/2041210x/aims-and-scope/read-full-aims-and-scope>
- *Journal of Open Source Software*, scope and submission requirements:
  <https://joss.theoj.org/about>
- *Journal of Open Hardware*, focus and scope:
  <https://ojs.lib.uwo.ca/index.php/openhardware/about>

