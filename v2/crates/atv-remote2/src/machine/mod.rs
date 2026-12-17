//! Pure protocol state machines (zero network, timer, or disk I/O).

pub mod control;
pub mod pairing;

pub use control::{ControlMachine, StepOutcome, FEATURES};
pub use pairing::{PairingMachine, PairingStep};
