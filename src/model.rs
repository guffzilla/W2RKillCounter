use std::collections::HashMap;

#[derive(Clone, Copy)]
pub(crate) struct Attack {
    pub attacker: usize,
    pub target: usize,
}

impl Attack {
    pub fn new(attacker: usize, target: usize, damage: u32) -> Option<Self> {
        (attacker != 0 && target != 0 && attacker != target && damage != 0)
            .then_some(Self { attacker, target })
    }
}

#[derive(Default)]
pub(crate) struct Tallies {
    kills: HashMap<(usize, u8), u32>,
}

impl Tallies {
    pub fn credit(
        &mut self,
        attack: Attack,
        victim: usize,
        killer_owner: u8,
        victim_owner: u8,
        victim_type: u8,
    ) {
        const FIRST_BUILDING_TYPE: u8 = 58;
        const NEUTRAL_OWNER: u8 = 15;
        if attack.target != victim
            || killer_owner >= NEUTRAL_OWNER
            || victim_owner >= NEUTRAL_OWNER
            || killer_owner == victim_owner
            || victim_type >= FIRST_BUILDING_TYPE
        {
            return;
        }
        let count = self
            .kills
            .entry((attack.attacker, killer_owner))
            .or_default();
        *count = count.saturating_add(1);
    }

    pub fn count(&self, unit: usize, owner: u8) -> u32 {
        self.kills.get(&(unit, owner)).copied().unwrap_or(0)
    }

    pub fn unit_created(&mut self, unit: usize) {
        for owner in 0..15 {
            self.kills.remove(&(unit, owner));
        }
    }

    pub fn clear(&mut self) {
        self.kills.clear();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Rank {
    Recruit,
    Soldier,
    Veteran,
    Elite,
}

impl Rank {
    pub fn from_kills(kills: u32) -> Self {
        match kills {
            0 => Self::Recruit,
            1..=2 => Self::Soldier,
            3..=5 => Self::Veteran,
            _ => Self::Elite,
        }
    }

    #[cfg(all(target_os = "windows", target_arch = "x86"))]
    pub fn label(self) -> &'static str {
        match self {
            Self::Recruit => "Recruit",
            Self::Soldier => "Soldier",
            Self::Veteran => "Veteran",
            Self::Elite => "Elite",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn killing_blow_credits_the_attacker_and_its_owner() {
        let mut tallies = Tallies::default();
        let attack = Attack::new(100, 200, 8).unwrap();
        tallies.credit(attack, 200, 0, 1, 1);
        tallies.credit(attack, 200, 0, 1, 1);
        assert_eq!(tallies.count(100, 0), 2);
        assert_eq!(tallies.count(100, 1), 0);
        assert_eq!(tallies.count(200, 0), 0);
    }

    #[test]
    fn unrelated_deaths_buildings_and_non_scoring_victims_are_ignored() {
        let mut tallies = Tallies::default();
        let attack = Attack::new(100, 200, 8).unwrap();
        tallies.credit(attack, 201, 0, 1, 1);
        tallies.credit(attack, 200, 0, 1, 58);
        tallies.credit(attack, 200, 0, 15, 1);
        tallies.credit(attack, 200, 0, 0, 1);
        assert_eq!(tallies.count(100, 0), 0);
        assert!(Attack::new(0, 200, 8).is_none());
        assert!(Attack::new(100, 100, 8).is_none());
        assert!(Attack::new(100, 200, 0).is_none());
    }

    #[test]
    fn reused_slots_and_new_matches_start_at_zero() {
        let mut tallies = Tallies::default();
        let attack = Attack::new(100, 200, 8).unwrap();
        tallies.credit(attack, 200, 0, 1, 1);
        tallies.credit(attack, 200, 2, 1, 1);
        tallies.unit_created(100);
        assert_eq!(tallies.count(100, 0), 0);
        assert_eq!(tallies.count(100, 2), 0);
        tallies.credit(attack, 200, 0, 1, 1);
        tallies.clear();
        assert_eq!(tallies.count(100, 0), 0);
    }

    #[test]
    fn rank_changes_at_each_boundary() {
        assert_eq!(Rank::from_kills(0), Rank::Recruit);
        assert_eq!(Rank::from_kills(1), Rank::Soldier);
        assert_eq!(Rank::from_kills(2), Rank::Soldier);
        assert_eq!(Rank::from_kills(3), Rank::Veteran);
        assert_eq!(Rank::from_kills(5), Rank::Veteran);
        assert_eq!(Rank::from_kills(6), Rank::Elite);
        assert_eq!(Rank::from_kills(u32::MAX), Rank::Elite);
    }
}
