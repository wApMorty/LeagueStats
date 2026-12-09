-- Schéma de data/db.db (lecture seule, 2026-12-09), Alembic head c4e9a1f7b2d3.
-- Généré par : sqlite3 "file:data/db.db?mode=ro" "SELECT sql || ';' FROM sqlite_master WHERE sql IS NOT NULL AND name <> 'sqlite_sequence' ORDER BY name"
-- Aucune donnée : DDL seul (SPEC-62 §4.6).
CREATE TABLE alembic_version (
	version_num VARCHAR(32) NOT NULL, 
	CONSTRAINT alembic_version_pkc PRIMARY KEY (version_num)
);
CREATE TABLE champion_lanes (
	champion INTEGER NOT NULL, 
	lane TEXT NOT NULL, 
	share FLOAT NOT NULL, 
	PRIMARY KEY (champion, lane), 
	FOREIGN KEY(champion) REFERENCES champions (id) ON DELETE CASCADE
);
CREATE TABLE champion_scores (
            id INTEGER NOT NULL,
            lane TEXT NOT NULL DEFAULT 'all',
            avg_delta2 REAL,
            variance REAL,
            coverage REAL,
            peak_impact REAL,
            volatility REAL,
            target_ratio REAL,
            PRIMARY KEY (id, lane),
            FOREIGN KEY (id) REFERENCES champions(id) ON DELETE CASCADE
        );
CREATE TABLE "champions" (
                        id INTEGER PRIMARY KEY,
                        key TEXT,
                        name TEXT NOT NULL,
                        title TEXT,
                        created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
                        updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
                    );
CREATE TABLE coaching_goals (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            metric TEXT NOT NULL,
            role TEXT NOT NULL,
            target REAL NOT NULL,
            origin TEXT NOT NULL,
            status TEXT NOT NULL,
            started_utc TEXT NOT NULL,
            acquired_utc TEXT
        , reference TEXT NOT NULL DEFAULT 'norm');
CREATE TABLE db_meta (
	"key" TEXT NOT NULL, 
	value TEXT NOT NULL, 
	updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP, 
	PRIMARY KEY ("key")
);
CREATE TABLE game_findings (
            game_id INTEGER NOT NULL,
            metric TEXT NOT NULL,
            polarity TEXT NOT NULL,
            z REAL NOT NULL,
            reference TEXT NOT NULL,
            rank INTEGER NOT NULL,
            PRIMARY KEY (game_id, metric)
        );
CREATE TABLE game_impact (
            game_id INTEGER NOT NULL,
            participant_id INTEGER NOT NULL,
            event_time_ms INTEGER NOT NULL,
            event_type TEXT NOT NULL,
            delta_p REAL NOT NULL,
            model_version TEXT NOT NULL
        );
CREATE TABLE game_metrics (
            game_id INTEGER NOT NULL,
            participant_id INTEGER NOT NULL,
            metric TEXT NOT NULL,
            is_player INTEGER NOT NULL DEFAULT 0,
            role TEXT,
            champion_id INTEGER,
            value REAL NOT NULL,
            norm_mean REAL,
            norm_sd REAL,
            norm_n INTEGER,
            z_norm REAL,
            objective_value REAL,
            objective_sd REAL,
            objective_source TEXT,
            z_objective REAL,
            grid_version INTEGER,
            PRIMARY KEY (game_id, participant_id, metric)
        );
CREATE TABLE game_plans (
    id INTEGER PRIMARY KEY,
    champion INTEGER NOT NULL,
    role TEXT NOT NULL,
    opponent INTEGER NOT NULL DEFAULT 0,
    identity TEXT,
    power_spikes TEXT,
    prio_1 TEXT CHECK (prio_1 IN ('moi', 'lui', 'egal')),
    prio_2 TEXT CHECK (prio_2 IN ('moi', 'lui', 'egal')),
    prio_3 TEXT CHECK (prio_3 IN ('moi', 'lui', 'egal')),
    prio_note TEXT,
    wave_plan TEXT CHECK (wave_plan IN
        ('crash_2', 'crash_3', 'crash_5', 'slow_push', 'freeze', 'let_push')),
    wave_note TEXT,
    threats TEXT,
    mid_game TEXT,
    source TEXT,
    updated_utc TEXT NOT NULL,
    UNIQUE (champion, role, opponent)
);
CREATE TABLE game_records (
            game_id INTEGER PRIMARY KEY,
            queue_id INTEGER NOT NULL,
            game_creation_utc TEXT NOT NULL,
            duration_s INTEGER,
            player_participant_id INTEGER,
            raw_game TEXT NOT NULL,
            raw_timeline TEXT,
            raw_eog TEXT,
            captured_utc TEXT NOT NULL
        , puuid TEXT);
CREATE TABLE goal_verdicts (
            goal_id INTEGER NOT NULL,
            game_id INTEGER NOT NULL,
            value REAL NOT NULL,
            held INTEGER NOT NULL,
            PRIMARY KEY (goal_id, game_id)
        );
CREATE INDEX idx_champions_name ON champions(name);
CREATE INDEX idx_champions_name_nocase ON champions(name COLLATE NOCASE);
CREATE INDEX idx_game_impact_game ON game_impact(game_id);
CREATE INDEX idx_game_metrics_role_metric ON game_metrics(role, metric);
CREATE INDEX idx_game_records_puuid ON game_records(puuid, game_creation_utc);
CREATE INDEX idx_matchups_champion ON matchups(champion);
CREATE INDEX idx_matchups_champion_lane_pickrate ON matchups(champion, lane, pickrate);
CREATE INDEX idx_matchups_champion_pickrate ON matchups(champion, pickrate);
CREATE INDEX idx_matchups_enemy ON matchups(enemy);
CREATE INDEX idx_matchups_enemy_lane_pickrate ON matchups(enemy, lane, pickrate);
CREATE INDEX idx_matchups_enemy_pickrate ON matchups(enemy, pickrate);
CREATE INDEX idx_matchups_pickrate ON matchups(pickrate);
CREATE UNIQUE INDEX idx_matchups_unique ON matchups(champion, enemy, lane);
CREATE INDEX idx_pool_bans_pool ON pool_ban_recommendations (pool_name);
CREATE INDEX idx_pool_bans_threat ON pool_ban_recommendations (pool_name, threat_score);
CREATE UNIQUE INDEX idx_predictions_game_id ON predictions(game_id) WHERE game_id IS NOT NULL;
CREATE INDEX idx_predictions_model_version ON predictions (model_version);
CREATE INDEX idx_predictions_puuid ON predictions(puuid);
CREATE UNIQUE INDEX idx_rank_snapshots_game_id ON rank_snapshots(game_id) WHERE game_id IS NOT NULL;
CREATE INDEX idx_rank_snapshots_puuid ON rank_snapshots(puuid, id);
CREATE INDEX idx_synergies_ally ON synergies(ally);
CREATE INDEX idx_synergies_ally_lane_pickrate ON synergies(ally, lane, pickrate);
CREATE INDEX idx_synergies_ally_pickrate ON synergies(ally, pickrate);
CREATE INDEX idx_synergies_champion ON synergies(champion);
CREATE INDEX idx_synergies_champion_lane_pickrate ON synergies(champion, lane, pickrate);
CREATE INDEX idx_synergies_champion_pickrate ON synergies(champion, pickrate);
CREATE INDEX idx_synergies_pickrate ON synergies(pickrate);
CREATE UNIQUE INDEX idx_synergies_unique ON synergies(champion, ally, lane);
CREATE TABLE matchups (
            id INTEGER PRIMARY KEY,
            champion INTEGER NOT NULL,
            enemy INTEGER NOT NULL,
            winrate REAL NOT NULL,
            delta1 REAL NOT NULL,
            delta2 REAL NOT NULL,
            pickrate REAL NOT NULL,
            games INTEGER NOT NULL,
            lane TEXT,
            FOREIGN KEY (champion) REFERENCES champions(id) ON DELETE CASCADE,
            FOREIGN KEY (enemy) REFERENCES champions(id) ON DELETE CASCADE
        );
CREATE TABLE parsing_progress (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    session_id INTEGER NOT NULL,
                    champion_name TEXT NOT NULL,
                    parsed_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
                    matchups_count INTEGER DEFAULT 0,
                    FOREIGN KEY (session_id) REFERENCES parsing_sessions(id) ON DELETE CASCADE,
                    UNIQUE(session_id, champion_name)
                );
CREATE TABLE parsing_sessions (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    session_name TEXT NOT NULL,
                    patch_version TEXT,
                    total_champions INTEGER NOT NULL,
                    completed_champions INTEGER DEFAULT 0,
                    status TEXT DEFAULT 'in_progress',
                    started_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
                    completed_at TIMESTAMP,
                    UNIQUE(session_name)
                );
CREATE TABLE pool_ban_recommendations (
                    id INTEGER NOT NULL,
                    pool_name TEXT NOT NULL,
                    enemy_champion TEXT NOT NULL,
                    threat_score FLOAT NOT NULL,
                    best_response_delta2 FLOAT NOT NULL,
                    best_response_champion TEXT NOT NULL,
                    matchups_count INTEGER NOT NULL,
                    updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
                    PRIMARY KEY (id),
                    UNIQUE (pool_name, enemy_champion)
                );
CREATE TABLE predictions (
	id INTEGER NOT NULL, 
	created_utc TEXT NOT NULL, 
	ally_champions TEXT NOT NULL, 
	enemy_champions TEXT NOT NULL, 
	ally_lanes TEXT, 
	predicted_probability FLOAT NOT NULL, 
	model_version TEXT NOT NULL, 
	outcome INTEGER, game_id INTEGER, strategy TEXT, puuid TEXT, recommended_champion_id INTEGER, picked_champion_id INTEGER, adherence_gap_pts REAL, 
	PRIMARY KEY (id)
);
CREATE TABLE rank_snapshots (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            captured_utc TEXT NOT NULL,
            queue TEXT NOT NULL,
            tier TEXT NOT NULL,
            division TEXT,
            lp INTEGER NOT NULL,
            wins INTEGER,
            losses INTEGER,
            lp_delta INTEGER,
            game_id INTEGER
        , puuid TEXT);
CREATE TABLE synergies (
            id INTEGER PRIMARY KEY,
            champion INTEGER NOT NULL,
            ally INTEGER NOT NULL,
            winrate REAL NOT NULL,
            delta1 REAL NOT NULL,
            delta2 REAL NOT NULL,
            pickrate REAL NOT NULL,
            games INTEGER NOT NULL,
            lane TEXT,
            FOREIGN KEY (champion) REFERENCES champions(id) ON DELETE CASCADE,
            FOREIGN KEY (ally) REFERENCES champions(id) ON DELETE CASCADE
        );
