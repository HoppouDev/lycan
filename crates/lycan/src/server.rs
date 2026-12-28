//! Reads the server that the game is on and who is connected to it.

use std::time::Duration;

use lycan_recording::UnixTime;
use mat::{Addr, Map, Memory, Process};

use crate::error::Result;
use crate::game::{entries, find, text};
use crate::players::Sample;
use crate::types::connection_info::{ConnectionEntry, ConnectionInfo};
use crate::types::dictionary::Dictionary;
use crate::types::guid::Guid;
use crate::types::mirror::check;
use crate::types::network_object::NetworkObject;

/// Is the class whose static fields describe the server.
const NETWORKING: &str = "Sandbox.Engine!Sandbox.Networking";

/// Clears the two bits of a .NET `DateTime` that tell its time zone.
const TICKS: u64 = u64::MAX >> 2;
/// Counts the ticks of a .NET `DateTime` in a second.
const TICKS_PER_SECOND: u64 = 10_000_000;
/// Is the unix epoch in seconds since the year 1, where .NET starts counting.
const UNIX_EPOCH_SECONDS: u64 = 62_135_596_800;

/// Holds a server and everyone on it.
#[derive(Debug)]
pub struct Server {
    /// Is the name that its owner gave it.
    pub name: String,
    /// Is how many people fit on it.
    pub max_players: i32,
    /// Has everyone, also those who still load.
    pub connections: Vec<Connection>,
}

/// Holds someone who is on the server or joining it.
#[derive(Debug)]
pub struct Connection {
    /// Is how long an answer from them takes.
    pub ping: Duration,
    /// Is when they joined.
    pub joined: UnixTime,
    /// Is the place of their player in the samples, which they lack while loading or dead.
    pub player: Option<usize>,
}

/// Reads the server that the players in `samples` are on, or nothing when nobody else can join.
///
/// # Errors
///
/// Fails when a game update moved a field, or when the game can't be read.
pub(crate) fn read(sbox: &Process, map: &Map, samples: &[Sample]) -> Result<Option<Server>> {
    let field = |path: &str| find(sbox, map, &format!("{NETWORKING}.{path}"));
    if sbox.read_ptr(field("_system")?)? == Addr::default() {
        return Ok(None);
    }
    let all = sbox.read_ptr(field("_system.ConnectionInfo.All")?)?;
    check::<Dictionary>(sbox, map, all)?;
    let all: Dictionary = sbox.read(all)?;
    let mut all: Vec<ConnectionEntry> = entries(sbox, all.entries, all.count)?;
    all.retain(|entry| !entry.value.is_null());
    if let Some(entry) = all.first() {
        check::<ConnectionInfo>(sbox, map, entry.value.into())?;
    }
    let owners = owners(sbox, map, samples)?;

    let mut connections = Vec::with_capacity(all.len());
    for entry in all {
        let info: ConnectionInfo = sbox.read(entry.value)?;
        connections.push(Connection {
            ping: Duration::from_millis(info.ping.max(0) as u64),
            joined: unix_time(info.connection_time),
            player: owners.iter().position(|owner| *owner == info.id),
        });
    }
    Ok(Some(Server {
        name: text(sbox, sbox.read_ptr(field("_serverName")?)?).unwrap_or_default(),
        max_players: sbox.read(field("MaxPlayers")?)?,
        connections,
    }))
}

/// Returns the connection that controls each player.
///
/// # Errors
///
/// Fails when a game update moved a field, or when the game can't be read.
pub(crate) fn owners(sbox: &Process, map: &Map, samples: &[Sample]) -> Result<Vec<Guid>> {
    if let Some(sample) = samples.iter().find(|sample| !sample.network.is_null()) {
        check::<NetworkObject>(sbox, map, sample.network.into())?;
    }
    let owner = |sample: &Sample| sbox.read::<NetworkObject>(sample.network).map(|n| n.owner);
    // A player who left has no owner, which matches no connection.
    Ok(samples
        .iter()
        .map(|s| owner(s).unwrap_or_default())
        .collect())
}

/// Converts a .NET `DateTime` in UTC.
fn unix_time(date: u64) -> UnixTime {
    let seconds = (date & TICKS) / TICKS_PER_SECOND;
    Duration::from_secs(seconds.saturating_sub(UNIX_EPOCH_SECONDS)).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_date_of_the_game_becomes_a_unix_time() {
        // The clock of .NET gives these ticks for the start of 2026 in UTC, with the bit for UTC set.
        let date = 639_028_224_000_000_000 | 1 << 62;
        assert_eq!(unix_time(date), UnixTime::from_millis(1_767_225_600_000));
        assert_eq!(unix_time(0), UnixTime::default());
    }
}
