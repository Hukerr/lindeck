import test from "node:test";
import assert from "node:assert/strict";
import vm from "node:vm";
import { defaults, restore } from "../src/model.ts";
import { controlURL, parseReport, playerURL } from "../src/player.ts";

const episode = { series: { bvid: "BV1cE4m197fY" }, part: { page: 2, cid: 1661259719, duration: 333 } };

function player({ guest = false, badged = [], disabled = [], showBar = true, showMenu = true } = {}) {
  const clicks = [];
  let seq = 0;
  const video = { readyState: 4, duration: 331.8, currentTime: 44, videoHeight: 360, paused: false };
  const menu = {
    dataset: {},
    querySelector(selector) {
      if (selector.endsWith("badge-needlogin")) return guest ? {} : null;
      const q = Number(selector.match(/data-value="(\d+)"/)[1]);
      assert.ok([0, 16, 32, 64, 80].includes(q));
      return {
        matches: () => disabled.includes(q),
        querySelector: () => badged.includes(q) ? {} : null,
        classList: { contains: () => false },
        click() { clicks.push(q); },
      };
    },
  };
  const document = { title: "", querySelector: selector => ({
    video,
    ".bpx-player-ctrl-quality-menu": showMenu ? menu : null,
    ".bpx-player-video-inputbar": showBar ? { classList: { contains: () => guest } } : null,
  })[selector] };
  const location = { href: playerURL(episode, 44) };
  return { video, clicks, poll(quality) {
    const url = controlURL(episode, ++seq, "poll", { ...defaults().settings, quality });
    vm.runInNewContext(url.slice("javascript:".length), { URL, document, location });
    return parseReport(document.title, episode, seq, seq - 1).report;
  } };
}

test("leave the player quality intact for guests or incomplete login indicators unless explicitly selecting low or auto", () => {
  for (const showBar of [true, false]) {
    const p = player({ guest: true, showBar });
    assert.equal(p.poll("full").access, "guest");
    assert.deepEqual(p.clicks, []);
  }
  const unknown = player({ showBar: false });
  unknown.video.videoHeight = 720;
  const report = unknown.poll("hd");
  assert.equal(report.access, "unknown");
  assert.equal(report.height, 720);
  assert.deepEqual(unknown.clicks, []);
  unknown.poll("low");
  unknown.poll("auto");
  assert.deepEqual(unknown.clicks, [16, 0]);
  const missing = player({ showMenu: false });
  assert.equal(missing.poll("full").access, "unknown");
  assert.deepEqual(missing.clicks, []);
});

test("choose an available resolution only once and display actual decoded height during changes", () => {
  const p = player();
  const first = p.poll("hd");
  assert.equal(first.access, "signed");
  assert.equal(first.height, 360);
  p.video.videoHeight = 720;
  assert.equal(p.poll("hd").height, 720);
  p.poll("full");
  p.poll("sd");
  p.poll("low");
  p.poll("auto");
  assert.deepEqual(p.clicks, [64, 80, 32, 16, 0]);
  const limited = player({ badged: [80], disabled: [64] });
  limited.poll("full");
  assert.deepEqual(limited.clicks, [32]);
});

test("quality settings restore safely and reject unexpected player reports", () => {
  const state = defaults();
  assert.equal(state.settings.quality, "hd");
  for (const value of ["constructor", "1080p60", null, undefined, "full"]) {
    state.settings.quality = value;
    assert.equal(restore(state).settings.quality, value === "full" ? "full" : "hd");
  }
  for (const suffix of ["360:guest:token", "12345:signed", "720:user", "abc:guest"]) {
    assert.equal(parseReport(`LDGV:1661259719:1:playing:44:0:${suffix}`, episode, 1, 0), undefined);
  }
});
