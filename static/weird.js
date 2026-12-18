// Weird Rules: the live subset of the scoring engine, ported from
// src/weird/engine.rs so the scoreboard can rescore Sleeper's live points in
// the browser. Inputs and outputs are the serde JSON of the Rust types
// (RuleDraw, Lineup, WeekContext -> MatchupResult / TeamResult).
//
// Only rules computable from Sleeper's live base points are implemented here;
// raw-stat and game-result rules are scored by the weekly job and show each
// player at his base points with "final after games".
//
// Parity with Rust matters more than elegance: the same operations in the same
// order, 2-decimal rounding half away from zero, comparisons at 2 decimals,
// the first line winning a tie. tests/js/weird.test.mjs checks every vector in
// tests/fixtures/weird_vectors.json, which the Rust engine writes.
(function (root, factory) {
  "use strict";
  var api = factory();
  if (typeof module === "object" && module.exports) module.exports = api;
  else root.WeirdEngine = api;
})(typeof window !== "undefined" ? window : typeof self !== "undefined" ? self : this, function () {
  "use strict";

  var LIVE = [
    "opposite_day",
    "highlander",
    "weakest_link",
    "robin_hood",
    "slot_battles",
    "price_is_right",
    "spotlight",
    "road_warriors",
    "prime_time",
    "late_round_heroes",
    "rookie_week",
    "division_rivals",
    "mutually_assured_destruction",
    "flex_captain",
    "jersey_roulette",
    "scrabble_week",
  ];

  function has(obj, key) {
    return obj != null && key != null && Object.prototype.hasOwnProperty.call(obj, key);
  }

  function isLive(ruleId) {
    return LIVE.indexOf(ruleId) !== -1;
  }

  // Rust's f64::round rounds half away from zero; Math.round rounds half up.
  // Negative zero comes back as 0.
  function round2(x) {
    var v = x * 100;
    var r = (v < 0 ? -Math.round(-v) : Math.round(v)) / 100;
    return r === 0 ? 0 : r;
  }

  // Scores compare at Sleeper's precision (2 decimals). 1 means a > b.
  function cmpF(a, b) {
    var x = round2(a);
    var y = round2(b);
    return x > y ? 1 : x < y ? -1 : 0;
  }

  function fmt(x) {
    return round2(x).toFixed(2);
  }

  // ---- Scrabble -------------------------------------------------------------

  var TILES = {};
  [
    ["AEIOULNSTR", 1],
    ["DG", 2],
    ["BCMP", 3],
    ["FHVWY", 4],
    ["K", 5],
    ["JX", 8],
    ["QZ", 10],
  ].forEach(function (group) {
    for (var i = 0; i < group[0].length; i++) TILES[group[0].charAt(i)] = group[1];
  });

  // Tile values of standard English Scrabble; anything but A-Z scores 0.
  function scrabbleValue(word) {
    var total = 0;
    for (var i = 0; i < word.length; i++) {
      var c = word.charAt(i);
      if (/[A-Za-z]/.test(c)) total += TILES[c.toUpperCase()] || 0;
    }
    return total;
  }

  var SUFFIXES = ["jr", "jr.", "sr", "sr.", "ii", "iii", "iv"];

  // The last name without a generational suffix.
  function scrabbleName(lastName) {
    return String(lastName || "")
      .split(/\s+/)
      .filter(function (w) {
        if (!w) return false;
        var lower = w.replace(/[A-Z]/g, function (c) {
          return c.toLowerCase();
        });
        return SUFFIXES.indexOf(lower) === -1;
      })
      .join(" ");
  }

  // ---- Per-player points ----------------------------------------------------

  var UNKNOWN = {
    name: "",
    last_name: "",
    position: "",
    nfl_team: null,
    number: null,
    years_exp: null,
    draft_round: null,
  };

  function playerInfo(ctx, pid) {
    return pid != null && has(ctx.players, pid) ? ctx.players[pid] : UNKNOWN;
  }

  function teamGame(ctx, info) {
    return info.nfl_team != null && has(ctx.games, info.nfl_team) ? ctx.games[info.nfl_team] : null;
  }

  function times(base, mult, why) {
    return [base * mult, fmt(base) + " x " + mult + " (" + why + ")"];
  }

  function plain(base) {
    return [base, fmt(base)];
  }

  // NFL teams with at least one starter in both lineups.
  function sharedNflTeams(a, b, ctx) {
    function teams(lineup) {
      var set = {};
      lineup.slots.forEach(function (s) {
        if (s.player_id == null || !has(ctx.players, s.player_id)) return;
        var t = ctx.players[s.player_id].nfl_team;
        if (t != null) set[t] = true;
      });
      return set;
    }
    var ta = teams(a);
    var tb = teams(b);
    var shared = {};
    Object.keys(ta).forEach(function (t) {
      if (has(tb, t)) shared[t] = true;
    });
    return shared;
  }

  function rulePoints(draw, slot, info, ctx, madTeams) {
    var base = slot.base;
    var game = teamGame(ctx, info);
    switch (draw.rule) {
      case "opposite_day":
        return base === 0 ? [25, "scored exactly 0, counts as 25"] : plain(base);
      case "spotlight":
        if (draw.spotlight != null && draw.spotlight === info.position) {
          return times(base, 3, draw.spotlight + " in the spotlight");
        }
        return plain(base);
      case "road_warriors":
        if (!game) return [0, "no game (bye)"];
        return game.home
          ? times(base, 0.5, "home vs " + game.opponent)
          : times(base, 2, "away at " + game.opponent);
      case "prime_time":
        return game && game.standalone ? times(base, 3, "standalone game") : plain(base);
      case "late_round_heroes": {
        var round = info.draft_round;
        var why = "drafted round " + round;
        if (round == null) {
          round = ctx.last_round;
          why = "waiver add, counts as round " + round;
        }
        return times(base, 1 + 0.1 * (round - 1), why);
      }
      case "rookie_week":
        return info.years_exp === 0 && info.position !== "DEF" ? times(base, 3, "rookie") : plain(base);
      case "division_rivals":
        return game && game.division ? times(base, 2, "division game vs " + game.opponent) : plain(base);
      case "mutually_assured_destruction":
        if (info.nfl_team != null && has(madTeams, info.nfl_team)) {
          return [0, "0 (both teams start " + info.nfl_team + ")"];
        }
        return plain(base);
      case "flex_captain":
        return slot.slot === "FLEX" ? times(base, 3, "FLEX captain") : times(base, 0.5, "not the FLEX");
      case "jersey_roulette": {
        if (info.position === "DEF") return [base, fmt(base) + " (DEF always counts)"];
        var wantEven = draw.parity === "even";
        var n = info.number;
        if (n == null) return [0, "0 (no jersey number)"];
        return (n % 2 === 0) === wantEven ? [base, fmt(base) + " (#" + n + ")"] : [0, "0 (#" + n + ")"];
      }
      case "scrabble_week": {
        var word = scrabbleName(info.last_name);
        var value = scrabbleValue(word);
        return times(base, value / 10, word + " = " + value);
      }
      default:
        return plain(base);
    }
  }

  function playerLine(draw, slot, ctx, madTeams) {
    var pid = slot.player_id == null ? null : slot.player_id;
    var info = playerInfo(ctx, pid);
    var name = pid == null ? "Empty" : info.name ? info.name : pid;
    var pn;
    if (!isLive(draw.rule)) {
      pn = [slot.base, fmt(slot.base) + " (final after games)"];
    } else if (pid == null) {
      pn = draw.rule === "opposite_day" ? [25, "empty slot counts as 25"] : [0, "empty slot"];
    } else {
      pn = rulePoints(draw, slot, info, ctx, madTeams);
    }
    return {
      slot: slot.slot,
      player_id: pid,
      name: name,
      position: info.position,
      nfl_team: info.nfl_team == null ? null : info.nfl_team,
      base: slot.base,
      points: round2(pn[0]),
      note: pn[1],
      counts: true,
    };
  }

  // ---- Team scores ----------------------------------------------------------

  function isKdefLine(line) {
    return line.position === "K" || line.position === "DEF" || line.slot === "K" || line.slot === "DEF";
  }

  // The highest-scoring starter (first one on a tie), or -1.
  function topIndex(lines) {
    var best = -1;
    for (var i = 0; i < lines.length; i++) {
      if (lines[i].player_id == null) continue;
      if (best === -1 || lines[i].points > lines[best].points) best = i;
    }
    return best;
  }

  function total(lines) {
    var sum = 0;
    for (var i = 0; i < lines.length; i++) if (lines[i].counts) sum += lines[i].points;
    return sum;
  }

  function normalTotal(lineup) {
    var sum = 0;
    for (var i = 0; i < lineup.slots.length; i++) sum += lineup.slots[i].base;
    return sum;
  }

  function onlyLine(lines, keep) {
    for (var i = 0; i < lines.length; i++) lines[i].counts = i === keep;
  }

  // Score one team. `opponent` (a Lineup or null) is needed by Robin Hood,
  // Slot Battles and Mutually Assured Destruction.
  function scoreTeam(draw, lineup, opponent, ctx) {
    var normal = normalTotal(lineup);
    var madTeams =
      draw.rule === "mutually_assured_destruction" && opponent ? sharedNflTeams(lineup, opponent, ctx) : {};
    var lines = lineup.slots.map(function (slot) {
      return playerLine(draw, slot, ctx, madTeams);
    });
    var score;
    var summary = "";
    var i;

    if (!isLive(draw.rule)) {
      score = total(lines);
      summary = "Final after games: base points shown until then";
    } else if (draw.rule === "highlander") {
      var best = topIndex(lines);
      onlyLine(lines, best);
      score = best === -1 ? 0 : lines[best].points;
      summary = "Top starter only: " + (best === -1 ? "no starters" : lines[best].name);
    } else if (draw.rule === "weakest_link") {
      var worst = -1;
      for (i = 0; i < lines.length; i++) {
        if (isKdefLine(lines[i])) continue;
        if (worst === -1 || lines[i].points < lines[worst].points) worst = i;
      }
      onlyLine(lines, worst);
      score = worst === -1 ? 0 : lines[worst].points;
      var who = "no starters";
      if (worst !== -1) {
        who = lines[worst].player_id != null ? lines[worst].name : "empty " + lines[worst].slot + " slot";
      }
      summary = "Lowest non-K/DEF starter: " + who;
    } else if (draw.rule === "robin_hood") {
      var own = topIndex(lines);
      var given = 0;
      if (own !== -1) {
        lines[own].counts = false;
        lines[own].note = fmt(lines[own].base) + " given to the opponent";
        given = lines[own].points;
      }
      var received = 0;
      if (opponent) {
        var oppLines = opponent.slots.map(function (slot) {
          return playerLine(draw, slot, ctx, {});
        });
        var theirs = topIndex(oppLines);
        received = theirs === -1 ? 0 : oppLines[theirs].points;
      }
      score = total(lines) + received;
      summary =
        fmt(score - received) +
        " without own top starter (" +
        fmt(given) +
        ") + " +
        fmt(received) +
        " from the opponent's";
    } else if (draw.rule === "slot_battles") {
      if (opponent) {
        var won = 0;
        var n = Math.min(lines.length, opponent.slots.length);
        for (i = 0; i < n; i++) {
          var line = lines[i];
          var other = opponent.slots[i].base;
          var ord = cmpF(line.base, other);
          if (ord > 0) {
            won += 1;
            line.note = "won the " + line.slot + " slot (" + fmt(line.base) + " vs " + fmt(other) + ")";
          } else if (ord < 0) {
            line.note = "lost the " + line.slot + " slot (" + fmt(line.base) + " vs " + fmt(other) + ")";
          } else {
            line.note = "tied the " + line.slot + " slot (" + fmt(line.base) + ")";
          }
        }
        score = won;
        summary = won + " slots won; " + fmt(normal) + " total points break a tie";
      } else {
        score = 0;
        summary = "No opponent";
      }
    } else if (draw.rule === "price_is_right") {
      score = total(lines);
      summary =
        score > draw.target
          ? "Over " + draw.target + " by " + fmt(score - draw.target)
          : fmt(draw.target - score) + " under " + draw.target;
    } else {
      score = total(lines);
    }

    return {
      roster_id: lineup.roster_id,
      lines: lines,
      score: round2(score),
      normal: round2(normal),
      summary: summary,
    };
  }

  // ---- Matchups -------------------------------------------------------------

  // Who wins: [ordering, decided_by]; ordering 1 means `a`.
  function compare(draw, a, b) {
    var rule;
    if (draw.rule === "opposite_day") {
      rule = cmpF(b.score, a.score);
    } else if (draw.rule === "price_is_right") {
      var ba = a.score > draw.target;
      var bb = b.score > draw.target;
      if (!ba && bb) rule = 1;
      else if (ba && !bb) rule = -1;
      else if (!ba && !bb) rule = cmpF(a.score, b.score);
      else rule = cmpF(b.score, a.score);
    } else {
      rule = cmpF(a.score, b.score);
    }
    if (rule !== 0) return [rule, "rule"];
    var normal = cmpF(a.normal, b.normal);
    if (normal === 0) return [0, "tie"];
    return [normal, draw.rule === "slot_battles" ? "slot_total" : "normal_scoring"];
  }

  // Values for Sleeper's commissioner score editor: the higher value wins
  // there, so lower-wins rules are inverted; a tie broken by normal scoring
  // gives the winner 0.01 more.
  function exportValues(draw, a, b, ord) {
    function raw(t) {
      if (draw.rule === "opposite_day") return 1000 - t.score;
      if (draw.rule === "price_is_right") {
        return t.score <= draw.target ? 1000 - (draw.target - t.score) : 500 - (t.score - draw.target);
      }
      return t.score;
    }
    var va = round2(raw(a));
    var vb = round2(raw(b));
    if (ord > 0 && va <= vb) va = round2(vb + 0.01);
    else if (ord < 0 && vb <= va) vb = round2(va + 0.01);
    else if (ord === 0) vb = va;
    return [va, vb];
  }

  // Score a head-to-head matchup. `matchupId` defaults to the lineups' own.
  function scoreMatchup(draw, a, b, ctx, matchupId) {
    var ta = scoreTeam(draw, a, b, ctx);
    var tb = scoreTeam(draw, b, a, ctx);
    var cmp = compare(draw, ta, tb);
    var ord = cmp[0];
    var id = matchupId;
    if (id == null) id = a.matchup_id != null ? a.matchup_id : b.matchup_id != null ? b.matchup_id : 0;
    return {
      matchup_id: id,
      teams: [ta, tb],
      winner: ord > 0 ? ta.roster_id : ord < 0 ? tb.roster_id : null,
      decided_by: cmp[1],
      export: exportValues(draw, ta, tb, ord),
    };
  }

  return {
    LIVE_RULES: LIVE.slice(),
    isLive: isLive,
    round2: round2,
    scoreMatchup: scoreMatchup,
    scoreTeam: scoreTeam,
    compare: compare,
    exportValues: exportValues,
    sharedNflTeams: sharedNflTeams,
    scrabbleValue: scrabbleValue,
    scrabbleName: scrabbleName,
  };
});
