use std::sync::Arc;

use game::{Cell, MapNumber};
use muna::{
    Character, GmContext, Limits, ListenerError, MOVE_PERMISSION, MoveContext, MoveDecision, MoveDestination, Player,
    Stats,
};
use storage::StoredCharacter;
use tokio::time::timeout_at;
use tokio_util::task::AbortOnDropHandle;
use tracing::warn;

use super::request::MoveRequest;
use super::rules::MoveRules;
use super::{MoveActor, MoveAudit, MoveService, NO_PERMISSION, UNAVAILABLE};
use crate::presence::{TravelDestination, TravelError};
use crate::world_thread::OnlineTarget;

pub(super) enum Outcome {
    Moved,
    Denied(String),
    Reply(String),
}

struct MovePlan<'a> {
    target: OnlineTarget,
    map: MapNumber,
    map_name: &'a str,
    cell: Cell,
    staff: bool,
}

pub(super) struct MoveGrant {
    pub(super) active: bool,
    pub(super) permitted: bool,
}

/// Everything a filter is lent for one decision, owned so that it can leave the thread.
pub(super) struct FilterCall {
    pub(super) command: String,
    pub(super) world: u16,
    pub(super) character: Character,
    pub(super) grant: MoveGrant,
    pub(super) map: String,
    pub(super) cell: Cell,
    pub(super) target: Option<String>,
}

impl FilterCall {
    /// None when the command no longer resolves to `/move`.
    pub(super) fn run(&self, rules: &MoveRules, limits: Limits) -> Option<Result<MoveDecision, ListenerError>> {
        let route = rules
            .registry
            .resolve(&self.command)
            .filter(|route| route.name() == "move")?;
        let permissions = [(MOVE_PERMISSION, self.grant.permitted)];
        let gm = GmContext {
            gm_active: self.grant.active,
            permissions: &permissions,
        };
        let destination = MoveDestination {
            map: &self.map,
            x: u16::from(self.cell.x),
            y: u16::from(self.cell.y),
        };
        let context = MoveContext {
            target: self.target.as_deref(),
            destination,
        };
        let player = Player {
            character: &self.character,
            world: self.world,
        };
        Some(route.execute_move(player, gm, context, limits))
    }
}

impl MoveService {
    pub(super) async fn run(
        &self,
        actor: &mut MoveActor<'_>,
        command: &str,
        request: MoveRequest<'_>,
        audit: &mut Option<MoveAudit>,
    ) -> Result<Outcome, &'static str> {
        let grant = self.authorize(actor, request).await?;
        let (character, zen) = actor
            .presence
            .move_character(actor.connection.player)
            .await
            .ok_or(UNAVAILABLE)?;
        let plan = self.plan(actor, request).await?;
        let decision = self
            .evaluate(command, &plan, self.character(&character, zen), grant)
            .await?;
        match decision {
            MoveDecision::Allow { zen } => self.apply(actor, plan, zen, audit).await,
            MoveDecision::Deny(reason) => Ok(Outcome::Denied(reason)),
            MoveDecision::Reply(text) => Ok(Outcome::Reply(text)),
        }
    }

    async fn authorize(&self, actor: &mut MoveActor<'_>, request: MoveRequest<'_>) -> Result<MoveGrant, &'static str> {
        match request {
            MoveRequest::Travel { .. } if !self.rules.travel_enabled => {
                return Err("Travel is disabled in this world.");
            }
            MoveRequest::Staff(_) if !*actor.gm_active => return Err(NO_PERMISSION),
            _ => {}
        }
        let permitted = self.may_move(actor).await?;
        if matches!(request, MoveRequest::Staff(_)) && !permitted {
            return Err(NO_PERMISSION);
        }
        Ok(MoveGrant {
            active: *actor.gm_active,
            permitted,
        })
    }

    async fn plan(&self, actor: &MoveActor<'_>, request: MoveRequest<'_>) -> Result<MovePlan<'_>, &'static str> {
        let (map, staff) = match request {
            MoveRequest::Travel { map } => (map, None),
            MoveRequest::Staff(staff) => (staff.map, Some(staff)),
        };
        let (map, map_name) = self.rules.routes.resolve(map).ok_or("Unknown map.")?;
        let cell = match staff {
            Some(staff) => staff.cell()?,
            None => self
                .rules
                .routes
                .arrival(map)
                .ok_or("This map has no travel destination.")?,
        };
        actor
            .world
            .validate_arrival(map, cell)
            .await
            .map_err(|_| UNAVAILABLE)?
            .map_err(|_| "The destination is not walkable.")?;
        let name = staff.map(|staff| staff.target);
        let target = actor
            .world
            .online_target(actor.connection, name)
            .await
            .map_err(|_| UNAVAILABLE)?
            .ok_or("The character is unavailable for travel.")?;
        Ok(MovePlan {
            target,
            map,
            map_name,
            cell,
            staff: staff.is_some(),
        })
    }

    async fn evaluate(
        &self,
        command: &str,
        plan: &MovePlan<'_>,
        character: Character,
        grant: MoveGrant,
    ) -> Result<MoveDecision, &'static str> {
        let limits = self.rules.budget.start().map_err(|problem| {
            warn!(%problem, "cannot start move rules");
            UNAVAILABLE
        })?;
        let rules = Arc::clone(&self.rules);
        let call = FilterCall {
            command: command.to_owned(),
            world: self.world_id,
            character,
            grant,
            map: plan.map_name.to_owned(),
            cell: plan.cell,
            target: plan.staff.then(|| plan.target.name.clone()),
        };
        let worker = AbortOnDropHandle::new(tokio::task::spawn_blocking(move || call.run(&rules, limits)));
        match timeout_at(limits.deadline.into(), worker).await {
            Ok(Ok(Some(Ok(decision)))) => Ok(decision),
            failure => {
                warn!(?failure, "move rules did not return a decision");
                Err(UNAVAILABLE)
            }
        }
    }

    async fn apply(
        &self,
        actor: &mut MoveActor<'_>,
        plan: MovePlan<'_>,
        zen: u32,
        audit: &mut Option<MoveAudit>,
    ) -> Result<Outcome, &'static str> {
        let MovePlan {
            target,
            map,
            cell,
            staff,
            ..
        } = plan;
        let destination = TravelDestination { target, map, cell };
        if staff {
            if zen != 0 {
                return Err("Staff moves cannot charge Zen.");
            }
            return self.apply_staff(actor, destination, audit).await;
        }
        actor
            .presence
            .pay_for_travel(actor.connection.player, destination, zen)
            .await
            .map(|()| Outcome::Moved)
            .map_err(|error| travel_failure(&error))
    }

    async fn apply_staff(
        &self,
        actor: &mut MoveActor<'_>,
        destination: TravelDestination,
        audit: &mut Option<MoveAudit>,
    ) -> Result<Outcome, &'static str> {
        if !*actor.gm_active {
            return Err(NO_PERMISSION);
        }
        let rules = Arc::clone(&self.rules);
        let audit = audit.take();
        let result = actor
            .presence
            .move_staff(
                destination,
                move |grants| rules.staff.as_ref().is_some_and(|roles| roles.may_move(grants)),
                move |result| {
                    if let Some(mut audit) = audit {
                        audit.outcome = match result {
                            Ok(()) => "moved",
                            Err(error) => travel_failure(error),
                        };
                    }
                },
            )
            .await;
        if matches!(result, Err(TravelError::Forbidden)) {
            *actor.gm_active = false;
        }
        result.map(|()| Outcome::Moved).map_err(|error| travel_failure(&error))
    }

    fn character(&self, row: &StoredCharacter, zen: u64) -> Character {
        Character {
            name: row.name.clone(),
            class: row.class.clone(),
            level: row.level,
            zen: u32::try_from(zen).unwrap_or(u32::MAX),
            resets: 0,
            vip: 0,
            unspent_points: u32::from(row.unspent_stat_points),
            stats: Stats {
                strength: u32::from(row.strength),
                agility: u32::from(row.agility),
                vitality: u32::from(row.vitality),
                energy: u32::from(row.energy),
                command: self
                    .command_classes
                    .contains(&row.class)
                    .then(|| u32::from(row.command)),
            },
        }
    }
}

fn travel_failure(error: &TravelError) -> &'static str {
    match error {
        TravelError::Funds => "Not enough Zen to travel.",
        TravelError::Forbidden => NO_PERMISSION,
        TravelError::NotPlaying | TravelError::Unavailable => UNAVAILABLE,
    }
}
