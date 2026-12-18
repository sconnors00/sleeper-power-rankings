/* Weird Rules live scoreboard. Reads the week's payload from the page
   (#weird-live-data), polls Sleeper's matchups for the week while games are
   on (every 90 seconds, one request per poll), and scores them with
   WeirdEngine (static/weird.js), the browser copy of the Rust engine's live
   rules. Rules that need raw stats or NFL results show normal points until
   the week locks. Everything is built with textContent: no HTML from data. */
(function () {
  "use strict";
  var POLL_MS = 90 * 1000;
  var API = "https://api.sleeper.app/v1";
  var SHORT = { SUPER_FLEX: "SF", REC_FLEX: "W/T", WRRB_FLEX: "W/R" };

  function el(tag, cls, text) {
    var e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text !== undefined && text !== null) e.textContent = text;
    return e;
  }
  function fmt(x) { return (Math.round(x * 100) / 100).toFixed(2); }

  function lineups(raw, data) {
    return raw.map(function (m) {
      var starters = m.starters || [];
      var pts = m.starters_points || [];
      var all = m.players_points || {};
      return {
        roster_id: m.roster_id,
        matchup_id: m.matchup_id,
        slots: data.slots.map(function (slot, i) {
          var pid = starters[i];
          if (!pid || pid === "0") pid = null;
          var base = 0;
          if (pid) base = pts[i] != null ? pts[i] : (all[pid] != null ? all[pid] : 0);
          return { slot: slot, player_id: pid, base: base };
        })
      };
    });
  }

  function breakdown(team) {
    var table = el("table", "data-table weird-breakdown");
    var head = el("thead");
    var hr = el("tr");
    ["Slot", "Player", "Rule", "Base", "How"].forEach(function (h, i) {
      hr.appendChild(el("th", i === 2 || i === 3 ? "num" : "", h));
    });
    head.appendChild(hr);
    table.appendChild(head);
    var body = el("tbody");
    team.lines.forEach(function (l) {
      var tr = el("tr", l.counts ? "" : "weird-dropped");
      tr.appendChild(el("td", "", SHORT[l.slot] || l.slot));
      var who = el("td", "", l.name + " ");
      if (l.nfl_team) who.appendChild(el("span", "note-inline", l.position + " " + l.nfl_team));
      tr.appendChild(who);
      tr.appendChild(el("td", "num", fmt(l.points)));
      tr.appendChild(el("td", "num", fmt(l.base)));
      tr.appendChild(el("td", "weird-how", l.note));
      body.appendChild(tr);
    });
    table.appendChild(body);
    var wrap = el("div", "table-scroll");
    wrap.appendChild(table);
    return wrap;
  }

  function teamName(data, rid) { return data.teams[rid] || ("Team " + rid); }

  function render(box, data, raw) {
    var E = window.WeirdEngine;
    var ls = lineups(raw, data);
    var ctx = { week: data.week, players: data.players, stats: {}, games: data.games, scoring: data.scoring, last_round: data.last_round };
    box.textContent = "";
    if (!E.isLive(data.draw.rule)) {
      box.appendChild(el("p", "note", "This rule is scored after the games (it needs " +
        (data.rule.liveness === "raw_stats" ? "raw stats" : "NFL results") +
        "). Until then these are normal points; the rule's numbers appear when the week locks."));
    }
    if (data.format === "free_for_all") {
      var teams = ls.map(function (l) { return E.scoreTeam(data.draw, l, null, ctx); });
      var rows = E.rankFreeForAll ? E.rankFreeForAll(data.draw, teams) : teams
        .slice().sort(function (a, b) { return b.score - a.score; })
        .map(function (t, i) { return { roster_id: t.roster_id, rank: i + 1, score: t.score }; });
      var ol = el("ol", "weird-results");
      rows.forEach(function (r) { ol.appendChild(el("li", "", teamName(data, r.roster_id) + " " + fmt(r.score))); });
      box.appendChild(ol);
      return;
    }
    var byId = {};
    ls.forEach(function (l) {
      if (l.matchup_id == null) return;
      (byId[l.matchup_id] = byId[l.matchup_id] || []).push(l);
    });
    Object.keys(byId).sort(function (a, b) { return a - b; }).forEach(function (id) {
      var pair = byId[id];
      if (pair.length !== 2) return;
      var m = E.scoreMatchup(data.draw, pair[0], pair[1], ctx, Number(id));
      var card = el("details", "weird-matchup-live");
      var sum = el("summary");
      [0, 1].forEach(function (i) {
        var t = m.teams[i];
        var side = el("span", m.winner === t.roster_id ? "weird-winner" : "", teamName(data, t.roster_id) + " " + fmt(t.score));
        sum.appendChild(side);
        if (i === 0) sum.appendChild(document.createTextNode(" \u2013 "));
      });
      if (m.decided_by === "normal_scoring") sum.appendChild(el("span", "note-inline", " (tied: normal scoring leads)"));
      if (m.decided_by === "tie") sum.appendChild(el("span", "note-inline", " (tied)"));
      card.appendChild(sum);
      var row = el("div", "card-row");
      m.teams.forEach(function (t) {
        var col = el("div");
        col.appendChild(el("h3", "", teamName(data, t.roster_id) + " \u2013 normal " + fmt(t.normal)));
        col.appendChild(breakdown(t));
        row.appendChild(col);
      });
      card.appendChild(row);
      box.appendChild(card);
    });
  }

  /* Poll only from 30 minutes before the week's first kickoff to 5 hours
     after its last one; otherwise load once. */
  function gameTime(data, now) {
    var k = data.kickoffs || [];
    if (!k.length) return false;
    var t = now / 1000;
    return t >= k[0] - 1800 && t <= k[k.length - 1] + 5 * 3600;
  }

  document.addEventListener("DOMContentLoaded", function () {
    var src = document.getElementById("weird-live-data");
    var box = document.querySelector(".weird-live");
    var status = document.querySelector(".weird-live-status");
    if (!src || !box || !window.WeirdEngine || !window.fetch) return;
    var data;
    try { data = JSON.parse(src.textContent); } catch (e) { return; }
    var timer = null;
    function load() {
      fetch(API + "/league/" + encodeURIComponent(data.league_id) + "/matchups/" + data.week)
        .then(function (r) { if (!r.ok) throw new Error(r.status); return r.json(); })
        .then(function (raw) {
          render(box, data, raw || []);
          var live = gameTime(data, Date.now());
          if (status) status.textContent = (live ? "Live, updates every 90 seconds. " : "") +
            "Updated " + new Date().toLocaleTimeString() + (data.locked ? ". Final results are locked." : ".");
        })
        .catch(function () { if (status) status.textContent = "Couldn't reach Sleeper; retrying."; });
    }
    load();
    timer = setInterval(function () {
      if (document.hidden || !gameTime(data, Date.now())) return;
      load();
    }, POLL_MS);
    document.addEventListener("visibilitychange", function () {
      if (!document.hidden && gameTime(data, Date.now())) load();
    });
    window.addEventListener("pagehide", function () { clearInterval(timer); });
  });
})();
