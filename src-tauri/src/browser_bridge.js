// The JavaScript bridge of the native browser.
//
// The browser pane is a native child webview, so the page lives in its own
// DOM, outside the React tree. The app cannot reach it with the regular DOM
// APIs: every command the browser menu offers has to be executed inside the
// page. This file is injected as an initialization script, so it is present
// in every document the browser loads, including after a navigation.
//
// The file is kept separate from the Rust code so it can be exercised by a
// real browser engine: scripts/probe-browser-bridge.mjs runs it against a
// page and checks that the commands do what they claim.
(function () {
  if (window.__veron) return;

  var zoom = 1;

  function applyZoom(factor) {
    if (typeof factor !== 'number' || !isFinite(factor) || factor <= 0) return;
    zoom = factor;
    var root = document.documentElement;
    if (root) root.style.setProperty('zoom', String(factor));
  }

  function clearBrowsingData() {
    // The Cache API.
    try {
      if (self.caches && self.caches.keys) {
        self.caches.keys().then(function (keys) {
          keys.forEach(function (key) { self.caches.delete(key); });
        });
      }
    } catch (e) {}
    // Web storage.
    try { if (self.localStorage) self.localStorage.clear(); } catch (e) {}
    try { if (self.sessionStorage) self.sessionStorage.clear(); } catch (e) {}
    // Cookies of the current origin. HttpOnly cookies are invisible to the
    // page, so they stay.
    try {
      var cookies = document.cookie ? document.cookie.split(';') : [];
      for (var i = 0; i < cookies.length; i++) {
        var name = cookies[i].split('=')[0].trim();
        if (!name) continue;
        document.cookie = name + '=;expires=Thu, 01 Jan 1970 00:00:00 GMT;path=/';
      }
    } catch (e) {}
  }

  // ------------------------------------------------------------------ find --
  // The find bar lives inside the page: the React chrome cannot reach the
  // content of the webview, so the search itself has to run here.
  var FIND_CSS = [
    '[data-veron-find-ui]{position:fixed;top:10px;right:10px;z-index:2147483647;display:flex;align-items:center;gap:6px;padding:6px 8px;background:#111827;color:#f9fafb;font:12px/1.4 system-ui,-apple-system,"Segoe UI",sans-serif;border-radius:8px;box-shadow:0 10px 30px rgba(0,0,0,.35);box-sizing:border-box}',
    '[data-veron-find-ui] input{width:190px;padding:4px 6px;border:1px solid #4b5563;border-radius:6px;background:#0b1220;color:#f9fafb;font:inherit;outline:none}',
    '[data-veron-find-ui] input:focus{border-color:#60a5fa}',
    '[data-veron-find-ui] button{border:0;background:transparent;color:#9ca3af;cursor:pointer;font:inherit;padding:2px 6px;border-radius:4px}',
    '[data-veron-find-ui] button:hover{background:#1f2937;color:#f9fafb}',
    '[data-veron-find-ui] span[data-veron-find-count]{min-width:56px;text-align:center;color:#9ca3af;font-variant-numeric:tabular-nums}',
    'mark[data-veron-find]{background:#fde68a;color:#111827;border-radius:2px}',
    'mark[data-veron-find][data-veron-find-active]{background:#fb923c;color:#111827}'
  ].join('');

  var find = {
    bar: null,
    input: null,
    count: null,
    matches: [],
    index: -1,
    query: '',
    timer: null
  };

  function ensureFindStyle() {
    if (document.getElementById('__veron_find_style')) return;
    var style = document.createElement('style');
    style.id = '__veron_find_style';
    style.textContent = FIND_CSS;
    (document.head || document.documentElement).appendChild(style);
  }

  function removeHighlights() {
    var marks = document.querySelectorAll('mark[data-veron-find]');
    for (var i = 0; i < marks.length; i++) {
      var mark = marks[i];
      var parent = mark.parentNode;
      if (!parent) continue;
      parent.replaceChild(document.createTextNode(mark.textContent), mark);
    }
    if (document.body) document.body.normalize();
    find.matches = [];
    find.index = -1;
  }

  function collectTextNodes() {
    if (!document.body) return [];
    var walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT, {
      acceptNode: function (node) {
        if (!node.nodeValue || !node.nodeValue.trim()) return NodeFilter.FILTER_REJECT;
        var parent = node.parentNode;
        if (!parent || parent.nodeType !== 1) return NodeFilter.FILTER_REJECT;
        var tag = parent.nodeName;
        if (tag === 'SCRIPT' || tag === 'STYLE' || tag === 'NOSCRIPT' ||
            tag === 'TEXTAREA' || tag === 'INPUT' || tag === 'SELECT') {
          return NodeFilter.FILTER_REJECT;
        }
        if (parent.closest && parent.closest('[data-veron-find-ui]')) {
          return NodeFilter.FILTER_REJECT;
        }
        return NodeFilter.FILTER_ACCEPT;
      }
    });
    var nodes = [];
    var node;
    while ((node = walker.nextNode())) nodes.push(node);
    return nodes;
  }

  function updateCount() {
    if (!find.count) return;
    if (!find.query) {
      find.count.textContent = '';
      return;
    }
    if (!find.matches.length) {
      find.count.textContent = '0/0';
      return;
    }
    find.count.textContent = (find.index + 1) + '/' + find.matches.length;
  }

  function scrollToMatch() {
    var mark = find.matches[find.index];
    if (!mark) return;
    if (mark.setAttribute) mark.setAttribute('data-veron-find-active', '');
    if (!mark.scrollIntoView) return;
    try {
      mark.scrollIntoView({ block: 'center', inline: 'nearest' });
    } catch (e) {
      mark.scrollIntoView();
    }
  }

  function highlight(query) {
    removeHighlights();
    find.query = query || '';
    if (!find.query) {
      updateCount();
      return;
    }

    var lower = find.query.toLowerCase();
    var nodes = collectTextNodes();

    for (var i = 0; i < nodes.length; i++) {
      var node = nodes[i];
      var text = node.nodeValue;
      var index = text.toLowerCase().indexOf(lower);
      if (index === -1) continue;

      var fragment = document.createDocumentFragment();
      var rest = text;
      while (index !== -1) {
        if (index > 0) fragment.appendChild(document.createTextNode(rest.slice(0, index)));
        var mark = document.createElement('mark');
        mark.setAttribute('data-veron-find', '');
        mark.textContent = rest.slice(index, index + find.query.length);
        fragment.appendChild(mark);
        find.matches.push(mark);
        rest = rest.slice(index + find.query.length);
        index = rest.toLowerCase().indexOf(lower);
      }
      if (rest) fragment.appendChild(document.createTextNode(rest));
      if (node.parentNode) node.parentNode.replaceChild(fragment, node);
    }

    find.index = find.matches.length ? 0 : -1;
    updateCount();
    scrollToMatch();
  }

  function step(delta) {
    if (!find.matches.length) return;
    var previous = find.matches[find.index];
    if (previous) previous.removeAttribute('data-veron-find-active');
    find.index = (find.index + delta + find.matches.length) % find.matches.length;
    var mark = find.matches[find.index];
    if (mark) mark.setAttribute('data-veron-find-active', '');
    updateCount();
    scrollToMatch();
  }

  function closeFind() {
    removeHighlights();
    if (find.bar && find.bar.parentNode) find.bar.parentNode.removeChild(find.bar);
    find.bar = null;
    find.input = null;
    find.count = null;
    find.query = '';
  }

  function openFind() {
    ensureFindStyle();
    if (!document.body) return;

    if (!find.bar || !document.body.contains(find.bar)) {
      var bar = document.createElement('div');
      bar.setAttribute('data-veron-find-ui', '');

      var input = document.createElement('input');
      input.type = 'text';
      input.placeholder = 'Find on page';
      input.setAttribute('aria-label', 'Find on page');

      var previous = document.createElement('button');
      previous.type = 'button';
      previous.textContent = '↑';
      previous.title = 'Previous match';

      var next = document.createElement('button');
      next.type = 'button';
      next.textContent = '↓';
      next.title = 'Next match';

      var count = document.createElement('span');
      count.setAttribute('data-veron-find-count', '');

      var close = document.createElement('button');
      close.type = 'button';
      close.textContent = '✕';
      close.title = 'Close';

      bar.appendChild(input);
      bar.appendChild(previous);
      bar.appendChild(next);
      bar.appendChild(count);
      bar.appendChild(close);
      document.body.appendChild(bar);

      find.bar = bar;
      find.input = input;
      find.count = count;

      input.addEventListener('input', function () {
        var value = input.value;
        if (find.timer) clearTimeout(find.timer);
        find.timer = setTimeout(function () { highlight(value); }, 120);
      });

      input.addEventListener('keydown', function (event) {
        if (event.key === 'Enter') {
          event.preventDefault();
          step(event.shiftKey ? -1 : 1);
        } else if (event.key === 'Escape') {
          event.preventDefault();
          closeFind();
        }
      });

      previous.addEventListener('click', function () { step(-1); });
      next.addEventListener('click', function () { step(1); });
      close.addEventListener('click', function () { closeFind(); });
    }

    find.input.focus();
    find.input.select();
  }

  window.__veron = {
    setZoom: applyZoom,
    getZoom: function () { return zoom; },
    clearBrowsingData: clearBrowsingData,
    print: function () { try { window.print(); } catch (e) {} },
    openFind: openFind,
    closeFind: closeFind,
    find: function (query) { if (!find.bar) openFind(); highlight(query); }
  };
})();
