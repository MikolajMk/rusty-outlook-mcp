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
    for (const [label, value] of [['Nadawca',h.sender],['Temat',h.subject],['Data',h.date]]) {
      node(card, 'b', label);
      node(card, 'pre', value ?? '—');
    }
  };
  const describe = (title, info, allow) => {
    get('title').textContent = title;
    get('info').textContent = info;
    get('allow').textContent = allow;
  };
  if (review.kind === 'search') {
    describe('Wysłać to zapytanie do Outlooka?',
      payload.single ? 'Microsoft może zapisać zapytanie w historii. Agent od razu otrzyma nagłówki wyników.' :
        'Microsoft otrzyma poniższy tekst i może zapisać go w historii. Wyniki sprawdzisz przed udostępnieniem agentowi.',
      'Wyszukaj raz');
    entry('Zapytanie', review.query);
    entry('Limit', String(review.limit));
  } else if (review.kind === 'open') {
    if (payload.single) describe('Udostępnić tę wiadomość agentowi?',
      'Outlook może oznaczyć ją jako przeczytaną. Po otwarciu agent od razu otrzyma przefiltrowany tekst do wskazanego limitu.',
      'Otwórz i udostępnij raz');
    else describe('Otworzyć tę wiadomość?',
      'Outlook może oznaczyć ją jako przeczytaną. Przed przekazaniem tekstu agentowi zobaczysz osobny podgląd.',
      'Otwórz raz');
    header(review.header);
    entry('Limit', review.max_chars + ' znaków');
  } else if (review.kind === 'share') {
    const result = review.result;
    const body = result.message;
    describe(body ? 'Przekazać ten tekst agentowi?' : 'Przekazać te nagłówki agentowi?',
      'Klient MCP może zapisać te dane i wysłać je do modelu AI. Sprawdź całą zawartość przewijanego pola.',
      'Udostępnij raz');
    if (review.filter !== null) entry('Filtr', review.filter);
    if (body) {
      const card = node(get('preview'), 'article');
      card.className = 'message';
      node(card, 'pre', body.text);
      if (body.truncated) entry('Zakres', 'Skrócony tekst');
    } else {
      for (const row of result.headers) header(row);
      if (!result.headers.length) entry('Wynik', 'Brak nagłówków');
      if (result.more_rendered) entry('Zakres', 'Fragment listy');
    }
    if (result.redacted) get('warning').prepend('Filtr zmienił część tekstu. ');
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
