mod agent_log;
mod computer;
mod control;
mod crossing;
mod data_folder;
mod durable;
mod failure;
mod instance;
mod layout;
mod monitor;
mod obstacle;
mod permissions;
mod presence;
mod program_files;
mod real_act;
mod shared;

pub use agent_log::{LoggedAction, last_actions_in};
pub use computer::{ComputerId, ComputerName, InvalidId, InvalidName};
pub use control::{
    Act, Agent, AgentName, Direction, Effect, ElementId, Field, InvalidAgentName, InvalidElement,
    Look, MouseButton, Seen, Spot, Window, WindowId,
};
pub use crossing::{CrossingError, CrossingHotkey, CrossingSettings, Destination};
pub use data_folder::{AGENT_LOG, OLDER_AGENT_LOG, data_folder};
pub use durable::replace_file;
pub use failure::{forget_failure, record_failure, recorded_failure};
pub use instance::{Instance, InvalidInstance};
pub use layout::{DeskMonitor, Layout, LayoutError, Millimeters, Placed, Side, Touch};
pub use monitor::{Monitor, Screenshot};
pub use obstacle::{LONGEST_REQUEST, LONGEST_SHORT_REQUEST, Obstacle};
pub use permissions::{
    Change, ChangeablePermissions, Permission, PermissionStore, Permissions, UnknownPermission,
};
pub use presence::{Presence, USUAL_IDLE_TIME};
pub use program_files::{
    APP_PROGRAM, SERVICE_PROGRAM, WINDOW_PROGRAM, folder_only_administrators_can_change,
    is_a_program_of_seam_for_the_person,
};
pub use real_act::{InvalidKeys, Key, KeyCombination, Modifier, Position, RealAct};
pub use shared::Shared;
