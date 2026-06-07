mod support;

use sdi12_bus::{AsyncDetectBreak, AsyncDetectIdle, AsyncMonotonicClock, Duration};
use sdi12_sim::{SimError, Simulation, Trace};

#[test]
fn spec_7_0_break_and_idle_waits_are_timeout_bounded_by_virtual_time() {
    let mut sim = Simulation::builder().trace(Trace::in_memory()).build();

    let elapsed: Result<(Duration, Duration, Duration), SimError> = sim.run(async |recorder| {
        let before = AsyncMonotonicClock::now(recorder.bus_mut()).await?;
        let break_result =
            AsyncDetectBreak::wait_for_break(recorder.bus_mut(), Duration::from_millis(12)).await?;
        let after_break = AsyncMonotonicClock::now(recorder.bus_mut()).await?;
        let idle_result =
            AsyncDetectIdle::wait_for_idle(recorder.bus_mut(), Duration::from_millis(7)).await?;
        let after_idle = AsyncMonotonicClock::now(recorder.bus_mut()).await?;

        assert_eq!(break_result, None);
        assert_eq!(idle_result, None);
        Ok::<_, SimError>((
            before,
            after_break.saturating_sub(before),
            after_idle.saturating_sub(after_break),
        ))
    });

    assert_eq!(
        elapsed.unwrap(),
        (
            Duration::zero(),
            Duration::from_millis(12),
            Duration::from_millis(7)
        )
    );
}
