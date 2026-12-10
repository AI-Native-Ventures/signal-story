-- Signal Story Phase 5, training: the five steps a new entrepreneur goes through (three lessons,
-- the quiz and the practice call), what each person has finished, their quiz tries, their
-- practice calls and the guide topics.
--
-- entrepreneur_id points at ss_entrepreneurs (1400). MIGRATION 1407 IS RESERVED for the
-- cross-phase foreign keys; this file has no business_id.
--
-- COST SHAPE (200 entrepreneurs, ten times the 20 expected):
--   ss_training_steps     5 rows, content shipped as seed files. Read whole.
--   ss_guide_topics       a few dozen rows, content shipped as seed files. Read whole, by pos.
--   ss_training_progress  at most 5 rows per person: 1,000 rows. Read by primary key and by
--                         entrepreneur_id (the primary key leads with it).
--   ss_quiz_attempts      a few tries per person: under 1,000 rows. Read by entrepreneur_id,
--                         newest first.
--   ss_practice_calls     a few per person, each with a transcript of at most a few dozen turns
--                         (jsonb, one row). Read by id and by entrepreneur_id, newest first.
--
-- Quiz tries are history: the app role cannot change or delete one. Training content (steps and
-- topics) is shipped as seed files and changed by pull request, so the app role keeps UPDATE on
-- it (a new seed version replaces the text) but cannot delete.

CREATE TABLE ss_training_steps (
    slug        TEXT        PRIMARY KEY CHECK (slug IN ('sell', 'earn', 'call', 'quiz', 'practice')),
    pos         INTEGER     NOT NULL UNIQUE CHECK (pos >= 1),
    kind        TEXT        NOT NULL,
    minutes     INTEGER     CHECK (minutes >= 0),
    body        JSONB       NOT NULL,
    version     INTEGER     NOT NULL DEFAULT 1 CHECK (version >= 1),
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE ss_training_progress (
    entrepreneur_id  UUID        NOT NULL REFERENCES ss_entrepreneurs (id),
    slug             TEXT        NOT NULL REFERENCES ss_training_steps (slug),
    done_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (entrepreneur_id, slug)
);

CREATE TABLE ss_quiz_attempts (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    entrepreneur_id  UUID        NOT NULL REFERENCES ss_entrepreneurs (id),
    score            INTEGER     NOT NULL,
    total            INTEGER     NOT NULL,
    answers          JSONB       NOT NULL,
    passed           BOOLEAN     NOT NULL,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ss_quiz_attempts_score_in_range CHECK (score >= 0 AND score <= total AND total >= 1)
);

CREATE INDEX ss_quiz_attempts_person_idx
    ON ss_quiz_attempts (entrepreneur_id, created_at DESC, id DESC);

CREATE TABLE ss_practice_calls (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    entrepreneur_id  UUID        NOT NULL REFERENCES ss_entrepreneurs (id),
    state            TEXT        NOT NULL DEFAULT 'live' CHECK (state IN ('live', 'done', 'abandoned')),
    transcript       JSONB       NOT NULL DEFAULT '[]'::jsonb,
    checks           JSONB       NOT NULL DEFAULT '{}'::jsonb,
    passed           BOOLEAN     NOT NULL DEFAULT false,
    started_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    ended_at         TIMESTAMPTZ,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX ss_practice_calls_person_idx
    ON ss_practice_calls (entrepreneur_id, started_at DESC, id DESC);

CREATE TABLE ss_guide_topics (
    id           UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    pos          INTEGER     NOT NULL CHECK (pos >= 1),
    title        TEXT        NOT NULL,
    -- The step or screen the topic opens from (a slug or a route), when it has one.
    opens_from   TEXT,
    body         JSONB       NOT NULL,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX ss_guide_topics_pos_idx ON ss_guide_topics (pos);

REVOKE UPDATE, DELETE, TRUNCATE ON TABLE ss_quiz_attempts FROM ss_app;
REVOKE DELETE, TRUNCATE ON TABLE ss_training_steps, ss_practice_calls, ss_guide_topics FROM ss_app;
REVOKE TRUNCATE ON TABLE ss_training_progress FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_training_steps',    'Signal Story single community: the five training steps'),
    ('ss_training_progress', 'Signal Story single community: which training steps a person finished'),
    ('ss_quiz_attempts',     'Signal Story single community: quiz tries, never changed'),
    ('ss_practice_calls',    'Signal Story single community: practice calls with an agent playing the owner'),
    ('ss_guide_topics',      'Signal Story single community: the guide topics');
