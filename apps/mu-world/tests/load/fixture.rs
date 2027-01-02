use std::net::IpAddr;
use std::path::Path;
use std::time::Duration;

use game::{Cell, MapNumber};
use sqlx::postgres::PgConnectOptions;
use sqlx::{ConnectOptions, PgPool};
use storage::{Creation, Database, NewAccount, NewCharacter, PoolLimits};

use crate::credentials::{PASSWORD_HASH, PERSONAL_CODE_HASH};

pub(super) const GENERATION: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../generations/season-1");
const CENTRAL_ROUTE: Cell = Cell { x: 133, y: 127 };

pub(super) struct Character {
    pub(super) name: String,
    pub(super) cell: Cell,
    pub(super) map: MapNumber,
}

pub(super) fn isolated_url(pool: &PgPool) -> String {
    let options = pool.connect_options();
    require_local_postgres(&options);
    assert!(options.get_database().is_some(), "SQLx isolated database is missing");
    options.to_url_lossy().to_string()
}

pub(super) fn require_local_postgres(options: &PgConnectOptions) {
    let host_is_local = options.get_socket().is_some() || loopback(options.get_host());
    assert!(
        host_is_local
            && options
                .to_url_lossy()
                .query_pairs()
                .all(|(key, value)| key != "hostaddr" || loopback(&value)),
        "load fixtures require local PostgreSQL"
    );
}

fn loopback(host: &str) -> bool {
    host == "localhost"
        || host
            .trim_matches(['[', ']'])
            .parse::<IpAddr>()
            .is_ok_and(|address| address.is_loopback())
}

pub(super) async fn open(url: &str) -> Database {
    let database = Database::connect(
        url,
        PoolLimits {
            connections: 5,
            acquire: Duration::from_secs(5),
        },
    )
    .await
    .expect("open the isolated PostgreSQL fixture");
    database.migrate().await.expect("migrate the isolated fixture");
    database
}

pub(super) async fn seed(database: &Database, players: usize, clustered: usize) -> Vec<Character> {
    let routes = lorencia_routes();
    let mut characters = Vec::with_capacity(players);
    for index in 0..players {
        let cell = if index < clustered {
            CENTRAL_ROUTE
        } else {
            routes[index * routes.len() / players]
        };
        let character = Character {
            name: format!("Load{index:04}"),
            cell,
            map: MapNumber(0),
        };
        create_character(database, &character.defaults()).await;
        characters.push(character);
    }
    characters
}

fn lorencia_routes() -> Vec<Cell> {
    let content = content::load_for_world(Path::new(GENERATION), "repack-1.02i", None, None)
        .map(|server| server.generation)
        .expect("load Lorencia terrain");
    let terrain = &content.maps[&MapNumber(0)].terrain;
    let walkable = |&Cell { x, y }: &Cell| terrain.can_walk(Cell { x, y }) && terrain.can_walk(Cell { x: x + 1, y });
    assert!(walkable(&CENTRAL_ROUTE));
    (78..178)
        .flat_map(|y| (78..178).map(move |x| Cell { x, y }))
        .filter(walkable)
        .collect()
}

impl Character {
    pub(super) fn defaults(&self) -> NewCharacter {
        NewCharacter {
            name: self.name.clone(),
            class: "dark_knight".to_owned(),
            strength: 28,
            agility: 20,
            vitality: 25,
            energy: 10,
            command: 0,
            current_health: 110.0,
            current_mana: 20.0,
            map_number: self.map.0,
            position_x: self.cell.x,
            position_y: self.cell.y,
        }
    }
}

pub(super) async fn create_character(database: &Database, character: &NewCharacter) {
    let NewAccount::Created(account) = database
        .create_account(&character.name, PASSWORD_HASH, PERSONAL_CODE_HASH)
        .await
        .expect("create synthetic account")
    else {
        panic!("expected an unused account in the fixture");
    };
    let result = database
        .create_character(account, character, 5)
        .await
        .expect("seed character");
    assert!(matches!(result, Creation::Created(_)), "{result:?}");
}
