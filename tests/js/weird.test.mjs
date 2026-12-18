// The browser Weird Rules engine (static/weird.js) against the vectors the
// Rust engine writes (tests/fixtures/weird_vectors.json; regenerate with
// UPDATE_WEIRD_VECTORS=1 cargo test --test weird_vectors). Run with
// `node --test tests/js/`.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const require = createRequire(import.meta.url);
const enginePath = fileURLToPath(new URL("../../static/weird.js", import.meta.url));
const W = require(enginePath);
const vectors = JSON.parse(
  readFileSync(new URL("../fixtures/weird_vectors.json", import.meta.url), "utf8"),
);

function check(v) {
  const got = W.scoreMatchup(v.draw, v.a, v.b, v.ctx);
  const want = v.expected;
  assert.equal(got.matchup_id, want.matchup_id, "matchup_id");
  assert.equal(got.winner, want.winner, "winner");
  assert.equal(got.decided_by, want.decided_by, "decided_by");
  assert.deepEqual(got.export, want.export, "export");
  assert.equal(got.teams.length, 2);
  for (let t = 0; t < 2; t++) {
    const g = got.teams[t];
    const w = want.teams[t];
    const who = `team ${t}`;
    assert.equal(g.roster_id, w.roster_id, `${who} roster_id`);
    assert.equal(g.score, w.score, `${who} score`);
    assert.equal(g.normal, w.normal, `${who} normal`);
    assert.equal(typeof g.summary, "string");
    assert.equal(g.lines.length, w.lines.length, `${who} lines`);
    g.lines.forEach((gl, i) => {
      const wl = w.lines[i];
      const where = `${who} line ${i} (${wl.slot})`;
      for (const key of ["slot", "player_id", "name", "position", "nfl_team", "base", "points", "counts"]) {
        assert.equal(gl[key], wl[key], `${where} ${key}`);
      }
      assert.equal(typeof gl.note, "string");
      assert.ok(gl.note.length > 0, `${where} has a note`);
    });
  }
}

test("the vectors file covers every live rule", () => {
  assert.ok(vectors.length > 100);
  const rules = new Set(vectors.map((v) => v.draw.rule));
  for (const rule of W.LIVE_RULES) assert.ok(rules.has(rule), `${rule} has vectors`);
  for (const rule of rules) assert.ok(W.isLive(rule), `${rule} is live`);
});

for (const v of vectors) {
  test(`vector ${v.name}`, () => check(v));
}

test("non-live rules show base points, final after games", () => {
  const v = vectors.find((x) => x.name === "fixture/highlander");
  for (const rule of ["td_or_bust", "air_raid", "garbage_time", "team_spirit"]) {
    assert.equal(W.isLive(rule), false);
    const t = W.scoreTeam({ ...v.draw, rule }, v.a, v.b, v.ctx);
    t.lines.forEach((l) => {
      assert.equal(l.points, l.base);
      assert.equal(l.counts, true);
      assert.match(l.note, /final after games/);
    });
    assert.equal(t.score, t.normal);
  }
});

test("scoreTeam without an opponent", () => {
  const v = vectors.find((x) => x.name === "fixture/slot_battles");
  assert.equal(W.scoreTeam(v.draw, v.a, null, v.ctx).score, 0);
  const rh = vectors.find((x) => x.name === "fixture/robin_hood");
  assert.equal(W.scoreTeam(rh.draw, rh.a, null, rh.ctx).score, 35); // 55 - 20
});

test("round2 matches Rust's half-away-from-zero rounding", () => {
  assert.equal(W.round2(-0.004), 0);
  assert.ok(Object.is(W.round2(-0.004), 0), "no negative zero");
  assert.equal(W.round2(-0.125), -0.13);
  assert.equal(W.round2(0.125), 0.13);
  assert.equal(W.round2(1.005), 1); // 1.005 * 100 is 100.49999999999999
  assert.equal(W.scrabbleName("Harrison Jr."), "Harrison");
  assert.equal(W.scrabbleName("St. Brown"), "St. Brown");
  assert.equal(W.scrabbleValue("McCaffrey"), 24);
});

test("loads as a browser script and sets window.WeirdEngine", () => {
  const window = {};
  vm.runInNewContext(readFileSync(enginePath, "utf8"), { window });
  assert.equal(typeof window.WeirdEngine.scoreMatchup, "function");
  const v = vectors[0];
  assert.equal(
    window.WeirdEngine.scoreMatchup(v.draw, v.a, v.b, v.ctx).winner,
    v.expected.winner,
  );
});
