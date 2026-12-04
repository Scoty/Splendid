// Skip Intro / Skip Credits for Jellyfin, the way Litefin does it:
// - segments from the server's Media Segments API, then Intro Skipper's older endpoints, then
//   chapter names ("Intro", "Opening", "Credits", "Recap"…), merged per type;
// - per type (Intro, Outro, Recap, Preview): None, AskToSkip (a button) or Skip (automatic),
//   chosen in Splendid's Settings › System › Playback and passed in the launch parameters.
// Written from the API (see docs/research/player.md §3.2 and §4); no Litefin code.
// Plain ES5 so it runs in the oldest webOS browsers; also loads in Node for the tests.
(function (root) {
  'use strict';

  var TYPES = ['Intro', 'Outro', 'Recap', 'Preview'];
  var NUMBERED = { 5: 'Intro', 4: 'Outro', 3: 'Recap', 2: 'Preview' };
  var LABELS = {
    Intro: 'Skip Intro',
    Outro: 'Skip Credits',
    Recap: 'Skip Recap',
    Preview: 'Skip Preview',
  };
  var TICKS = 10000000;

  function typeOf(value) {
    if (typeof value === 'number') return NUMBERED[value] || null;
    var name = String(value || '').toLowerCase();
    for (var i = 0; i < TYPES.length; i++) if (TYPES[i].toLowerCase() === name) return TYPES[i];
    return null;
  }

  function segment(type, start, end) {
    return type && isFinite(start) && isFinite(end) && end > start && end > 0
      ? { type: type, start: Math.max(0, start), end: end }
      : null;
  }

  function push(list, s) {
    if (s) list.push(s);
  }

  // GET /MediaSegments/{id}: {Items: [{Type, StartTicks, EndTicks}]} or a bare array.
  function fromMediaSegments(reply) {
    var items =
      Object.prototype.toString.call(reply) === '[object Array]'
        ? reply
        : (reply && reply.Items) || [];
    var out = [];
    for (var i = 0; i < items.length; i++) {
      var it = items[i] || {};
      push(out, segment(typeOf(it.Type), it.StartTicks / TICKS, it.EndTicks / TICKS));
    }
    return out;
  }

  // GET /Episode/{id}/Timestamps (Intro Skipper): seconds per kind.
  function fromTimestamps(reply) {
    var kinds = { Introduction: 'Intro', Credits: 'Outro', Recap: 'Recap', Preview: 'Preview' };
    var out = [];
    for (var key in kinds) {
      var t = reply && reply[key];
      if (t && t.End > 0) push(out, segment(kinds[key], +t.Start || 0, +t.End));
    }
    return out;
  }

  // GET /Episode/{id}/IntroTimestamps (oldest Intro Skipper): one intro.
  function fromIntroTimestamps(reply) {
    if (!reply || !reply.Valid) return [];
    var s = segment('Intro', +reply.IntroStart || 0, +reply.IntroEnd);
    return s ? [s] : [];
  }

  // Chapter names: intros under 3 minutes, credits to the end, recaps to the next chapter.
  function fromChapters(chapters, runtimeTicks) {
    var list = (chapters || []).slice().sort(function (a, b) {
      return (a.StartPositionTicks || 0) - (b.StartPositionTicks || 0);
    });
    var runtime = runtimeTicks > 0 ? runtimeTicks / TICKS : 0;
    var out = [];
    for (var i = 0; i < list.length; i++) {
      var c = list[i];
      var start = (c.StartPositionTicks || 0) / TICKS;
      var next = i + 1 < list.length ? (list[i + 1].StartPositionTicks || 0) / TICKS : null;
      var name = String(c.Name || '').toLowerCase();
      var marker = c.MarkerType || '';
      if (marker === 'IntroStart' || /intro|opening/.test(name) || /\bop\b/.test(name)) {
        var end = next !== null ? next : start + 120;
        if (end - start < 180) push(out, segment('Intro', start, end));
      } else if (marker === 'Credits' || /credit|ending/.test(name) || /\bed\b/.test(name)) {
        push(out, segment('Outro', start, runtime > start ? runtime : start + 300));
      } else if (/recap/.test(name)) {
        push(out, segment('Recap', start, next !== null ? next : start + 60));
      }
    }
    return out;
  }

  // Within a type, segments that overlap or start within 5 s of each other become one.
  function merge(list) {
    var out = [];
    for (var t = 0; t < TYPES.length; t++) {
      var same = list
        .filter(function (s) {
          return s.type === TYPES[t];
        })
        .sort(function (a, b) {
          return a.start - b.start;
        });
      var cur = null;
      for (var i = 0; i < same.length; i++) {
        var s = same[i];
        if (cur && (s.start <= cur.end || s.start - cur.start <= 5)) {
          cur.end = Math.max(cur.end, s.end);
        } else {
          cur = { type: s.type, start: s.start, end: s.end };
          out.push(cur);
        }
      }
    }
    return out.sort(function (a, b) {
      return a.start - b.start;
    });
  }

  function overlaps(a, b) {
    return a.start < b.end && b.start < a.end;
  }

  // source: 'both' | 'server' | 'chapters'.
  function combine(server, chapters, source) {
    if (source === 'server') return merge(server);
    if (source === 'chapters') return merge(chapters);
    var base = merge(server);
    var extra = merge(chapters).filter(function (c) {
      return !base.some(function (s) {
        return overlaps(s, c);
      });
    });
    return merge(base.concat(extra));
  }

  function wanted(actions) {
    return TYPES.filter(function (t) {
      return actions && (actions[t] === 'AskToSkip' || actions[t] === 'Skip');
    });
  }

  // Fetches the segments of one item. opts: {base, token, deviceId, userId, itemId, version,
  // source, actions}; done(segments) is always called once. `request(url, cb)` is injectable for
  // the tests; cb(status, json).
  function load(opts, done, request) {
    var types = wanted(opts.actions);
    if (!types.length || !opts.base || !opts.itemId) return done([]);
    var get = request || xhr(opts);
    var source = opts.source || 'both';
    var id = encodeURIComponent(opts.itemId);
    var server = [];
    var finish = function (chapters) {
      done(
        combine(server, chapters, source).filter(function (s) {
          return types.indexOf(s.type) >= 0;
        })
      );
    };
    var chapters = function () {
      if (source === 'server') return finish([]);
      var q =
        '/Items/' +
        id +
        '?Fields=Chapters' +
        (opts.userId ? '&userId=' + encodeURIComponent(opts.userId) : '');
      get(opts.base + q, function (status, item) {
        finish(status === 200 && item ? fromChapters(item.Chapters, item.RunTimeTicks) : []);
      });
    };
    if (source === 'chapters') return chapters();
    get(opts.base + '/MediaSegments/' + id, function (status, reply) {
      server = status === 200 ? fromMediaSegments(reply) : [];
      if (server.length) return chapters();
      get(opts.base + '/Episode/' + id + '/Timestamps', function (status2, reply2) {
        server = status2 === 200 ? fromTimestamps(reply2) : [];
        var hasIntro = server.some(function (s) {
          return s.type === 'Intro';
        });
        if (hasIntro) return chapters();
        get(opts.base + '/Episode/' + id + '/IntroTimestamps', function (status3, reply3) {
          if (status3 === 200) server = server.concat(fromIntroTimestamps(reply3));
          chapters();
        });
      });
    });
  }

  function parse(text) {
    try {
      return JSON.parse(text);
    } catch (error) {
      return error && null;
    }
  }

  function xhr(opts) {
    var auth =
      'MediaBrowser Client="Splendid", Device="LG TV", DeviceId="' +
      (opts.deviceId || '') +
      '", Version="' +
      (opts.version || '1') +
      '", Token="' +
      (opts.token || '') +
      '"';
    return function (url, cb) {
      var x = new XMLHttpRequest();
      var called = false;
      var once = function (status, json) {
        if (called) return;
        called = true;
        cb(status, json);
      };
      x.onloadend = function () {
        var json = parse(x.responseText);
        once(x.status, json);
      };
      x.ontimeout = function () {
        once(0, null);
      };
      x.open('GET', url);
      x.timeout = 8000;
      x.setRequestHeader('Authorization', auth);
      x.send();
    };
  }

  // Decides, at each time update, which buttons show and whether to skip on its own.
  // update(position, duration) -> {prompts: [segment], skipTo: seconds | 'end' | null}
  function Controller(segments, actions) {
    this.segments = segments || [];
    this.actions = actions || {};
    this.done = {}; // index -> true: skipped or used; re-armed by rewinding before the segment
    this.last = null;
  }
  Controller.prototype.target = function (s, duration) {
    var to = s.end + 1;
    return duration && to >= duration ? 'end' : to;
  };
  Controller.prototype.update = function (position, duration) {
    var prompts = [];
    var skipTo = null;
    for (var i = 0; i < this.segments.length; i++) {
      var s = this.segments[i];
      if (this.done[i] && position < s.start - 2) delete this.done[i];
      var inside = position >= s.start && position < s.end;
      if (!inside || this.done[i]) continue;
      var action = this.actions[s.type];
      if (action === 'Skip') {
        this.done[i] = true;
        if (skipTo === null) skipTo = this.target(s, duration);
      } else if (action === 'AskToSkip') {
        prompts.push(s);
      }
    }
    this.last = position;
    return { prompts: prompts, skipTo: skipTo };
  };
  // The button was pressed: where to go.
  Controller.prototype.use = function (s, duration) {
    var i = this.segments.indexOf(s);
    if (i >= 0) this.done[i] = true;
    return this.target(s, duration);
  };

  var api = {
    TYPES: TYPES,
    LABELS: LABELS,
    fromMediaSegments: fromMediaSegments,
    fromTimestamps: fromTimestamps,
    fromIntroTimestamps: fromIntroTimestamps,
    fromChapters: fromChapters,
    merge: merge,
    combine: combine,
    load: load,
    Controller: Controller,
  };
  root.SplendidSkip = api;
  if (typeof module === 'object' && module.exports) module.exports = api;
})(typeof window === 'object' ? window : globalThis);
