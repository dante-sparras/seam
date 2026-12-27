mod hands;
mod keys;
mod ledger;
mod plan;
mod raw_input;
mod real;
mod watch;

pub use hands::WindowsHands;
pub use keys::{are_the_same_keys, virtual_key_of};
pub use plan::{Place, PlanError, Unit};
pub use raw_input::MARK_OF_AN_AGENT;
pub use real::{Hands, Person, RealInput, Rules, Trouble};
pub use watch::{AgentActing, PersonWatch};
