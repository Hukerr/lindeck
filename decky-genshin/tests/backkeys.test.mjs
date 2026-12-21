import assert from "node:assert/strict";
import test from "node:test";
import { BackKeys, defaultBackBindings, normalizeBackBindings } from "../src/backkeys.ts";

const sample = { game:801, id:2118, recent:-1, now:100 };
function stroke(keys, key, duration = 80, context = {}) {
  const down = { ...sample, ...context };
  assert.equal(keys.event(0,key,true,down),null);
  return keys.event(0,key,false,{ ...down, now:down.now+duration });
}

test("the default layout accepts all four Deck back buttons", () => {
  const keys = new BackKeys();
  assert.deepEqual(normalizeBackBindings(undefined),defaultBackBindings);
  assert.equal(stroke(keys,44),"previous");
  assert.equal(stroke(keys,45),"confirm");
  assert.equal(stroke(keys,32),"pause");
  assert.equal(stroke(keys,33),"visit");
  assert.equal(keys.verified,true);
  assert.equal(stroke(keys,44,80,{recent:0}),"previous");
  assert.equal(stroke(keys,45,80,{recent:3}),"confirm");
});

test("every physical key can be reassigned, duplicated or disabled", () => {
  const keys = new BackKeys();
  keys.setBindings({L4:"collect",R4:"previous",L5:"confirmRecent",R5:"none"});
  assert.equal(stroke(keys,44),"collect");
  assert.equal(stroke(keys,45),"previous");
  assert.equal(stroke(keys,32,80,{recent:2}),"confirmRecent");
  assert.equal(stroke(keys,33),null);
  keys.setBindings({L4:"none",R4:"none",L5:"none",R5:"pause"});
  assert.equal(keys.verified,false);
  assert.equal(stroke(keys,33),"pause");
});

test("unpaired releases, other controllers and repeats cannot steal a held key", () => {
  const keys = new BackKeys();
  keys.event(2,33,true,sample);
  assert.equal(keys.pressing(200),true);
  assert.equal(keys.event(0,33,false,{...sample,now:180}),null);
  assert.equal(keys.event(2,32,false,{...sample,now:180}),null);
  assert.equal(keys.verified,false);
  assert.equal(keys.event(2,33,true,{...sample,now:900}),null);
  assert.equal(keys.event(2,33,false,{...sample,now:900}),"visit");
  assert.equal(keys.event(2,33,false,{...sample,now:900}),null);
  assert.equal(keys.pressing(900),false);
});

test("stale, malformed or out-of-context releases leave progress unverified", () => {
  for (const change of [{now:99},{now:5100},{now:NaN},{game:0},{game:802},
                        {id:2119},{recent:0}]) {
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
  assert.equal(keys.event(0,30,true,sample),null);
  assert.equal(keys.event(0,30,false,{...sample,now:181}),null);
  assert.equal(keys.verified,false);
});

test("clearing held state, changing bindings and changing games clear verification", () => {
  const keys = new BackKeys();
  assert.equal(stroke(keys,33),"visit");
  keys.event(0,33,true,sample);
  keys.clear();
  assert.equal(keys.event(0,33,false,sample),null);
  assert.equal(keys.verified,true);
  keys.setBindings({...defaultBackBindings,L4:"pause"});
  assert.equal(keys.verified,false);
  assert.equal(stroke(keys,44),"pause");
  keys.event(0,44,true,{...sample,game:808});
  assert.equal(keys.verified,false);
  keys.reset();
  assert.equal(keys.pressing(240),false);
  assert.equal(keys.event(0,44,false,{...sample,game:808,now:241}),null);
});
