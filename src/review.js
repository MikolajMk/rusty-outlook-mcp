function render(payload) {
  "use strict";
  const {review, seconds: duration} = payload;
  if (location.href !== 'about:blank' || globalThis.outlookDecision !== undefined) return false;
  const get = id => document.getElementById(id);
  const node = (parent, tag, text) => {
    const child = document.createElement(tag);
    if (text !== undefined) child.textContent = text;
    parent.append(child);
    return child;
  };
  const entry = (label, value) => {
    const card = node(get('preview'), 'article');
    node(card, 'b', label);
    node(card, 'pre', value ?? '—');
  };
  const header = h => {
    const card = node(get('preview'), 'article');
    const fields = [['From',h.sender]];
    if (h.recipient) fields.push(['To',h.recipient]);
    if (h.display_name) fields.push(['Display name', h.display_name]);
    fields.push(['Subject',h.subject],['Date',[h.date,h.date_time].filter(Boolean).join(' · ') || null]);
    for (const [label, value] of fields) {
      node(card, 'b', label);
      node(card, 'pre', value ?? '—');
    }
    if (h.heading) {
      node(card, 'b', 'Reply heading');
      node(card, 'pre', h.heading);
    }
    if (h.truncated) node(card, 'b', 'Truncated header');
  };
  const describe = (title, info, allow) => {
    get('title').textContent = title;
    get('info').textContent = info;
    get('allow').textContent = allow;
  };
  if (review.kind === 'search') {
    describe('Search Outlook?',
      'Microsoft may save this query. You’ll review the results before sharing.',
      'Search once');
    entry('Query', review.query);
    entry('Limit', String(review.limit));
  } else if (review.kind === 'open') {
    describe('Open this message?',
      'Outlook may mark it as read. You’ll review the text before sharing.',
      'Open once');
    header(review.header);
    entry('Limit', review.max_chars + ' characters');
  } else if (review.kind === 'share') {
    const result = review.result;
    const body = result.message;
    describe(body ? 'Share this text?' : 'Share these headers?',
      'The MCP client can save this data and send it to the AI model.',
      'Share once');
    if (review.filter !== null) entry('Filter', review.filter);
    if (body) {
      const card = node(get('preview'), 'article');
      card.className = 'message';
      node(card, 'pre', body.text);
      if (body.truncated) entry('Scope', 'Truncated text');
    } else {
      for (const row of result.headers) header(row);
      if (!result.headers.length) entry('Results', 'No headers');
      if (result.more_rendered) entry('Scope', 'Partial list');
    }
    if (result.redacted) get('warning').prepend('Some text was filtered. ');
  } else return false;
  globalThis.outlookDecision = 'waiting';
  for (const id of ['allow','deny']) {
    get(id).addEventListener('click', event => {
      if (event.isTrusted && globalThis.outlookDecision === 'waiting') {
        globalThis.outlookDecision = id;
        get('allow').disabled = get('deny').disabled = true;
      }
    });
  }
  get('deny').focus();
  get('allow').disabled = false;
  const started = performance.now();
  const tick = () => {
    const seconds = Math.max(0, duration - Math.floor((performance.now() - started) / 1000));
    get('time').textContent = seconds + ' s';
    if (!seconds) get('allow').disabled = true;
  };
  tick();
  setInterval(tick, 500);
  return true;
}
