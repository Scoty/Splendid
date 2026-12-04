// Skip segments in the web player (extras/player/app/skip.js).
import assert from 'node:assert/strict';
import test from 'node:test';

// A classic browser script: it publishes itself on the global object.
await import('../extras/player/app/skip.js');
const skip = globalThis.SplendidSkip;
const T = 10_000_000;
const plain = (list) => list.map((s) => [s.type, s.start, s.end]);

test('Media Segments: names or numbers, empty segments dropped', () => {
  const reply = {
    Items: [
      { Type: 'Intro', StartTicks: 30 * T, EndTicks: 110 * T },
      { Type: 4, StartTicks: 1300 * T, EndTicks: 1380 * T },
      { Type: 'commercial', StartTicks: 0, EndTicks: 10 * T },
      { Type: 'Recap', StartTicks: 5 * T, EndTicks: 5 * T },
    ],
  };
  assert.deepEqual(plain(skip.fromMediaSegments(reply)), [
    ['Intro', 30, 110],
    ['Outro', 1300, 1380],
  ]);
  assert.deepEqual(
    plain(skip.fromMediaSegments([{ Type: 'preview', StartTicks: T, EndTicks: 2 * T }])),
    [['Preview', 1, 2]],
  );
});

test('older Intro Skipper endpoints', () => {
  assert.deepEqual(
    plain(
      skip.fromTimestamps({
        Introduction: { Start: 12, End: 70 },
        Credits: { Start: 1290, End: 1400 },
        Recap: { Start: 0, End: 0 },
      }),
    ),
    [
      ['Intro', 12, 70],
      ['Outro', 1290, 1400],
    ],
  );
  assert.deepEqual(plain(skip.fromIntroTimestamps({ Valid: true, IntroStart: 3, IntroEnd: 50 })), [
    ['Intro', 3, 50],
  ]);
  assert.deepEqual(skip.fromIntroTimestamps({ Valid: false, IntroStart: 3, IntroEnd: 50 }), []);
});

test('chapter names: short intros, credits to the end, recaps', () => {
  const chapters = [
    { Name: 'Credits', StartPositionTicks: 1320 * T },
    { Name: 'Previously on (Recap)', StartPositionTicks: 0 },
    { Name: 'Opening', StartPositionTicks: 40 * T },
    { Name: 'Chapter 2', StartPositionTicks: 130 * T },
    { Name: 'Long intro', StartPositionTicks: 200 * T },
    { Name: 'Act 3', StartPositionTicks: 600 * T },
  ];
  assert.deepEqual(plain(skip.fromChapters(chapters, 1400 * T)), [
    ['Recap', 0, 40],
    ['Intro', 40, 130],
    ['Outro', 1320, 1400],
  ]);
  assert.deepEqual(plain(skip.fromChapters([{ Name: 'ED', StartPositionTicks: 10 * T }], 0)), [
    ['Outro', 10, 310],
  ]);
});

test('merging and sources', () => {
  const server = [
    { type: 'Intro', start: 30, end: 100 },
    { type: 'Intro', start: 33, end: 110 },
  ];
  const chapters = [
    { type: 'Intro', start: 31, end: 90 },
    { type: 'Outro', start: 1300, end: 1400 },
  ];
  assert.deepEqual(plain(skip.combine(server, chapters, 'both')), [
    ['Intro', 30, 110],
    ['Outro', 1300, 1400],
  ]);
  assert.deepEqual(plain(skip.combine(server, chapters, 'server')), [['Intro', 30, 110]]);
  assert.deepEqual(plain(skip.combine(server, chapters, 'chapters')), [
    ['Intro', 31, 90],
    ['Outro', 1300, 1400],
  ]);
});

function fake(routes) {
  const asked = [];
  const get = (url, cb) => {
    asked.push(url);
    const hit = Object.entries(routes).find(([k]) => url.endsWith(k));
    if (hit) cb(200, hit[1]);
    else cb(404, null);
  };
  return { get, asked };
}

test('loading falls back from Media Segments to Intro Skipper to chapters', () => {
  const actions = { Intro: 'AskToSkip', Outro: 'Skip', Recap: 'None', Preview: 'None' };
  const base = { base: 'http://jf.test', itemId: 'ep1', userId: 'u1', actions, source: 'both' };
  const { get, asked } = fake({
    '/MediaSegments/ep1': { Items: [] },
    '/Episode/ep1/Timestamps': { Credits: { Start: 1300, End: 1400 } },
    '/Episode/ep1/IntroTimestamps': { Valid: true, IntroStart: 20, IntroEnd: 80 },
    '/Items/ep1?Fields=Chapters&userId=u1': {
      RunTimeTicks: 1400 * T,
      Chapters: [
        { Name: 'Recap', StartPositionTicks: 0 },
        { Name: 'Opening', StartPositionTicks: 20 * T },
      ],
    },
  });
  let got;
  skip.load(base, (s) => (got = s), get);
  assert.deepEqual(asked, [
    'http://jf.test/MediaSegments/ep1',
    'http://jf.test/Episode/ep1/Timestamps',
    'http://jf.test/Episode/ep1/IntroTimestamps',
    'http://jf.test/Items/ep1?Fields=Chapters&userId=u1',
  ]);
  // The chapter recap is dropped (Recap: None); the chapter intro overlaps the server's.
  assert.deepEqual(plain(got), [
    ['Intro', 20, 80],
    ['Outro', 1300, 1400],
  ]);
  // Nothing wanted: nothing fetched.
  const quiet = fake({});
  let none;
  skip.load({ ...base, actions: { Intro: 'None' } }, (s) => (none = s), quiet.get);
  assert.deepEqual(none, []);
  assert.deepEqual(quiet.asked, []);
});

test('buttons show inside their segment; automatic skips fire once until a rewind', () => {
  const segs = [
    { type: 'Intro', start: 30, end: 100 },
    { type: 'Outro', start: 1300, end: 1399.5 },
    { type: 'Recap', start: 0, end: 20 },
  ];
  const c = new skip.Controller(segs, { Intro: 'AskToSkip', Outro: 'Skip', Recap: 'Skip' });
  assert.deepEqual(c.update(25, 1400), { prompts: [], skipTo: null });
  assert.deepEqual(c.update(5, 1400), { prompts: [], skipTo: 21 });
  assert.deepEqual(c.update(6, 1400).skipTo, null, 'once');
  assert.equal(c.update(31, 1400).prompts[0].type, 'Intro');
  assert.equal(c.use(segs[0], 1400), 101);
  assert.deepEqual(c.update(40, 1400).prompts, [], 'hidden after use');
  // Credits run to the end: the player ends the episode instead of seeking.
  assert.equal(c.update(1310, 1400).skipTo, 'end');
  // Rewinding well before the recap re-arms it.
  c.update(0.5, 1400);
  assert.equal(c.update(1, 1400).skipTo, null, 'still inside: no second skip');
  const d = new skip.Controller(segs, { Recap: 'Skip' });
  d.update(5, 1400);
  d.update(-5, 1400); // seeked back before the start (more than 2 s)
  assert.equal(d.update(5, 1400).skipTo, 21);
});
