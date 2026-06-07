fn main() {
    let _ = core::mem::size_of::<sdi12_sim::BlockingSimulation>();
    let _ = core::mem::size_of::<sdi12_sim::SimClock>();
    let _ = sdi12_sim::Trace::ring(4);
    let _ = sdi12_sim::Simulation::run_one_transaction;
    let _ = sdi12_sim::SimulationBuilder::on_command;
}
