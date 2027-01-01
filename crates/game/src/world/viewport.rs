//! Admission is per observer. The inverse list never decides what a client sees.
use super::{
    Cell, Fact, GroundSighting, Map, MonsterId, MonsterSighting, Player, PlayerId, Sighting, Visibility, World,
};

const VIEW_SLOTS: usize = 75;
const MONSTER_OBSERVERS: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Subject {
    Ground(u16),
    Npc(u16),
    Monster(u16),
    Player(PlayerId),
}

#[derive(Default)]
pub(super) struct Viewport {
    slots: Vec<Option<Subject>>,
}

impl Viewport {
    pub(super) fn entries(&self) -> impl Iterator<Item = Subject> + '_ {
        self.slots.iter().flatten().copied()
    }

    pub(super) fn contains(&self, object: Subject) -> bool {
        self.slots.contains(&Some(object))
    }

    fn full(&self) -> bool {
        self.slots.len() == VIEW_SLOTS && !self.slots.contains(&None)
    }

    fn admit(&mut self, object: Subject) -> bool {
        if self.contains(object) {
            return false;
        }
        if let Some(hole) = self.slots.iter_mut().find(|slot| slot.is_none()) {
            *hole = Some(object);
        } else if self.slots.len() < VIEW_SLOTS {
            self.slots.push(Some(object));
        } else {
            return false;
        }
        true
    }

    fn remove(&mut self, object: Subject) {
        if let Some(slot) = self.slots.iter_mut().find(|slot| **slot == Some(object)) {
            *slot = None;
        }
    }
}

impl World {
    /// Changes who can see the player while preserving the player's own viewport.
    pub fn set_hidden(&mut self, player: PlayerId, hidden: bool, facts: &mut Vec<Fact>) -> bool {
        let Some(map) = self
            .player_maps
            .get(player)
            .and_then(|number| self.maps.get_mut(number))
        else {
            return false;
        };
        if map.set_hidden(player, hidden, facts) {
            if hidden {
                self.release_hunters(player);
            }
            self.reshow_summon(player, facts);
        }
        true
    }

    fn reshow_summon(&self, owner: PlayerId, facts: &mut Vec<Fact>) {
        let Some(summon) = self.summon_of(owner).and_then(|id| self.monsters.get(id)) else {
            return;
        };
        let map = &self.maps[&summon.map];
        let Some(sighting) = map.monsters.get(&summon.index).copied() else {
            return;
        };
        for to in map.monster_watchers(summon.index).into_iter().filter(|&to| to != owner) {
            facts.push(Fact::MonstersDisappeared {
                to,
                keys: vec![summon.index],
            });
            facts.push(Fact::MonstersAppeared {
                to,
                monsters: vec![MonsterSighting {
                    newborn: false,
                    ..sighting
                }],
            });
        }
    }

    /// Whether the player's appearance carries the staff mark.
    pub fn is_game_master(&self, player: PlayerId) -> bool {
        self.viewing_map(player)
            .and_then(|map| map.players.get(player))
            .is_some_and(|player| player.game_master)
    }

    /// Whether a player has withdrawn from other players' view.
    pub fn is_hidden(&self, player: PlayerId) -> bool {
        self.viewing_map(player)
            .and_then(|map| map.players.get(player))
            .is_some_and(super::Player::is_hidden)
    }

    /// Applies the staff role read on return and updates its existing observers.
    pub fn restore_staff_role(&mut self, player: PlayerId, game_master: bool, facts: &mut Vec<Fact>) {
        let mark_changed = self.is_game_master(player) != game_master;
        self.set_game_master(player, game_master);
        if self.is_hidden(player) {
            if !game_master {
                self.set_hidden(player, false, facts);
            }
        } else if mark_changed
            && let Some(map) = self
                .player_maps
                .get(player)
                .and_then(|number| self.maps.get_mut(number))
        {
            map.reshow_player(player, facts);
        }
    }

    fn viewing_map(&self, player: PlayerId) -> Option<&Map> {
        self.maps.get(self.player_maps.get(player)?)
    }

    /// Says whether the player has a connection; one kept through its grace period has none.
    pub fn set_connected(&mut self, player: PlayerId, connected: bool) {
        if let Some(number) = self.player_maps.get(player)
            && let Some(map) = self.maps.get_mut(number)
        {
            map.set_connected(player, connected);
        }
    }

    /// Players admitted to this player's view, including when reconnecting.
    pub fn sightings(&self, player: PlayerId) -> Vec<Sighting> {
        let Some(map) = self.viewing_map(player) else {
            return Vec::new();
        };
        map.snapshot(player)
            .players
            .into_iter()
            .map(|id| map.sighting(id))
            .collect()
    }

    /// NPCs admitted to this player's view.
    pub fn npc_sightings(&self, player: PlayerId) -> Vec<u16> {
        self.viewing_map(player)
            .map_or_else(Vec::new, |map| map.snapshot(player).npcs)
    }

    /// Monsters admitted to this player's view.
    pub fn monster_sightings(&self, player: PlayerId) -> Vec<MonsterSighting> {
        let Some(map) = self.viewing_map(player) else {
            return Vec::new();
        };
        map.snapshot(player)
            .monsters
            .into_iter()
            .map(|key| map.monsters[&key])
            .collect()
    }

    /// Confirmed ground placements admitted to this player's view.
    pub fn ground_sightings(&self, player: PlayerId) -> Vec<GroundSighting> {
        let Some(map) = self.viewing_map(player) else {
            return Vec::new();
        };
        map.snapshot(player)
            .items
            .into_iter()
            .filter_map(|key| map.ground_sighting(key))
            .collect()
    }

    /// Every player who has this player on screen, even with asymmetric views.
    pub fn player_observers(&self, id: PlayerId) -> Vec<PlayerId> {
        let Some(map) = self.viewing_map(id) else {
            return Vec::new();
        };
        map.player_observers(id, map.players[id].cell)
    }

    /// The bounded reverse list in slot order, which may omit direct observers.
    pub fn monster_observers(&self, id: MonsterId) -> Vec<PlayerId> {
        let Some(monster) = self.monsters.get(id) else {
            return Vec::new();
        };
        self.maps[&monster.map]
            .observers
            .get(&Subject::Monster(monster.index))
            .into_iter()
            .flatten()
            .flatten()
            .copied()
            .collect()
    }
}

fn keep_first<T, K: Ord>(values: &mut Vec<T>, limit: usize, key: impl Fn(&T) -> K) {
    if values.len() > limit {
        values.select_nth_unstable_by_key(limit, &key);
        values.truncate(limit);
    }
    values.sort_unstable_by_key(key);
}

impl Map {
    fn set_hidden(&mut self, id: PlayerId, hidden: bool, facts: &mut Vec<Fact>) -> bool {
        let player = &mut self.players[id];
        let visibility = if hidden {
            Visibility::Hidden
        } else {
            Visibility::Visible
        };
        if std::mem::replace(&mut player.visibility, visibility) == visibility {
            return false;
        }
        let at = player.cell;
        if player.connected {
            self.change_monster_watches(id, !hidden);
        }
        if hidden {
            for to in self.player_observers(id, at) {
                self.release_slot(to, Subject::Player(id));
                facts.push(Fact::Disappeared { to, who: vec![id] });
            }
        } else {
            for to in self.nearby_players(id, at) {
                self.admit_player(to, id, facts);
            }
        }
        true
    }

    fn reshow_player(&mut self, player: PlayerId, facts: &mut Vec<Fact>) {
        for to in self.player_observers(player, self.players[player].cell) {
            facts.push(Fact::Disappeared { to, who: vec![player] });
            self.admit_player(to, player, facts);
        }
    }

    fn snapshot(&self, player: PlayerId) -> Changes {
        let mut subjects: Vec<_> = self.players[player].view.entries().collect();
        subjects.sort_unstable();
        let mut snapshot = Changes::default();
        for subject in subjects {
            snapshot.push(subject);
        }
        self.order_players(&mut snapshot.players);
        snapshot
    }

    pub(super) fn order_players(&self, players: &mut [PlayerId]) {
        players.sort_unstable_by_key(|&id| (self.players[id].index, id));
    }

    pub(super) fn nearby_players(&self, player: PlayerId, at: Cell) -> Vec<PlayerId> {
        let mut players: Vec<_> = self
            .grid
            .in_view(at, self.rules.view_cells)
            .filter(|&id| id != player)
            .collect();
        self.order_players(&mut players);
        players
    }

    pub(super) fn player_observers(&self, player: PlayerId, at: Cell) -> Vec<PlayerId> {
        let mut observers = self.nearby_players(player, at);
        observers.retain(|&id| self.players[id].view.contains(Subject::Player(player)));
        observers
    }

    pub(super) fn ground_sighting(&self, key: u16) -> Option<GroundSighting> {
        let (cell, item) = self.ground.get(key)?;
        Some(GroundSighting { key, cell, item: *item })
    }

    pub(super) fn in_range(&self, object: Subject, at: Cell) -> bool {
        let cell = match object {
            Subject::Ground(key) => self.ground.get(key).map(|(cell, _)| cell),
            Subject::Npc(key) => self.npcs.get(&key).map(|&(cell, _)| cell),
            Subject::Monster(key) => self.monsters.get(&key).map(|monster| monster.cell),
            Subject::Player(id) => self.players.get(id).map(|player| player.cell),
        };
        cell.is_some_and(|cell| cell.within(at, self.rules.view_cells))
    }

    fn candidates(&self, player: PlayerId, at: Cell) -> Vec<Subject> {
        let radius = self.rules.view_cells;
        let items = self
            .ground
            .visible(at, radius)
            .into_iter()
            .map(|(key, _, _)| Subject::Ground(key));
        // NPC numbers precede every monster number, and players come last.
        let npcs = self
            .npcs
            .iter()
            .filter(|(_, (cell, _))| cell.within(at, radius))
            .map(|(&key, _)| Subject::Npc(key));
        let mut candidates: Vec<_> = items.chain(npcs).take(VIEW_SLOTS).collect();
        if candidates.len() < VIEW_SLOTS {
            let mut indices: Vec<_> = self.monster_grid.in_view(at, radius).collect();
            keep_first(&mut indices, VIEW_SLOTS - candidates.len(), |&index| index);
            candidates.extend(indices.into_iter().map(Subject::Monster));
        }
        if candidates.len() < VIEW_SLOTS {
            let mut players: Vec<_> = self
                .grid
                .in_view(at, radius)
                .filter(|&id| id != player && !self.players[id].is_hidden())
                .collect();
            keep_first(&mut players, VIEW_SLOTS - candidates.len(), |&id| {
                (self.players[id].index, id)
            });
            candidates.extend(players.into_iter().map(Subject::Player));
        }
        candidates
    }

    fn admit(&mut self, to: PlayerId, object: Subject) -> bool {
        if !self.players[to].view.admit(object) {
            return false;
        }
        if let Subject::Monster(key) = object
            && self.players[to].watches_monsters()
        {
            self.watch(key);
        }
        if !matches!(object, Subject::Ground(_)) {
            let list = self.observers.entry(object).or_default();
            let capacity = if matches!(object, Subject::Monster(_)) {
                MONSTER_OBSERVERS
            } else {
                VIEW_SLOTS
            };
            if let Some(hole) = list.iter_mut().find(|slot| slot.is_none()) {
                *hole = Some(to);
            } else if list.len() < capacity {
                list.push(Some(to));
            }
        }
        true
    }

    fn forget(&mut self, player: PlayerId, object: Subject, connected: bool) {
        if let Subject::Monster(key) = object
            && connected
        {
            self.unwatch(key);
        }
        if let Some(list) = self.observers.get_mut(&object) {
            if let Some(slot) = list.iter_mut().find(|slot| **slot == Some(player)) {
                *slot = None;
            }
            if list.iter().all(Option::is_none) {
                self.observers.remove(&object);
            }
        }
    }

    /// Only connected screens keep monsters wandering; the view and its targets stay as they were.
    fn set_connected(&mut self, id: PlayerId, connected: bool) {
        let Some(player) = self.players.get_mut(id) else {
            return;
        };
        if player.connected == connected {
            return;
        }
        player.connected = connected;
        if !connected {
            player.departures = player.departures.wrapping_add(1);
            player.held_swing = None;
            player.held = None;
        }
        if !player.is_hidden() {
            self.change_monster_watches(id, connected);
        }
    }

    fn change_monster_watches(&mut self, id: PlayerId, watching: bool) {
        let monsters: Vec<u16> = self.players[id]
            .view
            .entries()
            .filter_map(|subject| match subject {
                Subject::Monster(key) => Some(key),
                _ => None,
            })
            .collect();
        for key in monsters {
            if watching {
                self.watch(key);
            } else {
                self.unwatch(key);
            }
        }
    }

    fn watch(&mut self, key: u16) {
        *self.watched.entry(key).or_default() += 1;
    }

    fn unwatch(&mut self, key: u16) {
        if let Some(watchers) = self.watched.get_mut(&key) {
            *watchers -= 1;
            if *watchers == 0 {
                self.watched.remove(&key);
            }
        }
    }

    pub(super) fn release_view(
        &mut self,
        id: PlayerId,
        player: &mut Player,
        local: Option<Cell>,
        facts: &mut Vec<Fact>,
    ) {
        let watched_monsters = player.watches_monsters();
        let view = std::mem::take(&mut player.view);
        for subject in view.entries() {
            self.forget(id, subject, watched_monsters);
            if let Subject::Monster(key) = subject {
                self.lose_guard_view(key, id, local, facts);
            }
        }
    }

    pub(super) fn admit_player(&mut self, to: PlayerId, id: PlayerId, facts: &mut Vec<Fact>) {
        if self.players[id].is_hidden() {
            return;
        }
        if self.players[to].view.contains(Subject::Player(id)) || self.admit(to, Subject::Player(id)) {
            facts.push(Fact::Appeared {
                to,
                who: vec![self.sighting(id)],
            });
        }
    }

    pub(super) fn refresh_view(&mut self, to: PlayerId, dropped: Option<u16>, facts: &mut Vec<Fact>) {
        self.discard_stale(to, facts);
        self.admit_candidates(to).appear(self, to, dropped, facts);
    }

    pub(super) fn refresh_movement(
        &mut self,
        observers: impl Iterator<Item = PlayerId>,
        moved: &[(PlayerId, Cell)],
        facts: &mut Vec<Fact>,
    ) {
        let observers: Vec<_> = observers.collect();
        let mut walkers: Vec<_> = moved.iter().map(|step| step.0).collect();
        self.order_players(&mut walkers);
        for &player in observers.iter().chain(walkers.iter().rev()) {
            self.discard_stale(player, facts);
        }
        for player in observers {
            self.admit_candidates(player).appear(self, player, None, facts);
        }
        // Allocate inverse slots by wire index, then notify the other walker first.
        let mut changes = Vec::new();
        for player in walkers {
            let added = self.admit_candidates(player);
            if !added.is_empty() {
                changes.push((player, added));
            }
        }
        for (player, added) in changes.into_iter().rev() {
            added.appear(self, player, None, facts);
        }
    }

    fn discard_stale(&mut self, to: PlayerId, facts: &mut Vec<Fact>) {
        let at = self.players[to].cell;
        let mut lost: Vec<_> = self.players[to]
            .view
            .entries()
            .filter(|&object| !self.in_range(object, at))
            .collect();
        lost.sort_unstable();
        let mut removed = Changes::default();
        for object in lost {
            self.release_slot(to, object);
            if let Subject::Monster(key) = object {
                self.lose_guard_view(key, to, None, facts);
            }
            removed.push(object);
        }
        removed.disappear(to, facts);
    }

    /// Takes the object out of one view without telling its screen.
    pub(super) fn release_slot(&mut self, to: PlayerId, object: Subject) {
        self.players[to].view.remove(object);
        self.forget(to, object, self.players[to].watches_monsters());
    }

    fn admit_candidates(&mut self, to: PlayerId) -> Changes {
        let at = self.players[to].cell;
        if self.players[to].view.full() {
            return Changes::default();
        }
        let mut added = Changes::default();
        for object in self.candidates(to, at) {
            if self.admit(to, object) {
                added.push(object)
            }
        }
        added
    }

    /// Refreshes, once each, every view that can reach any of the cells.
    pub(super) fn refresh_around(&mut self, mut cells: Vec<Cell>, facts: &mut Vec<Fact>) {
        // A stack of births on one cell looks its viewers up once.
        cells.sort_unstable_by_key(|cell| (cell.x, cell.y));
        cells.dedup();
        let mut players: Vec<_> = cells
            .into_iter()
            .flat_map(|at| self.grid.in_view(at, self.rules.view_cells))
            .collect();
        self.order_players(&mut players);
        players.dedup();
        for to in players {
            self.refresh_view(to, None, facts);
        }
    }

    pub(super) fn ground_changed(&mut self, at: Cell, dropped: Option<u16>, facts: &mut Vec<Fact>) {
        let observers: Vec<_> = self.grid.in_view(at, self.rules.view_cells).collect();
        for to in observers {
            self.refresh_view(to, dropped, facts);
        }
    }
}

#[derive(Default)]
struct Changes {
    items: Vec<u16>,
    npcs: Vec<u16>,
    monsters: Vec<u16>,
    players: Vec<PlayerId>,
}

impl Changes {
    fn is_empty(&self) -> bool {
        self.items.is_empty() && self.npcs.is_empty() && self.monsters.is_empty() && self.players.is_empty()
    }

    fn push(&mut self, object: Subject) {
        match object {
            Subject::Ground(key) => self.items.push(key),
            Subject::Npc(key) => self.npcs.push(key),
            Subject::Monster(key) => self.monsters.push(key),
            Subject::Player(id) => self.players.push(id),
        }
    }

    fn disappear(self, to: PlayerId, facts: &mut Vec<Fact>) {
        if !self.items.is_empty() {
            facts.push(Fact::GroundDisappeared { to, keys: self.items });
        }
        if !self.npcs.is_empty() {
            facts.push(Fact::NpcsDisappeared { to, keys: self.npcs });
        }
        if !self.monsters.is_empty() {
            facts.push(Fact::MonstersDisappeared {
                to,
                keys: self.monsters,
            });
        }
        if !self.players.is_empty() {
            facts.push(Fact::Disappeared { to, who: self.players });
        }
    }

    fn appear(self, map: &Map, to: PlayerId, dropped: Option<u16>, facts: &mut Vec<Fact>) {
        if !self.items.is_empty() {
            let new = dropped.is_some_and(|key| self.items.contains(&key));
            let items = self
                .items
                .into_iter()
                .filter_map(|key| map.ground_sighting(key))
                .collect();
            facts.push(Fact::GroundAppeared { to, items, new });
        }
        if !self.npcs.is_empty() {
            facts.push(Fact::NpcsAppeared { to, npcs: self.npcs });
        }
        if !self.monsters.is_empty() {
            let monsters = self.monsters.into_iter().map(|key| map.monsters[&key]).collect();
            facts.push(Fact::MonstersAppeared { to, monsters });
        }
        if !self.players.is_empty() {
            let who = self.players.into_iter().map(|id| map.sighting(id)).collect();
            facts.push(Fact::Appeared { to, who });
        }
    }
}
