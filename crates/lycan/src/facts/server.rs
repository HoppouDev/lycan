//! Tells which server this is, and how everyone is connected to it.

use lycan_recording::change::Channel;

use super::{Facts, Look};
use crate::error::Result;
use crate::server;

pub(super) fn read(look: &Look, facts: &mut Facts) -> Result<()> {
    let Some(server) = server::read(look.sbox, &look.objects.map, look.samples)? else {
        return Ok(());
    };
    facts.add(None, Channel::ServerName, [server.name.into()]);
    facts.add(None, Channel::PlayerLimit, [server.max_players.into()]);
    for connection in &server.connections {
        // Whoever still loads has no player yet.
        if connection.player.is_some() {
            let ping = connection.ping.as_millis() as u32;
            facts.add(connection.player, Channel::Ping, [ping.into()]);
            let joined = connection.joined.as_millis();
            let halves = [joined as u32, (joined >> 32) as u32];
            facts.add(connection.player, Channel::Joined, halves.map(Into::into));
        }
    }
    Ok(())
}
