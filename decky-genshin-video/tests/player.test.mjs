import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";
import { bounds, defaults, indexCatalog, matches, restore } from "../src/model.ts";
import { controlURL, parseReport, playerURL } from "../src/player.ts";

const catalog = JSON.parse(readFileSync(new URL("../src/catalog.json", import.meta.url)));
const episode = { series: catalog[0], part: catalog[0].parts[1] };

test("video snapshot has sequential pages, unique CIDs and sorted in-range cue times", () => {
  assert.equal(new Set(catalog.map(s => s.region)).size, 9);
  assert.equal(new Set(catalog.map(s => s.bvid)).size, 20);
  assert.equal(indexCatalog(catalog).size, 687);
  let cues = 0, indexed = 0;
  for (const { bvid, parts } of catalog) {
    assert.match(bvid, /^BV[A-Za-z0-9]{10}$/);
    for (const [i, p] of parts.entries()) {
      assert.equal(p.page, i + 1);
      assert.ok(Number.isSafeInteger(p.cid) && p.cid > 0 && p.duration > 0 && p.title.trim());
      indexed += Number(!!p.cues.length);
      let last = -1;
      for (const [t, label] of p.cues) {
        assert.ok(Number.isInteger(t) && t >= 0 && t >= last && t < p.duration && label.trim());
        last = t;
        cues++;
      }
    }
  }
  assert.equal(cues, 4840);
  assert.equal(indexed, 603);
  assert.deepEqual(episode.part.cues[1], [44, "神瞳 2"]);
  const chenyu = indexCatalog(catalog).get(27798929901);
  assert.equal(chenyu.part.page, 9);
  assert.deepEqual(chenyu.part.cues.find(c => c[1] === "箱 113"), [457, "箱 113"]);
  assert.ok(catalog[1].parts[49].cues.some(c => c[1] === "箱 604" && c[0] === 117));
});

test("player URL pins a public part and clamps resume offsets", () => {
  const url = new URL(playerURL(episode, 39));
  assert.equal(url.origin + url.pathname, "https://player.bilibili.com/player.html");
  assert.deepEqual(Object.fromEntries(url.searchParams), {
    bvid: "BV1cE4m197fY", cid: "1661259719", p: "2", t: "39", autoplay: "1", muted: "1", danmaku: "0",
  });
  for (const [raw, expected] of [[-10, 0], [NaN, 0], [99999, 332]]) {
    assert.equal(new URL(playerURL(episode, raw)).searchParams.get("t"), String(expected));
  }
});

test("script targets only the selected official player, commands report real media state", async () => {
  const video = { currentTime: 47, duration: 331.8, paused: false, readyState: 4, muted: true,
    pause() { this.paused = true; }, async play() { this.paused = false; } };
  const document = { title: "initial", querySelector: selector => selector === "video" ? video : null };
  const location = { href: "https://example.com/" };
  const settings = { ...defaults().settings, speed: 0.75, volume: 30 };
  let seq = 0;
  function send(command) {
    const code = controlURL(episode, ++seq, command, settings).slice("javascript:".length);
    vm.runInNewContext(code, { document, location, URL });
    return parseReport(document.title, episode, seq, seq - 1)?.report;
  }
  assert.equal(send("toggle"), undefined);
  location.href = playerURL(episode, 0).replace("1661259719", "11");
  assert.equal(send("toggle"), undefined);
  assert.equal(video.paused, false);
  location.href = playerURL(episode, 0);
  assert.equal(send("toggle").phase, "paused");
  assert.equal(video.playbackRate, 0.75);
  assert.equal(video.volume, 0.3);
  assert.equal(video.muted, false);
  assert.equal(send("back").time, 37);
  assert.equal(send("ahead").time, 47);
  assert.equal(send("toggle").phase, "playing");
  await Promise.resolve();
  video.readyState = 2;
  assert.equal(send("poll").phase, "buffering");
  video.currentTime = 3;
  assert.equal(send("back").time, 0);
  video.duration = 90;
  assert.equal(send("poll").phase, "failed");
});

test("ignore arbitrary titles, previous responses, wrong CID and fake early end", () => {
  for (const data of ["old", "LDGV:12:3:playing:40:0", "LDGV:1661259719:5:playing:40:0", "LDGV:1661259719:1:paused:40:1",
    "LDGV:1661259719:3:ended:30:1", "LDGV:1661259719:3:playing:2020:0", "LDGV:1661259719:3:playing:NaN:1"]) {
    assert.equal(parseReport(data, episode, 4, 2), undefined);
  }
  assert.equal(parseReport("LDGV:1661259719:4:ended:331:1", episode, 4, 2).report.phase, "ended");
});

test("valid settings and four corners stay inside the game and clear the menu", () => {
  const save = defaults();
  const s = save.settings;
  assert.equal(s.buttons, false);
  for (const [width, height] of [[1280, 800], [1920, 1080], [800, 500]]) {
    for (const size of ["small", "medium", "large"]) for (const corner of ["tr", "br", "tl", "bl"]) {
      const [x, y, w, h] = bounds(width, height, { ...s, size, corner }, false);
      assert.ok(x > 0 && y > 0 && x + w < width && y + h < height);
      assert.ok(Math.abs(h - w * 9 / 16) <= 0.5);
      assert.equal(x > width / 2, corner.endsWith("r"));
      assert.equal(y > height / 2, corner.startsWith("b"));
      assert.ok(bounds(width, height, { ...s, size, corner }, true)[0] + w < width / 2);
    }
  }
  assert.equal(matches({ name: "原神", id: 0 }, s), false);
  assert.equal(matches({ name: "Genshin Impact", id: 12 }, s), true);
  assert.equal(matches({ name: "自定义", id: 12 }, { ...s, gameId: 12 }), true);
  assert.equal(restore({ ...save, settings: { volume: -1, speed: 8, corner: "constructor" } }).settings.volume, 50);
  assert.throws(() => restore({ ...save, positions: { bad: 10 } }));
  assert.throws(() => restore({ ...save, version: 2 }));
});
