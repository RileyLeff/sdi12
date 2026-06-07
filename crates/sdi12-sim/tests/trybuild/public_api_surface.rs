use core::convert::Infallible;
use sdi12_bus::{Duration, FrameMode};
use sdi12_core::Address;
use sdi12_sim::scaffold::{
    ContinuousSensor, FlakySensor, HighVolumeSensor, MemoryLogger, SlowSensor, StaticSensor,
    WeatherStation,
};
use sdi12_sim::{
    Fault, FaultPlan, RunLimits, SelfEchoMode, SimEndpoint, SimError, Simulation,
    SimulationBuilder, Trace, TraceEvent, TraceProjection, TraceSink,
};

struct Sink;

impl TraceSink for Sink {
    type Error = Infallible;

    fn event(&mut self, _event: &TraceEvent) -> Result<(), Self::Error> {
        Ok(())
    }
}

fn accepts_endpoint(_endpoint: SimEndpoint) {}

fn accepts_builder(_builder: SimulationBuilder) {}

fn accepts_projection(_projection: TraceProjection) {}

fn accepts_error(_error: SimError) {}

fn main() {
    let address = Address::zero();
    let limits = RunLimits {
        max_steps: 128,
        max_virtual_time: Duration::from_millis(1),
        max_trace_events: 256,
    };
    let faults = FaultPlan::new()
        .on_byte(1, Fault::DropByte)
        .on_byte_from(1, 2, Fault::DelayByte { micros: 10 })
        .at_or_after(Duration::from_micros(1), Fault::ParityError)
        .at_or_after_from(1, Duration::from_micros(2), Fault::FramingError)
        .on_byte_value(b'0', Fault::BusContention)
        .on_byte_value_from(1, b'\n', Fault::ForceTimeout)
        .on_frame_mode(FrameMode::Ascii7E1, Fault::ReplaceByte { byte: b'1' })
        .on_frame_mode_from(1, FrameMode::Binary8N1, Fault::ParityError);

    let _seeded = FaultPlan::seeded(0x5d12, 2, 16, Fault::FramingError);
    let _scheduled = faults.scheduled();

    let trace = Trace::bounded(128);
    let mut sink = Sink;
    trace.to_best_effort_sink(&mut sink);
    trace.to_fallible_sink(&mut sink).unwrap();
    let projection = trace.semantic();
    let _version = projection.format_version();
    accepts_projection(projection);

    let mut logger = MemoryLogger::new();
    logger.record_ascii(address, ["+1"]);
    let _observations = logger.observations();

    let builder = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
        .sensor(SlowSensor::new(address))
        .sensor(ContinuousSensor::new(address))
        .sensor(WeatherStation::new(address))
        .sensor(HighVolumeSensor::new(address))
        .sensor(FlakySensor::new(address))
        .self_echo(SelfEchoMode::Suppress)
        .self_echo(SelfEchoMode::Echo)
        .limits(limits)
        .faults(faults)
        .trace(Trace::in_memory());
    accepts_builder(builder);

    let sim = Simulation::builder()
        .sensor(StaticSensor::new(address))
        .build();
    let _elapsed = sim.elapsed();
    let _trace = sim.trace();

    accepts_endpoint as fn(SimEndpoint);
    accepts_error as fn(SimError);
}
