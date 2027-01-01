//! Tells players and maps apart.

/// Is a player's number among the names of a recording, counted from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PlayerId(u16);

impl PlayerId {
    /// Is the player at the computer that recorded.
    pub const YOU: Self = PlayerId(0);

    /// Returns the id of the player whose name is at `index`, unless that is too far down.
    ///
    /// A recording of hours has a few hundred players, while there is room for 65536.
    #[inline]
    pub fn new(index: usize) -> Option<Self> {
        index.try_into().ok().map(PlayerId)
    }

    /// Returns where the player's name is.
    #[inline]
    pub fn index(self) -> usize {
        self.0.into()
    }
}

impl From<u16> for PlayerId {
    #[inline]
    fn from(line: u16) -> Self {
        PlayerId(line)
    }
}

/// Is a map's number among the maps of a recording, counted from 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MapId(u32);

impl MapId {
    /// Returns the id of the map whose name is at `index`, unless that is too far down.
    #[inline]
    pub fn new(index: usize) -> Option<Self> {
        index.try_into().ok().map(MapId)
    }

    /// Returns where the map's name is.
    #[inline]
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

impl From<u32> for MapId {
    #[inline]
    fn from(line: u32) -> Self {
        MapId(line)
    }
}

impl From<MapId> for u32 {
    #[inline]
    fn from(map: MapId) -> Self {
        map.0
    }
}
