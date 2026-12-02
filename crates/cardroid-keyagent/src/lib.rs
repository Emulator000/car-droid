//! Key agent: the wireless-key relay's sans-IO core and the async driver that runs it over
//! the car link, the phone connections and the side channel.

pub mod agent;
pub mod car;
pub mod config;
pub mod driver;
pub mod gesture;
pub mod home;
pub mod keylog;
pub mod mirror;
pub mod mode;
pub mod pairing;
pub mod phone;
pub mod pipe;
pub mod policy;
pub mod relay;
pub mod screens;
pub mod side;
pub mod side_net;
pub mod splice;
pub mod sync;
pub mod wire;

pub use agent::{Action, Agent, AgentEvent, Peer};
pub use config::{AgentConfig, ConfigError, Corner, GestureConfig};
pub use driver::{AgentEnd, AgentError, AgentSetup, AsyncIo, BoxIo, Timing, run_agent};
pub use mode::Mode;
pub use policy::DrivingPolicy;
pub use screens::{Screen, ScreenKind, ScreenSet};
pub use side_net::{SideClient, SideNetError};
