import assert from "node:assert/strict";
import test from "node:test";
import { BackKeys } from "../src/backkeys.ts";

const sample = { pair:"lower", game:801, id:2118, recent:-1, now:100 };
function stroke(keys, key, duration, context = {}) {
  const down = { ...sample, ...context };
  assert.equal(keys.event(0,key,true,down),null);
  return keys.event(0,key,false,{ ...down, now:down.now+duration });
}

test("both Steam back pairs are opt-in and only a matching release verifies input", () => {
  for (const [pair,left,other] of [["lower",32,44],["upper",44,32]]) {
    const keys = new BackKeys();
    assert.equal(keys.verified,false);
    assert.equal(stroke(keys,other,80,{pair}),null);
    assert.equal(stroke(keys,other+1,80,{pair}),null);
    assert.equal(keys.verified,false);
    assert.equal(stroke(keys,left,80,{pair}),"previous");
    assert.equal(keys.verified,true);
    assert.equal(stroke(keys,left+1,699,{pair}),"collect");
    assert.equal(stroke(keys,left,700,{pair}),"pause");
    assert.equal(stroke(keys,left+1,1200,{pair}),"visit");
    assert.equal(stroke(keys,left,80,{pair,recent:0}),"undoRecent");
    assert.equal(stroke(keys,left+1,80,{pair,recent:3}),"confirmRecent");
  }
});

test("unpaired releases, other controllers and repeats cannot confirm or steal a held key", () => {
  const keys = new BackKeys();
  const later = { ...sample, now:900 };
  keys.event(2,33,true,sample);
  assert.equal(keys.pressing(200),true);
  assert.equal(keys.event(0,33,false,later),null);
  assert.equal(keys.event(2,32,false,later),null);
  assert.equal(keys.verified,false);
  assert.equal(keys.pressing(700),true);
  assert.equal(keys.event(2,33,true,later),null);
  assert.equal(keys.event(2,33,false,later),"visit");
  assert.equal(keys.event(2,33,false,later),null);
  assert.equal(keys.pressing(900),false);
});

test("stale, malformed or out-of-context releases leave progress unverified", () => {
  for (const change of [{now:99},{now:5100},{now:NaN},{game:0},{game:802},
                        {pair:"upper"},{id:2119},{recent:0}]) {
    const keys = new BackKeys();
    keys.event(0,33,true,sample);
    assert.equal(keys.event(0,33,false,{...sample,...change}),null);
    assert.equal(keys.verified,false);
    assert.equal(keys.pressing(5100),false);
  }
  const keys = new BackKeys();
  keys.event(0,33,true,{...sample,recent:1});
  assert.equal(keys.event(0,33,false,{...sample,now:180}),null);
  assert.equal(keys.event(0,33,1,sample),null);
  assert.equal(keys.event(0,33,false,sample),null);
  assert.equal(stroke(keys,30,81),null);
  assert.equal(keys.verified,false);
});

test("panel visibility clears pending input, a new game or back pair clears verification", () => {
  const keys = new BackKeys();
  assert.equal(stroke(keys,33,100),"collect");
  keys.event(0,33,true,sample);
  keys.clear();
  assert.equal(keys.event(0,33,false,sample),null);
  assert.equal(keys.verified,true);
  keys.event(0,45,true,{...sample,pair:"upper"});
  assert.equal(keys.verified,false);
  assert.equal(keys.event(0,45,false,{...sample,pair:"upper",now:220}),"collect");
  keys.event(0,45,true,{...sample,pair:"upper",game:808});
  assert.equal(keys.verified,false);
  keys.reset();
  assert.equal(keys.pressing(240),false);
  assert.equal(keys.event(0,45,false,{...sample,pair:"upper",game:808,now:241}),null);
});
