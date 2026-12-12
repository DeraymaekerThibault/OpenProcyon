//! Single Player > Custom Missions: the missions and campaigns that switched-on mods add (`campaign::custom_missions`). Not
//! retail: the original has no way to play a mission it does not ship. Playing one starts it like the campaign starts mission 1;
//! winning it offers the next mission of the same mod (`campaign::next`).
use bevy::prelude::*;

use crate::campaign::CustomMission;

/// Rows the list shows at once.
pub const MISSION_ROWS: usize = 16;

#[derive(Resource, Default)]
pub struct MissionList {
    pub list: Vec<CustomMission>,
    pub picked: Option<usize>,
    /// First shown row of [`MissionList::rows`].
    pub scroll: usize,
    /// Not retail: campaigns whose missions are folded away under their heading.
    pub collapsed: std::collections::BTreeSet<String>,
}

/// Not retail: a row of the grouped Custom Missions list: a campaign's heading (how many missions it has, whether they show) or a
/// mission (its index in `list` and its place in the campaign, from 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MissionRow<'a> {
    Campaign { name: &'a str, count: usize, open: bool },
    Mission { n: usize, place: usize },
}

impl MissionList {
    pub fn load() -> Self {
        let list = crate::campaign::custom_missions().to_vec();
        Self { picked: (!list.is_empty()).then_some(0), list, ..default() }
    }

    /// The campaigns in the order their first mission comes, with their missions' indices.
    pub fn campaigns(&self) -> Vec<(&str, Vec<usize>)> {
        let mut out: Vec<(&str, Vec<usize>)> = vec![];
        for (n, m) in self.list.iter().enumerate() {
            match out.iter_mut().find(|(c, _)| *c == m.campaign) {
                Some((_, ns)) => ns.push(n),
                None => out.push((&m.campaign, vec![n])),
            }
        }
        out
    }

    /// Not retail: the list as shown: each campaign's heading, then its missions unless it is folded away.
    pub fn rows(&self) -> Vec<MissionRow<'_>> {
        let mut rows = vec![];
        for (name, ns) in self.campaigns() {
            let open = !self.collapsed.contains(name);
            rows.push(MissionRow::Campaign { name, count: ns.len(), open });
            if open {
                rows.extend(ns.iter().enumerate().map(|(i, &n)| MissionRow::Mission { n, place: i + 1 }));
            }
        }
        rows
    }

    /// Fold a campaign's missions away, or show them again; the scroll stays inside the shorter list.
    pub fn toggle(&mut self, campaign: &str) {
        if !self.collapsed.remove(campaign) {
            self.collapsed.insert(campaign.to_owned());
        }
        self.scroll = self.scroll.min(self.rows().len().saturating_sub(MISSION_ROWS));
    }

    /// The picked mission's map id.
    pub fn id(&self, n: usize) -> Option<&str> {
        self.list.get(n).map(|m| m.id.as_str())
    }

    /// Where in its campaign mission `n` comes: (position from 1, missions in the campaign).
    pub fn place(&self, n: usize) -> (usize, usize) {
        let Some(m) = self.list.get(n) else { return (0, 0) };
        let same: Vec<usize> = (0..self.list.len()).filter(|&i| self.list[i].campaign == m.campaign).collect();
        (same.iter().position(|&i| i == n).map_or(0, |p| p + 1), same.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> MissionList {
        let m = |id: &str, campaign: &str| CustomMission { id: id.into(), name: id.into(), description: String::new(), campaign: campaign.into() };
        MissionList { list: vec![m("a1", "A"), m("a2", "A"), m("b1", "B")], ..default() }
    }

    #[test]
    fn missions_group_under_their_campaign_and_fold_away() {
        let mut l = list();
        let rows = l.rows();
        assert_eq!(rows.len(), 5);
        assert_eq!(rows[0], MissionRow::Campaign { name: "A", count: 2, open: true });
        assert_eq!(rows[2], MissionRow::Mission { n: 1, place: 2 });
        assert_eq!(rows[4], MissionRow::Mission { n: 2, place: 1 });
        l.toggle("A");
        assert_eq!(
            l.rows(),
            [MissionRow::Campaign { name: "A", count: 2, open: false }, MissionRow::Campaign { name: "B", count: 1, open: true }, MissionRow::Mission { n: 2, place: 1 }]
        );
        l.toggle("A");
        assert_eq!(l.rows().len(), 5);
        assert_eq!(l.place(1), (2, 2));
    }
}
