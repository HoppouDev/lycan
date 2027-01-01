//! Gives everyone a row of their own, because a name that changes its row is drawn again.

use bevy::platform::collections::HashSet;
use lycan_recording::PlayerId;

/// Has who had each row last.
#[derive(Debug, Default)]
pub(super) struct Rows(Vec<PlayerId>);

impl Rows {
    /// Returns a row for each player, which is the one that they had last unless someone else needed it.
    pub(super) fn take(&mut self, players: impl Iterator<Item = PlayerId> + Clone) -> Vec<usize> {
        let shown: HashSet<PlayerId> = players.clone().collect();
        let mut free = 0;
        let rows = players.map(|player| {
            if let Some(own) = self.0.iter().position(|one| *one == player) {
                return own;
            }
            while self.0.get(free).is_some_and(|one| shown.contains(one)) {
                free += 1;
            }
            match self.0.get_mut(free) {
                Some(row) => *row = player,
                None => self.0.push(player),
            }
            free
        });
        rows.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everyone_keeps_their_row_whatever_the_order() {
        let mut rows = Rows::default();
        let mut take = |players: &[u16]| {
            let players = players.iter().map(|player| PlayerId::from(*player));
            rows.take(players)
        };
        assert_eq!(take(&[5, 6, 7]), [0, 1, 2]);
        assert_eq!(take(&[7, 5, 6]), [2, 0, 1]);
        // Whoever comes back finds their row again, unless someone new had to take it.
        assert_eq!(take(&[7, 5]), [2, 0]);
        assert_eq!(take(&[6, 7, 5]), [1, 2, 0]);
        assert_eq!(take(&[7, 5]), [2, 0]);
        assert_eq!(take(&[8, 7, 5]), [1, 2, 0]);
        assert_eq!(take(&[6, 8, 7, 5]), [3, 1, 2, 0]);
    }
}
