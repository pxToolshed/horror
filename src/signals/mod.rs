//! Signals: named channels that connect what triggers something with whatever reacts to it.
//!
//! Neutral module. A trigger sends a [`Signal`] on a channel, e.g. `keller_licht`; everything
//! that listens to that channel ([`Listen`]) reacts in its own way: a lamp goes out, a zone
//! darkens, game code starts a small story event. Triggers and receivers never know each
//! other, they only share the channel's name.
//!
//! A signal is either a pulse ("it happened", a button) or a state (on or off, a lever).
//! Receivers handle both: a pulse toggles them, a state sets them.
//!
//! - Triggers: [`SignalSource`]s in the level (`source`), which the player uses with E
//!   (`interaction`), and game code: `commands.trigger(Signal::state("keller_licht", false))`.
//! - Receivers: lamps and zones (`atmosphere`), and game code: observe [`Signal`].
//!
//! [`Channels`] remembers the last state of every channel. Loading a level forgets them.

use std::collections::HashMap;

use bevy::prelude::*;

use crate::level::LoadLevel;

mod source;

pub use source::{Activate, SignalSource, SourceKind};

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Channels>()
        .register_type::<Listen>()
        .register_type::<Channels>()
        .add_observer(remember_state)
        .add_observer(forget_on_level_load)
        .add_plugins(source::plugin);
}

/// Something happened on a channel. Send it with `commands.trigger(..)`; observe it to react.
#[derive(Event, Debug, Clone, PartialEq)]
pub struct Signal {
    pub channel: String,
    pub kind: SignalKind,
}

impl Signal {
    /// "It happened" (a button was pressed). Receivers toggle.
    pub fn pulse(channel: impl Into<String>) -> Self {
        Self {
            channel: channel.into(),
            kind: SignalKind::Pulse,
        }
    }

    /// The channel is now on or off (a lever was thrown). Receivers follow.
    pub fn state(channel: impl Into<String>, on: bool) -> Self {
        Self {
            channel: channel.into(),
            kind: SignalKind::State(on),
        }
    }

    /// A receiver's new state after this signal: a pulse toggles `current`, a state replaces
    /// it.
    pub fn apply_to(&self, current: bool) -> bool {
        match self.kind {
            SignalKind::Pulse => !current,
            SignalKind::State(on) => on,
        }
    }
}

#[derive(Reflect, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalKind {
    /// It happened; receivers toggle.
    Pulse,
    /// On or off; receivers follow.
    State(bool),
}

/// A receiver: reacts to the signals on this channel (`"listen": "<channel>"` in the extras).
/// What it does depends on the receiver.
#[derive(Component, Reflect, Debug, Clone, PartialEq, Eq)]
#[reflect(Component)]
pub struct Listen(pub String);

impl Listen {
    pub fn hears(&self, signal: &Signal) -> bool {
        self.0 == signal.channel
    }
}

/// The last state sent on each channel. Pulses don't change it.
#[derive(Resource, Reflect, Debug, Default)]
#[reflect(Resource)]
pub struct Channels(HashMap<String, bool>);

impl Channels {
    /// The channel's last state, `None` while no state was sent on it.
    pub fn state(&self, channel: &str) -> Option<bool> {
        self.0.get(channel).copied()
    }
}

fn remember_state(signal: On<Signal>, mut channels: ResMut<Channels>) {
    debug!("signal {:?} on `{}`", signal.kind, signal.channel);
    if let SignalKind::State(on) = signal.kind {
        channels.0.insert(signal.channel.clone(), on);
    }
}

fn forget_on_level_load(_: On<LoadLevel>, mut channels: ResMut<Channels>) {
    channels.0.clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pulses_toggle_and_states_set() {
        assert!(Signal::pulse("a").apply_to(false));
        assert!(!Signal::pulse("a").apply_to(true));
        assert!(Signal::state("a", true).apply_to(true));
        assert!(!Signal::state("a", false).apply_to(true));
    }

    #[test]
    fn channels_remember_the_last_state() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).add_plugins(plugin);
        app.world_mut().trigger(Signal::state("keller", false));
        app.world_mut().trigger(Signal::pulse("keller"));
        app.world_mut().trigger(Signal::pulse("hof"));
        let channels = app.world().resource::<Channels>();
        assert_eq!(channels.state("keller"), Some(false));
        assert_eq!(channels.state("hof"), None);
    }
}
